//! The two USB devices of the chip (software.md §5.2), driven by `embassy-usb-synopsys-otg` through [`otg`]:
//! - [`Dev::Hs`], OTGHS1 behind the PC hub (PC1 on AT32F405 #1, PC2 on #2), always a device;
//! - [`Dev::Fs`], OTGFS1 on the middle rear port (PC3 on #1, PC4 on #2) while [`crate::port`] makes it a device.
//!
//! Both serve the same descriptor set through their own `kvm_usbdev` core, and everything between them and the
//! RP2354B carries the device it is for.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use embassy_futures::select::select;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Timer, with_timeout};
use heapless::Vec;
use kvm_proto::descset::MIC_EP;
use kvm_proto::link::LinkMsg;
use kvm_proto::link::msg::{CTRL_REQUEST_CHUNK, Dev, SET_REPORT_MAX, UsbState, fragments};
use kvm_usbdev::{Cmd, Volume};

use crate::link;
use crate::otg::Port;

/// The PC on this controller started to record: EP5 IN is the microphone's from here on.
pub static MIC_ON: [Signal<CriticalSectionRawMutex, ()>; 2] = [const { Signal::new() }; 2];

const FORWARD_TIMEOUT: Duration = Duration::from_millis(500);

pub type Report = Vec<u8, 64>;

pub struct CtrlReply {
    pub tag: u8,
    pub stall: bool,
    pub data: Vec<u8, 1024>,
}

/// What one device shares with the rest of the firmware.
pub struct DevState {
    /// Reports from the RP2354B for IN endpoints 1–7.
    pub in_queues: [Channel<CriticalSectionRawMutex, Report, 4>; 7],
    /// Commands for the USB core (descriptor set committed, attach, detach, wakeup).
    pub commands: Channel<CriticalSectionRawMutex, Cmd, 4>,
    /// The PC enabled remote wakeup.
    pub wake_enabled: AtomicBool,
    /// CRC-32 of the descriptor set the core serves.
    pub active_crc: AtomicU32,
}

impl DevState {
    const fn new() -> Self {
        Self {
            in_queues: [const { Channel::new() }; 7],
            commands: Channel::new(),
            wake_enabled: AtomicBool::new(false),
            active_crc: AtomicU32::new(0),
        }
    }
}

/// All zeros, so in .bss: the queues are 3 KB per device.
static DEVS: [DevState; 2] = [DevState::new(), DevState::new()];
/// The RP2354B's answer to a forwarded control request, per device (apart from [`DEVS`]: its initial value isn't
/// all zeros).
pub static CTRL_REPLY: [Signal<CriticalSectionRawMutex, CtrlReply>; 2] = [const { Signal::new() }; 2];
/// Each device's state as its core last reported it.
static USB_STATE: [AtomicU8; 2] = [const { AtomicU8::new(UsbState::Detached as u8) }; 2];

pub fn usb_state(d: Dev) -> UsbState {
    UsbState::from_u8(USB_STATE[d as usize].load(Ordering::Relaxed)).unwrap_or(UsbState::Detached)
}

pub fn dev(d: Dev) -> &'static DevState {
    &DEVS[d as usize]
}

pub fn port(d: Dev) -> Port {
    match d {
        Dev::Hs => Port::Hs,
        Dev::Fs => Port::Fs,
    }
}

/// The volume each PC set for its sound card ([`pack`]); bit [`RECORDING`]: it records.
static VOLUME: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];

const RECORDING: u32 = 1 << 17;

fn pack(v: Volume) -> u32 {
    v.volume as u16 as u32 | (v.muted as u32) << 16
}

/// Tells the RP2354B (again: it may have restarted).
pub fn send_volume(d: Dev) {
    let v = VOLUME[d as usize].load(Ordering::Relaxed);
    let _ = link::try_send(&LinkMsg::Volume {
        dev: d,
        muted: v & 1 << 16 != 0,
        volume: v as u16 as i16,
        recording: v & RECORDING != 0,
    });
}

pub static STATUS_DIRTY: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// The USB controllers run (they need the crystal); without it nothing touches their registers.
static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn running() -> bool {
    RUNNING.load(Ordering::Relaxed)
}

pub fn set_running() {
    RUNNING.store(true, Ordering::Relaxed);
}

