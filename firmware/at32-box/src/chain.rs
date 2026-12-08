//! The LINK chain (link-protocol.md §3–§5): the master on Port A, the next device on Port B.
//!
//! **Port A** (OTGHS1, a USB device): the master sends `INFO`, `TRANSACT` and `DFU` as reports of the vendor HID
//! interface ([`kvm_proto::ext::usb`]). A `TRANSACT` for hop 0 goes to the box's own units through
//! [`kvm_proto::ext::Device`]; one for a later hop goes to Port B with the hop one lower, and its answer comes back
//! as it is. While the master has something to fetch (an event, a video change, a fault, the chain changed) the box
//! sends `NOTIFY` with hop 0, every [`NOTIFY_REPEAT_MS`] until a `POLL` takes it.
//!
//! **Port B** (OTGFS1, a USB host): a LINK device there is enumerated and gets the forwarded requests. Its `NOTIFY`s
//! go up with the hop one higher. When it comes or goes, the box's `STATUS` says so (`CHAIN`), and the master walks
//! the chain behind it again.
//!
//! Each report write to Port A has a time limit: with nobody reading the box's interface the host never fetches it.

use core::sync::atomic::{AtomicBool, Ordering};

use defmt::{info, warn};
use embassy_futures::join::join;
use embassy_futures::select::{Either, Either4, select, select4};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Ticker, Timer, with_timeout};
use embassy_usb::class::hid::{HidReader, HidWriter};
use embassy_usb_driver::host::{DeviceEvent, UsbHostController, UsbPipe};
use heapless::Vec;
use kvm_proto::ext::msg::status_flags;
use kvm_proto::ext::usb::{self, Answer, Assembler, Info, Notify, Status, Transact, op};
use kvm_proto::ext::{Action, Identity, MAX_PAYLOAD, NOTIFY_REPEAT_MS, PROTOCOL_VERSION, reply_timeout_ms};
use static_cell::StaticCell;

use crate::otg::{self, Attach};
use crate::{DEVICE, app, bootloader, now_ms};

pub type Reader = HidReader<'static, otg::Driver, { usb::REPORT_LEN }>;
pub type Writer = HidWriter<'static, otg::Driver, { usb::REPORT_LEN }>;

type Message = Vec<u8, { usb::MAX_MESSAGE }>;

/// How long one report may wait for the host to fetch it.
const WRITE_TIMEOUT: Duration = Duration::from_millis(20);
/// How often the box looks for something to notify, and lets the master time out.
const CHECK_INTERVAL: Duration = Duration::from_millis(5);

/// A LINK device on Port B, configured: requests can go there.
static DOWN_READY: AtomicBool = AtomicBool::new(false);
/// Requests for Port B: `(id, TRANSACT message)`.
static DOWN_REQUEST: Channel<CriticalSectionRawMutex, (u8, Message), 1> = Channel::new();
/// Port B's answers: `(id, RESULT message)`.
static DOWN_ANSWER: Signal<CriticalSectionRawMutex, (u8, Message)> = Signal::new();
/// A `NOTIFY` from Port B, its hop already counted for this box.
static NOTIFY_UP: Signal<CriticalSectionRawMutex, Notify> = Signal::new();
/// Something to notify now (an input event), rather than at the next [`CHECK_INTERVAL`].
pub static WAKE: Signal<CriticalSectionRawMutex, ()> = Signal::new();

async fn send(writer: &mut Writer, op: u8, id: u8, msg: &[u8]) {
    for r in usb::reports(op, id, msg) {
        if with_timeout(WRITE_TIMEOUT, writer.write(&r)).await.is_err() {
            return; // nobody reads: the master asks again, or its next message starts over
        }
    }
}

/// What the master hasn't fetched yet (0: nothing).
fn pending_flags() -> u8 {
    let mut f = app::notify_flags();
    if DEVICE.with(|d| d.queued_events()) > 0 {
        f |= status_flags::MORE;
    }
    f
}

