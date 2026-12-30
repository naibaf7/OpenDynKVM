//! Where the module has its serial link: queues between the Bluetooth side (core 1) and the engine's (core 0,
//! `firmware/esp32s31/src/module.rs`). The names are the module's (`firmware/esp32c3/src/link.rs`), whose sources use
//! them; "RP" is the engine here.

use core::cell::RefCell;

use embassy_futures::select::{Either3, select3};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use kvm_proto::link::bt::{BtMsg, MAX_DEVICES};
use kvm_proto::link::{MAX_MSG, Msg, Prio};

static TO_RP_HI: Channel<CriticalSectionRawMutex, Msg, 16> = Channel::new();
static TO_RP_LO: Channel<CriticalSectionRawMutex, Msg, 32> = Channel::new();
/// The engine's messages for the Bluetooth side.
pub static FROM_RP: Channel<CriticalSectionRawMutex, Msg, 24> = Channel::new();

/// The newest report of each device whose report is its whole state (a pad's): only the newest ever waits.
static LATEST: Mutex<CriticalSectionRawMutex, RefCell<[Option<Msg>; MAX_DEVICES]>> =
    Mutex::new(RefCell::new([const { None }; MAX_DEVICES]));
static LATEST_READY: Signal<CriticalSectionRawMutex, ()> = Signal::new();

fn encode(m: &BtMsg) -> Option<Msg> {
    let mut buf = [0u8; MAX_MSG];
    let n = m.encode(&mut buf).ok()?;
    Msg::from_slice(&buf[..n]).ok()
}

/// Device `dev`'s report `m`, a whole state: it replaces the one still waiting, if one is.
#[cfg_attr(not(feature = "classic"), allow(dead_code))]
pub fn send_latest(dev: u8, m: &BtMsg) {
    if let (Some(i), Some(msg)) = ((dev as usize).checked_sub(1).filter(|i| *i < MAX_DEVICES), encode(m)) {
        LATEST.lock(|l| l.borrow_mut()[i] = Some(msg));
        LATEST_READY.signal(());
    }
}

/// Queues `m` for the engine; dropped if the queue is full.
pub fn send(m: &BtMsg) {
    let Some(msg) = encode(m) else { return };
    let _ = match m.prio() {
        Prio::High => TO_RP_HI.try_send(msg),
        Prio::Low => TO_RP_LO.try_send(msg),
    };
}

/// The next message for the engine: reports first, in their order, then the whole-state ones, then the rest.
pub async fn receive() -> Msg {
    loop {
        if let Ok(m) = TO_RP_HI.try_receive() {
            return m;
        }
        if let Some(m) = LATEST.lock(|l| l.borrow_mut().iter_mut().find_map(Option::take)) {
            return m;
        }
        match select3(TO_RP_HI.receive(), LATEST_READY.wait(), TO_RP_LO.receive()).await {
            Either3::First(m) | Either3::Third(m) => return m,
            Either3::Second(()) => {}
        }
    }
}
