//! The middle rear port (PC3 on AT32F405 #1, PC4 on #2, boards from 0.21.0): OTGFS1 as the RP2354B asks
//! (scratch/4USB.md §3.3).
//!
//! The RP2354B watches the port's CC (its TUSB320) and sends a [`PortMode`]:
//! - `Off`: nothing attached; the controller in reset, D+ / D− released.
//! - `Device`: a PC. The FS device serves the descriptor set, as OTGHS1 does behind the PC hub.
//! - `Host`: the KVM sources and the partner sinks: a USB host for a LINK box. The box's reports travel to the
//!   RP2354B and back as `BoxReport`s, untouched: the RP2354B is the master of the chain (link-protocol.md §4).
//! - `Discover`: the partner sources, so it may be a PC, a charger or a powered box. Device first, for
//!   [`RESET_WINDOW`]: a bus reset within it means a PC. Without one, one host probe, since a box's Port A is a
//!   device that waits for its host. The answer goes to the RP2354B as a [`PortEvent`], and the port stays in the
//!   mode the event names.
//!
//! The sink gate (PB5) follows the `PortMode` at once (`board::sink_hold`, from the service task).

use core::sync::atomic::{AtomicU8, Ordering};

use defmt::info;
use embassy_futures::join::join;
use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer, with_timeout};
use embassy_usb_driver::host::{DeviceEvent, UsbHostController, UsbPipe};
use embassy_usb_synopsys_otg::host::OtgHost;
use heapless::Vec;
use kvm_proto::link::LinkMsg;
use kvm_proto::link::msg::{Attached, BOX_REPORT_LEN, PortEvent, PortMode, PortRole};
use static_cell::StaticCell;

use crate::otg::{self, Attach, FsRole};
use crate::{link, usb};

/// How long the port is a device, waiting for a PC's bus reset, before it probes for a box.
const RESET_WINDOW: Duration = Duration::from_millis(300);
/// How long the probe waits for a device to connect (the controller's start, its connect detection and the 70 ms
/// bus reset of the host driver included).
const PROBE_WINDOW: Duration = Duration::from_millis(300);

/// The mode the RP2354B asked for last.
pub static MODE: Signal<CriticalSectionRawMutex, PortMode> = Signal::new();
/// `BoxReport`s from the RP2354B, for the box's OUT endpoint.
pub static BOX_OUT: Channel<CriticalSectionRawMutex, Vec<u8, BOX_REPORT_LEN>, 4> = Channel::new();

static CURRENT_MODE: AtomicU8 = AtomicU8::new(PortMode::Off as u8);
static ATTACHED: AtomicU8 = AtomicU8::new(Attached::Nothing as u8);

/// For `PortStatus`: the mode, the controller's role and what is attached to the host.
pub fn status() -> (PortMode, PortRole, Attached) {
    let mode = PortMode::from_u8(CURRENT_MODE.load(Ordering::Relaxed)).unwrap_or(PortMode::Off);
    let role = match otg::fs_role() {
        FsRole::Off => PortRole::Off,
        FsRole::Device => PortRole::Device,
        FsRole::Host => PortRole::Host,
    };
    let attached = Attached::from_u8(ATTACHED.load(Ordering::Relaxed)).unwrap_or(Attached::Nothing);
    (mode, role, attached)
}

fn set_mode(m: PortMode) {
    CURRENT_MODE.store(m as u8, Ordering::Relaxed);
    usb::STATUS_DIRTY.signal(());
}

fn set_attached(a: Attached) {
    ATTACHED.store(a as u8, Ordering::Relaxed);
    usb::STATUS_DIRTY.signal(());
}

/// The next mode the RP2354B asks for that isn't `current`: the same mode again (with only the sink gate changed, or
/// repeated) leaves the port as it is, so a PC on it stays connected.
async fn next_mode(current: PortMode) -> PortMode {
    loop {
        let m = MODE.wait().await;
        if m != current {
            return m;
        }
    }
}

async fn event(e: PortEvent) {
    info!("middle port: {}", e);
    link::send(&LinkMsg::PortEvent(e)).await;
}

/// Buffers the host driver may still write to after a session is cut short: static, never on a stack.
struct Bufs {
    enumerate: &'static mut [u8; kvm_usbhost::CONFIG_MAX],
    report: &'static mut [u8; BOX_REPORT_LEN],
}

#[embassy_executor::task]
pub async fn run() -> ! {
    static ENUMERATE: StaticCell<[u8; kvm_usbhost::CONFIG_MAX]> = StaticCell::new();
    static REPORT: StaticCell<[u8; BOX_REPORT_LEN]> = StaticCell::new();
    let mut bufs =
        Bufs { enumerate: ENUMERATE.init([0; kvm_usbhost::CONFIG_MAX]), report: REPORT.init([0; BOX_REPORT_LEN]) };
    let mut mode = PortMode::Off;
    loop {
        set_mode(mode);
        mode = match mode {
            PortMode::Off => {
                otg::fs_off().await;
                next_mode(PortMode::Off).await
            }
            PortMode::Device => {
                otg::fs_device().await;
                next_mode(PortMode::Device).await
            }
            PortMode::Host => match select(host_loop(None, &mut bufs), next_mode(PortMode::Host)).await {
                Either::First(never) => never,
                Either::Second(m) => m,
            },
            PortMode::Discover => discover(&mut bufs).await,
        };
        set_attached(Attached::Nothing);
    }
}