/// Port A: the master's requests, the box's notifications.
#[embassy_executor::task]
pub async fn upstream(mut reader: Reader, mut writer: Writer, id: Identity) -> ! {
    let mut asm = Assembler::new();
    let mut report = [0u8; usb::REPORT_LEN];
    let mut ticker = Ticker::every(CHECK_INTERVAL);
    let mut down_id = 0u8;
    // when the last NOTIFY of this box went out, and its flags
    let mut notified: Option<(u32, u8)> = None;
    loop {
        let got = match select4(reader.read(&mut report), NOTIFY_UP.wait(), ticker.next(), WAKE.wait()).await {
            Either4::First(Ok(n)) => n,
            Either4::First(Err(_)) => {
                Timer::after_millis(10).await; // not configured (yet)
                continue;
            }
            Either4::Second(n) => {
                send(&mut writer, op::NOTIFY, 0, &n.encode()).await;
                continue;
            }
            Either4::Third(()) | Either4::Fourth(()) => {
                let now = now_ms();
                DEVICE.with(|d| d.tick(now)); // a master that stopped talking: the button and LED work on their own
                let flags = if DEVICE.with(|d| d.master_present()) { pending_flags() } else { 0 };
                let due = match notified {
                    _ if flags == 0 => false,
                    Some((at, last)) => last != flags || now.wrapping_sub(at) >= NOTIFY_REPEAT_MS,
                    None => true,
                };
                if flags == 0 {
                    notified = None;
                } else if due {
                    notified = Some((now, flags));
                    send(&mut writer, op::NOTIFY, 0, &Notify { hop: 0, flags }.encode()).await;
                }
                continue;
            }
        };
        let (op_code, req_id, msg) = match asm.push(&report[..got]) {
            Ok(Some((o, i, m))) => (o, i, Message::from_slice(m).unwrap_or_default()),
            Ok(None) => continue,
            Err(e) => {
                warn!("Port A: report dropped: {}", e);
                continue;
            }
        };
        let mut out = [0u8; usb::MAX_MESSAGE];
        let reply_op = op_code | op::REPLY;
        match op_code {
            op::INFO => {
                let info = Info {
                    proto: PROTOCOL_VERSION,
                    kind: id.kind,
                    fw_version: id.fw_version,
                    hw_rev: id.hw_rev,
                    uid: id.uid,
                };
                let n = info.encode(&mut out).unwrap_or(0);
                send(&mut writer, reply_op, req_id, &out[..n]).await;
            }
            op::TRANSACT => {
                let (n, action) = match Transact::decode(&msg) {
                    Err(_) => (encode(&Answer::failed(Status::BadRequest), &mut out), Action::None),
                    Ok(t) if t.hop == 0 => local(&t, &mut out),
                    Ok(t) => {
                        down_id = down_id.wrapping_add(1);
                        (forward(&t, down_id, &mut out).await, Action::None)
                    }
                };
                send(&mut writer, reply_op, req_id, &out[..n]).await;
                match action {
                    Action::None => {}
                    Action::Reset => {
                        Timer::after_millis(20).await;
                        cortex_m::peripheral::SCB::sys_reset();
                    }
                    Action::Identify(seconds) => {
                        app::IDENTIFY_UNTIL.store(now_ms().wrapping_add(seconds as u32 * 1000), Ordering::Relaxed);
                        app::IDENTIFY.store(seconds > 0, Ordering::Relaxed);
                    }
                }
            }
            op::DFU => {
                // never forwarded: a box behind another one, or on a KVM, is unplugged and updated from a PC
                let ok = msg.len() == 4 && u32::from_le_bytes([msg[0], msg[1], msg[2], msg[3]]) == usb::DFU_MAGIC;
                send(&mut writer, reply_op, req_id, &[if ok { 0 } else { 1 }]).await;
                if ok {
                    info!("entering the ROM's USB DFU on Port A");
                    Timer::after_millis(20).await;
                    otg::Port::Hs.regs().dctl().modify(|w| w.set_sdis(true));
                    // the host sees the box leave before the ROM's DFU device appears
                    Timer::after_millis(100).await;
                    bootloader::enter();
                }
            }
            _ => send(&mut writer, reply_op, req_id, &[]).await,
        }
    }
}

fn encode(a: &Answer<'_>, out: &mut [u8]) -> usize {
    a.encode(out).unwrap_or(0)
}

/// A request for the box's own units.
fn local(t: &Transact<'_>, out: &mut [u8]) -> (usize, Action) {
    let mut app = app::BoxApp::new(crate::video::state(|s| s.board));
    let mut payload = [0u8; MAX_PAYLOAD];
    let (ty, n, action) = DEVICE.with(|d| d.handle(t.ty, t.payload, now_ms(), &mut app, &mut payload));
    (encode(&Answer { status: Status::Ok, ty, payload: &payload[..n] }, out), action)
}

