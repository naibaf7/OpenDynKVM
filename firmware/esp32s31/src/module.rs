//! The Bluetooth side is on this chip ([`kvm_s31_bt`], on core 1): here its messages pass between it and the engine's
//! side ([`crate::bt`]), as the RP2354B's `module.rs` passes them over a serial link. There is no module to look for,
//! to program or to take from a front port.

use defmt::unwrap;
use embassy_executor::Spawner;
use embassy_futures::select::{select, select3};
use embassy_usb_host::handler::EnumerationInfo;
use kvm_core::Engine;
use kvm_core::diag::BoardModule;
use kvm_core::engine::{FwOp, Probed};
use kvm_proto::ctrl::Port;
use kvm_proto::link::bt::{BtMsg, Chip};
use kvm_proto::link::{MAX_MSG, Msg};
use kvm_s31_bt::link;

use crate::{bt, kvm};

/// Both directions, on core 0.
pub fn start(spawner: Spawner) {
    kvm::with(|e| e.set_bt_fitted(true));
    bt::set_chip(Chip::Esp32S31);
    bt::set_state(bt::State::Starting);
    spawner.spawn(unwrap!(from_radio()));
    spawner.spawn(unwrap!(to_radio()));
}

#[embassy_executor::task]
async fn from_radio() -> ! {
    loop {
        let m = link::receive().await;
        if matches!(BtMsg::decode(&m), Ok(BtMsg::Hello { .. })) {
            bt::set_state(bt::State::Up);
        }
        bt::deliver(&m);
    }
}

/// What the engine asks for, in the order the serial link has: reports, the motion that waits, the rest.
#[embassy_executor::task]
async fn to_radio() -> ! {
    loop {
        if let Ok(m) = bt::TO_BT_HI.try_receive() {
            link::FROM_RP.send(m).await;
        } else if !link::FROM_RP.is_full()
            && let Some((host, id, data)) = bt::take_motion()
        {
            let mut buf = [0u8; MAX_MSG];
            if let Ok(n) = (BtMsg::Input { host, id, data: &data }).encode(&mut buf)
                && let Ok(m) = Msg::from_slice(&buf[..n])
            {
                link::FROM_RP.send(m).await;
            }
        } else if let Ok(m) = bt::TO_BT_LO.try_receive() {
            link::FROM_RP.send(m).await;
        } else {
            let more = select(bt::TO_BT_HI.ready_to_receive(), bt::TO_BT_LO.ready_to_receive());
            select3(more, bt::MOTION_READY.wait(), core::future::pending::<()>()).await;
        }
    }
}

/// An update of the Bluetooth module's firmware: there is none.
pub fn pass(_op: FwOp, _e: &mut Engine) -> bool {
    false
}

/// A board on a front port as the module: never wanted here.
pub fn offer(_handle: &crate::host::Handle, _info: &EnumerationInfo, _port: Port, _probed: &Probed) -> bool {
    false
}

pub fn offer_gone(_port: Port) {}

pub fn diag() -> BoardModule {
    BoardModule {
        sessions: 0,
        steps: 0,
        rom_error: 0,
        bulk_in: 0,
        bulk_out: 0,
        naks: 0,
        out_naks: 0,
        errors: 0,
        last_error: 0,
    }
}
