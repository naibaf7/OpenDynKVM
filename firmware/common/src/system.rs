//! Engine timers and reboots.

use core::sync::atomic::Ordering;

use embassy_futures::select::{Either, select};
use embassy_time::{Instant, Timer};
use kvm_proto::ctrl::RebootTarget;

use crate::link::{self, LinkCtl};
use crate::{chip, kvm, storage};

/// Runs the engine's `tick` (hotkey replays, report rates, autosave) at least every 100 ms.
#[embassy_executor::task]
pub async fn ticker() -> ! {
    loop {
        let now = Instant::now().as_millis() as u32;
        let errors = link::LINK_ERRORS.each_ref().map(|c| c.load(Ordering::Relaxed).min(u16::MAX as u32) as u16);
        let next = kvm::with(|e| {
            e.set_link_errors(errors);
            e.tick(now);
            e.deadline()
        });
        let wait = next.map_or(100, |d| d.saturating_sub(now).clamp(1, 100));
        let _ = select(Timer::after_millis(wait as u64), kvm::WAKE_TICKER.wait()).await;
    }
}

#[embassy_executor::task]
pub async fn reboots() -> ! {
    loop {
        let t = match select(kvm::REBOOT.wait(), Timer::after_secs(3600)).await {
            Either::First(t) => t,
            Either::Second(()) => continue,
        };
        // Let the response reach the PC first.
        Timer::after_millis(50).await;
        match t {
            RebootTarget::Normal => chip::restart(),
            RebootTarget::Bootloader => {
                // Its drive or port appears on the recovery port: the PWR/SERVICE port on 0.12.0, PC4 from 0.21.0 on
                // (`Board::usb_to_recovery`, `chip::restart_to_bootloader`).
                let rear4 = kvm::with_board(|b| {
                    b.usb_to_recovery();
                    b.kind.rear4() && !b.kind.degraded()
                });
                chip::restart_to_bootloader(rear4);
            }
            // The link loop owns the AT32F405's lines; it holds BOOT0 across a reset, and the ROM then offers USB
            // DFU to that PC (software.md §4.9) until the next reset.
            RebootTarget::At32Dfu1 => link::CTL[0].signal(LinkCtl::Dfu),
            RebootTarget::At32Dfu2 => link::CTL[1].signal(LinkCtl::Dfu),
            // Both AT32F405s get up to 5 more programming attempts: the count goes to flash before the restart.
            RebootTarget::At32Retry => {
                for k in 0..2 {
                    storage::set_at32_fails(k, 0).await;
                }
                chip::restart();
            }
        }
    }
}