/// `Discover`: device first, then one host probe; the port then stays in the mode the result names (a device, or a
/// host when the probe found a device) until the RP2354B asks for another. Returns that next mode.
async fn discover(bufs: &mut Bufs) -> PortMode {
    otg::fs_device().await;
    let before = otg::RESETS[otg::Port::Fs as usize].load(Ordering::Relaxed);
    let reset_seen = async {
        let end = Instant::now() + RESET_WINDOW;
        while Instant::now() < end {
            if otg::RESETS[otg::Port::Fs as usize].load(Ordering::Relaxed) != before {
                return true;
            }
            Timer::after_millis(5).await;
        }
        false
    };
    match select(reset_seen, next_mode(PortMode::Discover)).await {
        Either::Second(m) => return m,
        Either::First(true) => {
            event(PortEvent::Pc).await;
            set_mode(PortMode::Device);
            return next_mode(PortMode::Device).await;
        }
        Either::First(false) => {}
    }
    let probe = async {
        let mut host = otg::fs_host().await;
        match with_timeout(PROBE_WINDOW, host.wait_for_device_event()).await {
            Ok(DeviceEvent::Connected(_)) => {
                let attach = otg::open_link(&mut host, bufs.enumerate).await;
                Some((host, attach))
            }
            _ => None,
        }
    };
    let found = match select(probe, next_mode(PortMode::Discover)).await {
        Either::First(found) => found,
        Either::Second(m) => return m,
    };
    let Some(first) = found else {
        // a charger, or a PC that doesn't talk yet: a device again, so it finds the KVM when it wakes
        event(PortEvent::Nothing).await;
        otg::fs_device().await;
        set_mode(PortMode::Device);
        return next_mode(PortMode::Device).await;
    };
    set_mode(PortMode::Host);
    match select(host_loop(Some(first), bufs), next_mode(PortMode::Host)).await {
        Either::First(never) => never,
        Either::Second(m) => m,
    }
}

/// The host role, for as long as the mode lasts: a fresh controller whenever a session ends with a broken pipe.
async fn host_loop(mut first: Option<(OtgHost<'static>, Attach)>, bufs: &mut Bufs) -> ! {
    loop {
        let (mut host, attach) = match first.take() {
            Some((h, a)) => (h, Some(a)),
            None => (otg::fs_host().await, None),
        };
        host_sessions(&mut host, attach, bufs).await;
        drop(host);
    }
}

/// Devices on the port, one after the other; returns when a pipe breaks with the device still there.
async fn host_sessions(host: &mut OtgHost<'static>, mut attach: Option<Attach>, bufs: &mut Bufs) {
    loop {
        let a = match attach.take() {
            Some(a) => a,
            None => match host.wait_for_device_event().await {
                DeviceEvent::Connected(_) => otg::open_link(host, bufs.enumerate).await,
                _ => continue,
            },
        };
        let (mut ep_in, mut ep_out) = match a {
            Attach::Link(i, o) => (i, o),
            Attach::Foreign | Attach::Failed => {
                set_attached(Attached::Foreign);
                event(PortEvent::Foreign).await;
                let e = loop {
                    match host.wait_for_device_event().await {
                        DeviceEvent::Disconnected => break None,
                        DeviceEvent::Connected(_) => break Some(otg::open_link(host, bufs.enumerate).await),
                        _ => {}
                    }
                };
                set_attached(Attached::Nothing);
                event(PortEvent::Gone).await;
                attach = e;
                continue;
            }
        };
        set_attached(Attached::LinkBox);
        while BOX_OUT.try_receive().is_ok() {} // meant for an earlier box
        event(PortEvent::LinkBox).await;
        let report = &mut *bufs.report;
        let traffic = join(
            async {
                loop {
                    let r = BOX_OUT.receive().await;
                    if ep_out.request_out(&r, true).await.is_err() {
                        return;
                    }
                }
            },
            async {
                loop {
                    match ep_in.request_in(&mut report[..]).await {
                        Ok(n) => link::send(&LinkMsg::BoxReport { data: &report[..n] }).await,
                        Err(_) => return,
                    }
                }
            },
        );
        let ended = select(host.wait_for_device_event(), traffic).await;
        set_attached(Attached::Nothing);
        event(PortEvent::Gone).await;
        match ended {
            Either::First(DeviceEvent::Connected(_)) => attach = Some(otg::open_link(host, bufs.enumerate).await),
            Either::First(_) => {}
            Either::Second(_) => return,
        }
    }
}
