//! Firmware updates of the main chip into the slot that isn't running (software.md §4.9). The Bluetooth module's
//! firmware goes past this, to [`crate::module`] (`FwTarget::Module`).
//!
//! - `odkvmctl update` sends a raw image. The first sector must be one this chip boots
//!   ([`crate::chip::slots::prepare`]).
//! - Every sector but the first is written as it arrives. The first one is written only once the key on the KVM confirms
//!   the update, so until then the slot holds no bootable image.
//! - The new image starts on trial ([`crate::chip::slots::start_other`]) and keeps itself ([`buy`]) once Hub-0 is up
//!   and a link answers ([`crate::selftest`]). If it doesn't, the old one comes back.
//!
//! How the slots and the trial work is each chip's: [`crate::chip::slots`].

use core::cell::Cell;
use core::sync::atomic::{AtomicI32, Ordering};

use defmt::{info, warn};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::Timer;
use kvm_core::engine::FwOp;
use kvm_proto::crc::Crc32;
use kvm_proto::ctrl::FwState;
use kvm_proto::ctrl::diag::FwUpdates;

use crate::chip::slots::{self, SLOT_LEN};
use crate::chip::{self, CoreRawMutex};
use crate::flash::{self, SECTOR};
use crate::kvm;
use crate::uartlog::uart_log;

/// Requests from the engine; FwData is refused with Busy while a sector is being written, so this never fills.
pub static OPS: Channel<CriticalSectionRawMutex, FwOp, 16> = Channel::new();
/// The self-test asks for the buy through here, so the 4 KB work area is used by one task only.
static BUY: embassy_sync::signal::Signal<CriticalSectionRawMutex, ()> = embassy_sync::signal::Signal::new();

const SECTOR_LEN: usize = SECTOR as usize;

/// Where the running image lives and where an update goes (flash offsets).
#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
pub struct Layout {
    pub running: u32,
    pub other: u32,
}

static LAYOUT: Mutex<CoreRawMutex, Cell<Option<Layout>>> = Mutex::new(Cell::new(None));

pub fn layout() -> Option<Layout> {
    LAYOUT.lock(|l| l.get())
}

/// What the boot-time check of the slots found, for the diagnostics (`diag::id::FW_UPDATES`): low byte [`FwUpdates`], the
/// bits above what the check read. The first board left updates off without saying why (2026-11-11), and the defmt log
/// needs a probe.
pub static FOUND: AtomicI32 = AtomicI32::new(FwUpdates::ReadFailed as i32);

pub fn found(f: FwUpdates, detail: u32) {
    FOUND.store(((detail & 0x00FF_FFFF) << 8) as i32 | f as i32, Ordering::Relaxed);
}

/// Finds the slots; call once at boot, before `Info.caps` is built.
pub fn init() -> Option<Layout> {
    let l = slots::discover();
    LAYOUT.lock(|c| c.set(l));
    l
}

/// The self-test is satisfied: keep this image (does nothing unless it was started on trial).
pub fn buy() {
    BUY.signal(());
}

struct Receiving {
    size: u32,
    crc32: u32,
    crc: Crc32,
    next: u32,
    /// The sector being filled, and the first sector (written last).
    sector: [u8; SECTOR_LEN],
    first: [u8; SECTOR_LEN],
}

fn fail(why: &str) {
    warn!("firmware update failed: {}", why);
    uart_log!("firmware update FAILED: {}", why);
    kvm::with(|e| {
        e.set_fw_busy(false);
        e.set_fw_state(FwState::Failed, 0);
    });
}

/// Writes sector `index` of the image into the other slot, with the engine refusing FwData meanwhile.
fn write(l: Layout, index: u32, data: &[u8; SECTOR_LEN]) -> bool {
    kvm::with(|e| e.set_fw_busy(true));
    let ok = flash::write_sector(l.other + index * SECTOR, data);
    kvm::with(|e| e.set_fw_busy(false));
    ok
}

#[embassy_executor::task]
pub async fn run() -> ! {
    let mut rx: Option<Receiving> = None;
    loop {
        let op = match embassy_futures::select::select(OPS.receive(), BUY.wait()).await {
            embassy_futures::select::Either::First(op) => op,
            embassy_futures::select::Either::Second(()) => {
                if slots::keep() {
                    uart_log!("new firmware kept");
                }
                continue;
            }
        };
        let Some(l) = layout() else {
            fail("no second slot");
            continue;
        };
        match op {
            FwOp::Begin { size, crc32, .. } => {
                rx = None;
                if !(SECTOR..=SLOT_LEN).contains(&size) {
                    fail("image size");
                    continue;
                }
                // Whatever the other slot held is no longer bootable from here on.
                kvm::with(|e| e.set_fw_busy(true));
                let ok = chip::flash::erase(l.other);
                kvm::with(|e| e.set_fw_busy(false));
                if !ok {
                    fail("erase");
                    continue;
                }
                info!("receiving {} bytes for {=u32:#x}", size, l.other);
                rx = Some(Receiving {
                    size,
                    crc32,
                    crc: Crc32::new(),
                    next: 0,
                    sector: [0xFF; SECTOR_LEN],
                    first: [0xFF; SECTOR_LEN],
                });
            }
            FwOp::Data { offset, data } => {
                let Some(r) = rx.as_mut() else { continue };
                if offset != r.next || r.next + data.len() as u32 > r.size {
                    rx = None;
                    fail("data out of order");
                    continue;
                }
                // Chunks don't divide sectors evenly: split at the boundaries.
                let mut rest = &data[..];
                let mut ok = true;
                while ok && !rest.is_empty() {
                    let at = (r.next % SECTOR) as usize;
                    let n = rest.len().min(SECTOR_LEN - at);
                    r.sector[at..at + n].copy_from_slice(&rest[..n]);
                    r.crc.update(&rest[..n]);
                    r.next += n as u32;
                    rest = &rest[n..];
                    if r.next % SECTOR == 0 || r.next == r.size {
                        let index = (r.next - 1) / SECTOR;
                        if index == 0 {
                            r.first = r.sector;
                        } else {
                            ok = write(l, index, &r.sector);
                        }
                        r.sector = [0xFF; SECTOR_LEN];
                    }
                }
                if !ok {
                    rx = None;
                    fail("write");
                    continue;
                }
                let progress = r.next;
                kvm::with(|e| e.set_fw_state(FwState::Receiving, progress));
            }
            FwOp::Commit => {
                let Some(r) = rx.as_mut() else {
                    fail("commit without data");
                    continue;
                };
                if r.next != r.size || r.crc.finish() != r.crc32 {
                    rx = None;
                    fail("size or CRC mismatch");
                    continue;
                }
                if !slots::prepare(&mut r.first) {
                    rx = None;
                    fail("image kind");
                    continue;
                }
                // The engine now shows AwaitingKey; the key press arrives as Confirm.
                info!("image complete; waiting for the key");
            }
            FwOp::Confirm => {
                let Some(r) = rx.take() else {
                    fail("confirm without an image");
                    continue;
                };
                if !write(l, 0, &r.first) {
                    fail("write");
                    continue;
                }
                kvm::with(|e| e.set_fw_state(FwState::Done, r.size));
                info!("installed; restarting into {=u32:#x}", l.other);
                uart_log!("firmware update installed; restarting into {:#x}", l.other);
                // Let `odkvmctl` see Done (it polls every 250 ms).
                Timer::after_millis(800).await;
                slots::start_other(l);
            }
        }
    }
}
