//! The engine's Bluetooth side, whatever runs the radio (software.md §4.13): its state, what the engine sends it, and
//! what comes back. The messages are [`kvm_proto::link::bt`]'s on every board; `module.rs` carries them:
//! - RP2354B: over a serial link to an ESP32 module, on the board or on a front port, which it also programs;
//! - ESP32-S31: to the radio's tasks on the same chip.

use core::cell::RefCell;
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use defmt::info;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant};
use kvm_core::bt::BtOut;
use kvm_proto::ctrl::diag::BtModule;
use kvm_proto::link::bt::{BtMsg, Chip, Motion};
use kvm_proto::link::{MAX_MSG, Msg, Prio};

use crate::kvm;
use crate::uartlog::uart_log;

/// Bit n−1: device slot n's reports come (its last `Device` state said ready).
pub static DEVICES_LIVE: AtomicU8 = AtomicU8::new(0);
/// While a Bluetooth host's software talks to the KVM over the control service (software.md §8.1): its requests wait
/// in the module for the next exchange, so the link keeps its short interval until this long after the last one.
const CONTROL_BUSY: Duration = Duration::from_millis(500);
/// When the last control request from a Bluetooth host came (ms since boot; 0: none yet).
static CONTROL_AT: AtomicU32 = AtomicU32::new(0);

/// A Bluetooth host's software is talking to the KVM: its answers and next requests go at once.
pub fn control_busy() -> bool {
    let at = CONTROL_AT.load(Ordering::Relaxed);
    at != 0 && (Instant::now().as_millis() as u32).wrapping_sub(at) < CONTROL_BUSY.as_millis() as u32
}

/// What the main chip knows of its Bluetooth side (`Status.bt_module`, the diagnostics, the self-test; the log).
#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
#[repr(u8)]
pub enum State {
    /// Not looked yet.
    Unknown = 0,
    /// Not fitted (or a board before 0.16.0), and no dongle.
    Absent = 1,
    /// The link is up and it runs this firmware's version.
    Up = 2,
    /// Being programmed from the host software's stream.
    Programming = 3,
    /// Waiting for its `Hello` (after a reset, or after programming).
    Starting = 4,
    /// It runs another version, or none: waiting for the host software to stream this one's.
    NeedsUpdate = 5,
}

pub static STATE: AtomicU8 = AtomicU8::new(State::Unknown as u8);
pub static LINK_ERRORS: AtomicU32 = AtomicU32::new(0);

pub fn state() -> State {
    match STATE.load(Ordering::Relaxed) {
        1 => State::Absent,
        2 => State::Up,
        3 => State::Programming,
        4 => State::Starting,
        5 => State::NeedsUpdate,
        _ => State::Unknown,
    }
}

/// The state as hosts see it.
pub fn module(s: State) -> BtModule {
    match s {
        State::Unknown | State::Absent => BtModule::Absent,
        State::Starting => BtModule::Starting,
        State::Up => BtModule::Up,
        State::Programming => BtModule::Programming,
        State::NeedsUpdate => BtModule::NeedsUpdate,
    }
}

pub fn set_state(s: State) {
    STATE.store(s as u8, Ordering::Relaxed);
    kvm::with(|e| e.set_bt_module(module(s)));
}

/// The module's chip as last heard (`Chip` as a number): which image the host software streams for it.
pub static CHIP: AtomicU8 = AtomicU8::new(Chip::Unknown as u8);

pub fn set_chip(c: Chip) {
    if CHIP.swap(c as u8, Ordering::Relaxed) != c as u8 {
        uart_log!("Bluetooth module: {}", c.name());
    }
    kvm::with(|e| e.set_bt_chip(c));
}

pub fn chip() -> Chip {
    Chip::from_u8(CHIP.load(Ordering::Relaxed))
}

type Queue = Channel<CriticalSectionRawMutex, Msg, 24>;
pub static TO_BT_HI: Queue = Channel::new();
pub static TO_BT_LO: Queue = Channel::new();
/// The selected host's motion, coalesced until the link has room for it ([`Motion`]): one report waits at a time.
static MOTION: embassy_sync::blocking_mutex::Mutex<CriticalSectionRawMutex, RefCell<Motion>> =
    embassy_sync::blocking_mutex::Mutex::new(RefCell::new(Motion::new()));
pub static MOTION_READY: Signal<CriticalSectionRawMutex, ()> = Signal::new();

pub fn take_motion() -> Option<kvm_proto::link::bt::Out> {
    MOTION.lock(|m| m.borrow_mut().take())
}

/// The motion that waits, for the link to send, unless something was queued before it: the engine may queue that (the
/// position before a push onto a Mac's other display) between the link's look at the queue and its taking the motion,
/// from the other core.
pub fn next_motion() -> Option<kvm_proto::link::bt::Out> {
    MOTION.lock(|m| if TO_BT_HI.is_empty() { m.borrow_mut().take() } else { None })
}

