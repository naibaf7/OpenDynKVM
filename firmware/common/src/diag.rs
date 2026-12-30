//! The main chip's own measurements for the diagnostics (software.md §8.4), handed to the engine every 2 s:
//! - its clocks and why it last reset ([`crate::chip::diag`]);
//! - its die temperature and the PWR port's CC (read by [`crate::power::monitor`]);
//! - Hub-0 on the USB root port, and the D+/D− swap of errata E1 ([`crate::usbh`]);
//! - what the Bluetooth side counted ([`crate::bt`], [`crate::module`]; its state goes to the engine directly).

use core::sync::atomic::{AtomicBool, AtomicI16, AtomicU8, AtomicU16, Ordering};

use embassy_time::Timer;
use kvm_core::diag::BoardDiag;
use kvm_proto::ctrl::Speed;

use crate::{bt, chip, host, kvm, module, power, update, usbh};

/// Tenths of a °C; `i16::MIN` until the first reading.
pub static TEMP_DC: AtomicI16 = AtomicI16::new(i16::MIN);
/// The PWR port's CC, the higher of CC1 and CC2.
pub static PWR_CC_MV: AtomicU16 = AtomicU16::new(0);
/// What Hub-0 attached as on the root port (`ctrl::Speed`; 0 = nothing attached).
pub static ROOT_SPEED: AtomicU8 = AtomicU8::new(0);
/// The USB PHY swaps D+/D− (errata E1), and the root port found that out at run time.
pub static PHY_SWAP: AtomicBool = AtomicBool::new(false);
pub static PHY_SWAP_FOUND: AtomicBool = AtomicBool::new(false);

const PERIOD_S: u64 = 2;

#[embassy_executor::task]
pub async fn run() -> ! {
    loop {
        let temp = TEMP_DC.load(Ordering::Relaxed);
        let d = BoardDiag {
            reset: chip::diag::reset_cause(),
            temp_dc: (temp != i16::MIN).then_some(temp),
            clocks: chip::diag::clocks().await,
            hub0_speed: Speed::from_u8(ROOT_SPEED.load(Ordering::Relaxed)).unwrap_or(Speed::Unknown),
            hub0_up: host::HUB0_UP.load(Ordering::Relaxed),
            hub0_held: power::HUB0_HELD.load(Ordering::Relaxed),
            phy_swap: PHY_SWAP.load(Ordering::Relaxed),
            phy_swap_found: PHY_SWAP_FOUND.load(Ordering::Relaxed),
            pwr_cc_mv: PWR_CC_MV.load(Ordering::Relaxed),
            bt_link_errors: bt::LINK_ERRORS.load(Ordering::Relaxed),
            fw_updates: update::FOUND.load(Ordering::Relaxed),
            hub0_errors: host::HUB0_ERRORS.load(Ordering::Relaxed),
            enum_fails: host::ENUM_FAILS.load(Ordering::Relaxed),
            front_slots: usbh::slots(),
            board: module::diag(),
        };
        kvm::with(|e| {
            e.set_board_diag(d);
            e.set_sound(crate::audio::info());
            crate::audio::set_levels(e.sound_levels());
        });
        Timer::after_secs(PERIOD_S).await;
    }
}