/// A request for a device behind Port B: there with the hop one lower, its answer back as it came.
async fn forward(t: &Transact<'_>, id: u8, out: &mut [u8]) -> usize {
    let Some(next) = t.forwarded() else { return 0 };
    if !DOWN_READY.load(Ordering::Acquire) {
        return encode(&Answer::failed(Status::NoDevice), out);
    }
    let mut msg = [0u8; usb::MAX_MESSAGE];
    let Ok(n) = next.encode(&mut msg) else { return encode(&Answer::failed(Status::BadRequest), out) };
    DOWN_ANSWER.reset();
    let wait = Duration::from_millis(reply_timeout_ms(next.hop) as u64);
    let answer = with_timeout(wait, async {
        DOWN_REQUEST.send((id, Message::from_slice(&msg[..n]).unwrap_or_default())).await;
        loop {
            let (got, a) = DOWN_ANSWER.wait().await;
            if got == id {
                return a; // an older answer that came too late is dropped
            }
        }
    })
    .await;
    match answer {
        Ok(a) if Answer::decode(&a).is_ok() => {
            out[..a.len()].copy_from_slice(&a);
            a.len()
        }
        Ok(_) => encode(&Answer::failed(Status::NoReply), out),
        Err(_) => {
            // a request still queued for Port B is stale now
            let _ = DOWN_REQUEST.try_receive();
            encode(&Answer::failed(Status::NoReply), out)
        }
    }
}

fn chain_changed() {
    app::CHAIN_CHANGED.store(true, Ordering::Relaxed);
}

/// Port B: the next device in the chain, if it is a LINK device.
#[embassy_executor::task]
pub async fn downstream() -> ! {
    static ENUM_BUF: StaticCell<[u8; kvm_usbhost::CONFIG_MAX]> = StaticCell::new();
    static IN_BUF: StaticCell<[u8; usb::REPORT_LEN]> = StaticCell::new();
    let enum_buf = ENUM_BUF.init([0; kvm_usbhost::CONFIG_MAX]);
    let in_buf = IN_BUF.init([0; usb::REPORT_LEN]);
    let mut host = otg::fs_host().await;
    let mut event = host.wait_for_device_event().await;
    loop {
        match event {
            DeviceEvent::Connected(_) => {}
            DeviceEvent::Disconnected => {
                event = host.wait_for_device_event().await;
                continue;
            }
            _ => {
                warn!("Port B: overcurrent");
                event = host.wait_for_device_event().await;
                continue;
            }
        }
        let (mut ep_in, mut ep_out) = match otg::open_link(&mut host, enum_buf).await {
            Attach::Link(i, o) => (i, o),
            Attach::Foreign | Attach::Failed => {
                // nothing for the chain: left alone until it goes, or something else is plugged in
                event = loop {
                    match host.wait_for_device_event().await {
                        DeviceEvent::Overcurrent => continue,
                        e => break e,
                    }
                };
                continue;
            }
        };
        info!("Port B: a LINK device");
        DOWN_READY.store(true, Ordering::Release);
        chain_changed();
        let traffic = join(
            async {
                // requests out, each message whole
                loop {
                    let (id, msg) = DOWN_REQUEST.receive().await;
                    for r in usb::reports(op::TRANSACT, id, &msg) {
                        if ep_out.request_out(&r, true).await.is_err() {
                            return;
                        }
                    }
                }
            },
            async {
                // answers and notifications in
                let mut asm = Assembler::new();
                loop {
                    let n = match ep_in.request_in(&mut in_buf[..]).await {
                        Ok(n) => n,
                        Err(_) => return,
                    };
                    let Ok(Some((o, id, m))) = asm.push(&in_buf[..n]) else { continue };
                    match o {
                        o if o == op::TRANSACT | op::REPLY => {
                            DOWN_ANSWER.signal((id, Message::from_slice(m).unwrap_or_default()));
                        }
                        op::NOTIFY => {
                            if let Some(n) = Notify::decode(m).ok().and_then(|n| n.forwarded()) {
                                NOTIFY_UP.signal(n);
                            }
                        }
                        _ => {}
                    }
                }
            },
        );
        // the session ends when the device goes (the driver halts the pipes then) or a pipe fails
        let ended = select(host.wait_for_device_event(), traffic).await;
        DOWN_READY.store(false, Ordering::Release);
        chain_changed();
        info!("Port B: the LINK device went away");
        event = match ended {
            Either::First(e) => e,
            Either::Second(_) => {
                // a pipe failed with the device still there: start over with a fresh controller
                drop(host);
                host = otg::fs_host().await;
                host.wait_for_device_event().await
            }
        };
    }
}