/// Without USB: takes the RP2354B's commands (descriptor sets, attach) and drops them, so that the service task never
/// waits on a full queue.
#[embassy_executor::task]
pub async fn sink() -> ! {
    loop {
        let _ = select(dev(Dev::Hs).commands.receive(), dev(Dev::Fs).commands.receive()).await;
    }
}

/// Glue between a device core and the link.
pub struct Host {
    dev: Dev,
    next_tag: u8,
}

impl Host {
    pub const fn new(dev: Dev) -> Self {
        Self { dev, next_tag: 1 }
    }
}

impl kvm_usbdev::Host for Host {
    async fn command(&mut self) -> Cmd {
        dev(self.dev).commands.receive().await
    }

    fn load_set(&mut self, buf: &mut [u8]) -> usize {
        let n = crate::service::committed_set(buf);
        dev(self.dev).active_crc.store(kvm_proto::crc::crc32(&buf[..n]), Ordering::Relaxed);
        STATUS_DIRTY.signal(());
        n
    }

    fn soft_connect(&mut self, connected: bool) {
        crate::otg::soft_connect(port(self.dev), connected);
    }

    fn is_high_speed(&self) -> bool {
        port(self.dev).is_high_speed()
    }

    async fn delay_ms(&mut self, ms: u32) {
        Timer::after_millis(ms as u64).await
    }

    async fn forward(&mut self, setup: [u8; 8], data: &[u8], reply: &mut [u8]) -> Option<usize> {
        let tag = self.next_tag;
        self.next_tag = self.next_tag.wrapping_add(1).max(1);
        let reply_signal = &CTRL_REPLY[self.dev as usize];
        reply_signal.reset();
        for (offset, chunk) in fragments(data, CTRL_REQUEST_CHUNK) {
            link::send(&LinkMsg::CtrlRequest { dev: self.dev, tag, setup, offset, data: chunk }).await;
        }
        loop {
            let r = with_timeout(FORWARD_TIMEOUT, reply_signal.wait()).await.ok()?;
            if r.tag != tag {
                continue; // a late answer to an earlier request
            }
            if r.stall {
                return None;
            }
            let n = r.data.len().min(reply.len());
            reply[..n].copy_from_slice(&r.data[..n]);
            return Some(n);
        }
    }

    fn set_report(&mut self, iface: u8, report_type: u8, report_id: u8, data: &[u8]) {
        let data = &data[..data.len().min(SET_REPORT_MAX)];
        let _ = link::try_send(&LinkMsg::SetReport { dev: self.dev, iface, report_type, report_id, data });
    }

    fn protocol_changed(&mut self, iface: u8, protocol: u8) {
        let _ = link::try_send(&LinkMsg::ProtocolChanged { dev: self.dev, iface, protocol });
    }

    fn state_changed(&mut self, state: UsbState) {
        USB_STATE[self.dev as usize].store(state as u8, Ordering::Relaxed);
        STATUS_DIRTY.signal(());
    }

    fn isochronous(&mut self, ep: u8, on: bool) {
        port(self.dev).set_isochronous(ep.into(), on);
        if on && ep == 0x80 | MIC_EP {
            MIC_ON[self.dev as usize].signal(());
        }
    }

    fn volume_changed(&mut self, v: Volume) {
        // Only this device's core writes it.
        let a = &VOLUME[self.dev as usize];
        a.store(pack(v) | a.load(Ordering::Relaxed) & RECORDING, Ordering::Relaxed);
        send_volume(self.dev);
    }

    fn recording_changed(&mut self, recording: bool) {
        let a = &VOLUME[self.dev as usize];
        let v = a.load(Ordering::Relaxed) & !RECORDING;
        a.store(if recording { v | RECORDING } else { v }, Ordering::Relaxed);
        send_volume(self.dev);
    }

    fn wake_enabled_changed(&mut self, enabled: bool) {
        dev(self.dev).wake_enabled.store(enabled, Ordering::Relaxed);
        STATUS_DIRTY.signal(());
    }
}

/// Queues a report for IN endpoint `ep` (1–7) of `d`; a full queue drops its oldest report.
pub fn queue_report(d: Dev, ep: u8, data: &[u8]) {
    let Some(q) = dev(d).in_queues.get(ep.wrapping_sub(1) as usize) else { return };
    let Ok(r) = Report::from_slice(&data[..data.len().min(64)]) else { return };
    if let Err(embassy_sync::channel::TrySendError::Full(r)) = q.try_send(r) {
        let _ = q.try_receive();
        let _ = q.try_send(r);
    }
}