/// Queues a message for the module; dropped (and counted) if the queue is full.
fn queue(m: &BtMsg) {
    let mut buf = [0u8; MAX_MSG];
    let Ok(n) = m.encode(&mut buf) else { return };
    let Ok(msg) = Msg::from_slice(&buf[..n]) else { return };
    let q = if m.prio() == Prio::High { &TO_BT_HI } else { &TO_BT_LO };
    if q.try_send(msg).is_err() {
        kvm::DROPPED.fetch_add(1, Ordering::Relaxed);
    }
}

/// Queues what the engine asks of the module; dropped while there is no module (or its link is down). Motion is
/// coalesced ([`Motion`]); anything else goes after the motion before it.
pub fn send(o: BtOut) {
    if state() != State::Up {
        return;
    }
    if let BtOut::Input { host, id, data } = &o
        && Motion::is_motion(*id)
    {
        if let Some((host, id, data)) = MOTION.lock(|m| m.borrow_mut().add(*host, *id, data)) {
            queue(&BtMsg::Input { host, id, data: &data });
        }
        MOTION_READY.signal(());
        return;
    }
    while let Some((host, id, data)) = take_motion() {
        queue(&BtMsg::Input { host, id, data: &data });
    }
    let m = match &o {
        BtOut::Input { host, id, data } => BtMsg::Input { host: *host, id: *id, data },
        BtOut::Select { host, pinned } => BtMsg::Select { host: *host, pinned: *pinned },
        BtOut::Pair { on, seconds } => BtMsg::Pair { on: *on, seconds: *seconds },
        BtOut::Forget(host) => BtMsg::Forget { host: *host },
        BtOut::Passkey { host, value } => BtMsg::Passkey { host: *host, value: *value },
        BtOut::Policy { host, policy } => BtMsg::Policy { host: *host, policy: *policy },
        BtOut::RequestState => BtMsg::RequestState,
        BtOut::Settle(host) => BtMsg::Settle { host: *host },
        BtOut::Scan { on, seconds } => BtMsg::Scan { on: *on, seconds: *seconds },
        BtOut::PairDevice(addr) => BtMsg::PairDevice { addr: *addr },
        BtOut::ForgetDevice(dev) => BtMsg::ForgetDevice { dev: *dev },
        BtOut::EraseAll => BtMsg::EraseAll,
        BtOut::RequestMap(dev) => BtMsg::RequestMap { dev: *dev },
        BtOut::DeviceOutput { dev, id, data } => BtMsg::DeviceOutput { dev: *dev, id: *id, data },
        BtOut::Control { host, data } => BtMsg::ControlReply { host: *host, data },
    };
    queue(&m);
}

/// A message from the module into the engine.
pub fn deliver(m: &[u8]) {
    let Ok(msg) = BtMsg::decode(m) else { return };
    match msg {
        BtMsg::Hello { proto, fw_version, .. } => {
            info!("Bluetooth module: protocol {}, firmware {=u32:#x}", proto, fw_version);
            kvm::with(|e| e.bt_hello(fw_version));
        }
        BtMsg::Host(h) => kvm::with(|e| e.bt_host(h)),
        BtMsg::Output { host, id, data } => kvm::with(|e| e.bt_output(host, id, data)),
        BtMsg::Event { kind, host, value } => kvm::with(|e| e.bt_event(kind, host, value)),
        BtMsg::DeviceInput { dev, id, data } => {
            let now = Instant::now().as_millis() as u32;
            kvm::with(|e| e.bt_device_input(dev, id, data, now));
        }
        BtMsg::Device { state, name } => {
            if let Some(bit) = state.dev.checked_sub(1).filter(|i| *i < 8).map(|i| 1u8 << i) {
                if state.ready() {
                    DEVICES_LIVE.fetch_or(bit, Ordering::Relaxed);
                } else {
                    DEVICES_LIVE.fetch_and(!bit, Ordering::Relaxed);
                }
            }
            kvm::with(|e| e.bt_device(state, name));
        }
        BtMsg::DeviceMap { dev, offset, total, data } => kvm::with(|e| e.bt_device_map(dev, offset, total, data)),
        BtMsg::Found { addr, rssi, appearance, name } => kvm::with(|e| e.bt_found(addr, rssi, appearance, name)),
        BtMsg::Log { text } => {
            let now = Instant::now().as_millis() as u32;
            kvm::with(|e| e.bt_log(text, now));
        }
        BtMsg::ControlRequest { host, data } => {
            let now = Instant::now().as_millis() as u32;
            CONTROL_AT.store(now.max(1), Ordering::Relaxed);
            kvm::with(|e| e.bt_control(host, data, now));
        }
        _ => {}
    }
}
