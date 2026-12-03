//! USB mode (link-protocol.md §11): a PC on port A, the box a USB device ("OpenDynKVM Box (Type A/B)") and the
//! master of the LINK bus behind its port B. The KVM software sends LINK requests over the vendor HID interface
//! ([`kvm_proto::ext::usb`]); the box puts them on the bus with its own sequence numbers, retries, collects the
//! replies and sends them back. Requests for [`usb::LOCAL`] go to the box's own units through the same
//! [`kvm_proto::ext::Device`] the bus would use, so the box answers exactly as it would to the KVM.

use core::sync::atomic::Ordering;

use defmt::{info, warn};
use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Instant, Timer};
use embassy_usb::class::hid::{HidReader, HidWriter};
use kvm_proto::ext::frame::{Frame, MAX_WIRE, ctl};
use kvm_proto::ext::msg::{Msg, ty};
use kvm_proto::ext::usb::{self, Assembler, Info, ResultWriter, Status, Transact, op};
use kvm_proto::ext::{
    Action, DISCOVER_LISTEN_US, MAX_PAYLOAD, PROTOCOL_VERSION, REPLY_TIMEOUT_US, RETRIES, Receiver, RxEvent, addr,
};

use crate::board::Board;
use crate::{DEVICE, app, bootloader, now_ms, uart, usbfs};

pub type UsbDriver = usbfs::Driver;
pub type Reader = HidReader<'static, UsbDriver, { usb::REPORT_LEN }>;
pub type Writer = HidWriter<'static, UsbDriver, { usb::REPORT_LEN }>;

/// The box's own units answer at this address inside the [`kvm_proto::ext::Device`]; the host calls them
/// [`usb::LOCAL`].
const SELF_ADDR: u8 = addr::LAST;

struct Master {
    rx: Receiver,
    reader: uart::Reader,
    /// The next sequence number per address (device addresses), and one for broadcasts and `0x7E`.
    seq: [u8; 128],
    seq_other: u8,
}

impl Master {
    fn next_seq(&mut self, dst: u8) -> u8 {
        let s = if addr::is_device(dst) { &mut self.seq[dst as usize] } else { &mut self.seq_other };
        *s = (*s + 1) & ctl::SEQ;
        *s
    }

    /// Drops what came before (another master's noise, a late reply).
    fn flush(&mut self) {
        let rx = &mut self.rx;
        self.reader.drain(|b| {
            rx.push(b);
        });
        self.rx.reset();
    }

    /// Sends a request on the bus and gathers what comes back into `out`.
    async fn transact(&mut self, t: &Transact<'_>, out: &mut ResultWriter<'_>) -> Status {
        let discover = t.dst == addr::BROADCAST && t.ty == ty::DISCOVER;
        let silent = t.dst == addr::BROADCAST && !discover;
        let seq = self.next_seq(t.dst);
        let f = Frame { dst: t.dst, src: addr::MASTER, ctl: ctl::request(seq), ty: t.ty, payload: t.payload };
        let mut wire = [0u8; MAX_WIRE];
        let Ok(n) = f.encode(&mut wire) else { return Status::BadRequest };
        let tries = if discover || silent { 1 } else { 1 + RETRIES as usize };
        for _ in 0..tries {
            self.flush();
            uart::send(&wire[..n]);
            if silent {
                return Status::Ok;
            }
            let window = Duration::from_micros(if discover { DISCOVER_LISTEN_US } else { REPLY_TIMEOUT_US } as u64);
            let end = Instant::now() + window;
            let mut collided = false;
            let mut got = false;
            while Instant::now() < end {
                let _ = select(uart::IDLE.wait(), Timer::at(end.min(Instant::now() + Duration::from_millis(1)))).await;
                let (rx, reader) = (&mut self.rx, &mut self.reader);
                let mut done = false;
                reader.drain(|b| match rx.push(b) {
                    RxEvent::Frame => {
                        if let Some(r) = rx.frame()
                            && r.is_reply()
                            && r.dst == addr::MASTER
                            && r.seq() == seq
                        {
                            out.push(&usb::Reply { src: r.src, ty: r.ty, payload: r.payload });
                            got = true;
                            done |= !discover;
                        }
                    }
                    RxEvent::Error(_) => collided = true,
                    RxEvent::None => {}
                });
                if done {
                    return Status::Ok;
                }
            }
            if discover {
                // bytes still without a delimiter at the end of the window count as a collision too
                return if collided || self.rx.busy() { Status::Collision } else { Status::Ok };
            }
            if got {
                return Status::Ok;
            }
        }
        Status::NoReply
    }
}

/// The box's own units, as a device on the bus would answer them.
fn local(t: &Transact<'_>, seq: &mut u8, out: &mut ResultWriter<'_>) -> (Status, Action) {
    *seq = (*seq + 1) & ctl::SEQ;
    let mut wire = [0u8; MAX_WIRE];
    let mut app = app::BoxApp::new(crate::video::state(|s| s.board));
    let (len, action) = DEVICE.with(|d| {
        if d.address() != Some(SELF_ADDR) {
            // (re)claim the internal address: a host that has talked to the box within 3 s is its master
            let uid = d.identity().uid;
            let mut p = [0u8; MAX_PAYLOAD];
            let n = Msg::Assign { uid, addr: SELF_ADDR }.encode(&mut p).unwrap_or(0);
            let assign = Frame { dst: addr::UNASSIGNED, src: addr::MASTER, ctl: ctl::request(0), ty: ty::ASSIGN, payload: &p[..n] };
            let _ = d.handle(&assign, now_ms(), &mut app);
        }
        let f = Frame { dst: SELF_ADDR, src: addr::MASTER, ctl: ctl::request(*seq), ty: t.ty, payload: t.payload };
        let (r, a) = d.handle(&f, now_ms(), &mut app);
        let len = r.map(|r| {
            wire[..r.wire.len()].copy_from_slice(r.wire);
            r.wire.len()
        });
        (len, a)
    });
    let Some(len) = len else { return (Status::NoReply, action) };
    let mut rx = Receiver::new();
    for &b in &wire[..len] {
        if rx.push(b) == RxEvent::Frame
            && let Some(r) = rx.frame()
        {
            out.push(&usb::Reply { src: usb::LOCAL, ty: r.ty, payload: r.payload });
        }
    }
    (Status::Ok, action)
}

async fn send(writer: &mut Writer, op: u8, id: u8, msg: &[u8]) {
    for r in usb::reports(op | op::REPLY, id, msg) {
        if writer.write(&r).await.is_err() {
            return; // the host went away; it asks again
        }
    }
}

/// Serves the USB interface; bus requests block it for at most ~25 ms (a reply's retries).
#[embassy_executor::task]
pub async fn run(board: Board, mut reader: Reader, mut writer: Writer, id: kvm_proto::ext::Identity) -> ! {
    let mut asm = Assembler::new();
    let mut master = Master { rx: Receiver::new(), reader: uart::Reader::new(), seq: [0; 128], seq_other: 0 };
    let mut local_seq = 0u8;
    let mut report = [0u8; usb::REPORT_LEN];
    info!("USB mode: master of the LINK bus on port B");
    loop {
        let got = match select(reader.read(&mut report), Timer::after_millis(500)).await {
            Either::First(Ok(n)) => n,
            Either::First(Err(_)) => {
                Timer::after_millis(10).await;
                continue;
            }
            Either::Second(()) => {
                DEVICE.with(|d| d.tick(now_ms())); // the host stopped: the button and LED work on their own again
                continue;
            }
        };
        DEVICE.with(|d| d.tick(now_ms()));
        let (op_code, req_id, msg) = match asm.push(&report[..got]) {
            Ok(Some((o, i, m))) => {
                let mut copy = [0u8; usb::MAX_MESSAGE];
                copy[..m.len()].copy_from_slice(m);
                (o, i, (copy, m.len()))
            }
            Ok(None) => continue,
            Err(e) => {
                warn!("USB report dropped: {}", e);
                continue;
            }
        };
        let msg = &msg.0[..msg.1];
        let mut out = [0u8; usb::MAX_MESSAGE];
        match op_code {
            op::INFO => {
                let info = Info {
                    proto: PROTOCOL_VERSION,
                    bridge: usb::BRIDGE_VERSION,
                    kind: id.kind,
                    fw_version: id.fw_version,
                    hw_rev: id.hw_rev,
                    uid: id.uid,
                };
                let n = info.encode(&mut out).unwrap_or(0);
                send(&mut writer, op_code, req_id, &out[..n]).await;
            }
            op::TRANSACT => {
                let mut w = ResultWriter::new(&mut out, Status::Ok);
                let action = match Transact::decode(msg) {
                    Err(_) => {
                        w.set_status(Status::BadRequest);
                        Action::None
                    }
                    Ok(t) if t.dst == usb::LOCAL => {
                        let (s, a) = local(&t, &mut local_seq, &mut w);
                        w.set_status(s);
                        a
                    }
                    Ok(t) => {
                        let s = master.transact(&t, &mut w).await;
                        w.set_status(s);
                        Action::None
                    }
                };
                let n = w.finish();
                send(&mut writer, op_code, req_id, &out[..n]).await;
                match action {
                    Action::Reset => {
                        Timer::after_millis(20).await;
                        cortex_m::peripheral::SCB::sys_reset();
                    }
                    Action::Identify(seconds) => {
                        app::IDENTIFY_UNTIL.store(now_ms().wrapping_add(seconds as u32 * 1000), Ordering::Relaxed);
                        app::IDENTIFY.store(seconds > 0, Ordering::Relaxed);
                    }
                    Action::None => {}
                }
            }
            op::DFU => {
                let ok = msg.len() == 4 && u32::from_le_bytes([msg[0], msg[1], msg[2], msg[3]]) == usb::DFU_MAGIC;
                send(&mut writer, op_code, req_id, &[if ok { 0 } else { 1 }]).await;
                if ok {
                    info!("entering the ROM's USB DFU on port A");
                    Timer::after_millis(20).await;
                    usbfs::shutdown();
                    // the host sees the box leave before the ROM's DFU device appears
                    Timer::after_millis(100).await;
                    bootloader::enter();
                }
            }
            _ => send(&mut writer, op_code, req_id, &[]).await,
        }
        let _ = board;
    }
}
