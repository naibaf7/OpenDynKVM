//! The two firmware slots: ESP-IDF's `ota_0` and `ota_1`, and the OTA data that says which one the bootloader starts
//! ([`kvm_proto::s31image::ota`]).
//!
//! - An update writes the slot that isn't running, then an entry for it, marked new, and restarts.
//! - The new image finds itself marked new ([`trial`], early at boot), marks itself as on trial and starts a watchdog.
//!   Once it works it keeps itself ([`keep`]).
//! - If it doesn't, the watchdog (or a panic) restarts it: an image that starts already marked as on trial had its
//!   chance, so it marks itself as failed and restarts, and the bootloader goes by the other entry, the old image's.
//! - An image that doesn't get as far as [`trial`] is only caught by the bootloader, if that is built with ESP-IDF's
//!   rollback, which uses the same marks.

use core::cell::RefCell;

use critical_section::Mutex;
use defmt::{info, warn};
use esp_hal::peripherals::TIMG1;
use esp_hal::timer::timg::{MwdtStage, Wdt};
use kvm_proto::ctrl::diag::FwUpdates;
use kvm_proto::s31image::TABLE_MAGIC;
use kvm_proto::s31image::layout::{DATA, DATA_LEN, OTADATA, SLOT_0, SLOT_1, TABLE};
use kvm_proto::s31image::ota::{self, Entry, State};

use crate::chip::flash;
use crate::flash::SECTOR;
use crate::uartlog::uart_log;
use crate::update::{Layout, found};

pub const SLOT_LEN: u32 = kvm_proto::s31image::layout::SLOT_LEN;

/// As long as the RP2354B's boot ROM gives a new image.
const TRIAL_S: u64 = 17;

type Watchdog = Wdt<TIMG1<'static>>;
/// The trial's; None once the image is kept, or if it wasn't on trial.
static WATCHDOG: Mutex<RefCell<Option<Watchdog>>> = Mutex::new(RefCell::new(None));

fn entries() -> [Option<Entry>; 2] {
    [0, 1].map(|k| {
        let mut b = [0u8; ota::ENTRY_LEN];
        flash::read(OTADATA + k * SECTOR, &mut b);
        Entry::decode(&b)
    })
}

fn write(sector: usize, e: Entry) -> bool {
    let at = OTADATA + sector as u32 * SECTOR;
    flash::erase(at) && flash::program(at, &e.encode())
}

/// If this image was just installed, its trial starts here; if it already had one, the old image comes back. As early at
/// boot as the flash is up.
pub fn trial(mut watchdog: Watchdog) {
    let Some((sector, e)) = ota::active(entries()) else { return };
    match e.state {
        State::New => {
            watchdog.set_timeout(MwdtStage::Stage0, esp_hal::time::Duration::from_secs(TRIAL_S));
            watchdog.enable();
            write(sector, Entry { state: State::Trial, ..e });
            critical_section::with(|cs| *WATCHDOG.borrow_ref_mut(cs) = Some(watchdog));
            info!("new firmware, on trial");
        }
        State::Trial => {
            uart_log!("the new firmware failed its trial: going back");
            if write(sector, Entry { state: State::Failed, ..e }) {
                crate::chip::restart();
            }
        }
        _ => {}
    }
}

/// Offset and length of each partition in the table (esp-idf `esp_flash_partitions.h`), as the bootloader reads it.
fn partitions() -> heapless::Vec<(u32, u32), 8> {
    let mut found = heapless::Vec::new();
    for i in 0..found.capacity() as u32 {
        let mut b = [0u8; 32];
        flash::read(TABLE + i * b.len() as u32, &mut b);
        if b[..2] != TABLE_MAGIC {
            break;
        }
        let word = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
        let _ = found.push((word(4), word(8)));
    }
    found
}

/// Where the running image is: ESP-IDF's bootloader maps its first page at the last one of the flash's data window.
fn running() -> Option<u32> {
    use esp_hal::flash::{flash_mmu_drom_entries, flash_mmu_entry_offset};
    flash_mmu_entry_offset(flash_mmu_drom_entries().end - 1)
}

/// Checks that the partition table is this firmware's, and which slot runs. Records what it found (`update::FOUND`),
/// and whether the settings' partition may be used.
pub fn discover() -> Option<Layout> {
    let table = partitions();
    if table.is_empty() {
        warn!("no partition table: firmware updates over USB are off");
        found(FwUpdates::ReadFailed, 0);
        return None;
    }
    let missing = [(SLOT_0, SLOT_LEN), (SLOT_1, SLOT_LEN), (DATA, DATA_LEN), (OTADATA, 2 * SECTOR)]
        .iter()
        .enumerate()
        .fold(0, |m, (i, p)| m | (!table.contains(p) as u32) << i);
    if missing != 0 {
        warn!("not the KVM's partition table (missing: {=u32:#b}): firmware updates over USB are off", missing);
        found(FwUpdates::OtherLayout, missing);
        return None;
    }
    crate::flash::set_layout_ours(true);
    let booted = running();
    let (l, which) = match booted {
        Some(SLOT_0) => (Layout { running: SLOT_0, other: SLOT_1 }, FwUpdates::PartitionA),
        Some(SLOT_1) => (Layout { running: SLOT_1, other: SLOT_0 }, FwUpdates::PartitionB),
        _ => {
            warn!("running from {:?}, neither slot", booted);
            found(FwUpdates::UnknownPartition, booted.unwrap_or(0xFFFF_F000) >> 12);
            return None;
        }
    };
    info!("running from {=u32:#x}", l.running);
    found(which, 0);
    Some(l)
}

/// Keeps the running image if it is on trial; true if it was.
pub fn keep() -> bool {
    let Some(mut watchdog) = critical_section::with(|cs| WATCHDOG.borrow_ref_mut(cs).take()) else { return false };
    let kept = ota::active(entries()).is_some_and(|(sector, e)| write(sector, Entry { state: State::Kept, ..e }));
    // Not kept: it goes on running, and the next start takes it for failed.
    watchdog.disable();
    kept
}

/// Checks the first sector of an update.
pub fn prepare(first: &mut [u8; SECTOR as usize]) -> bool {
    let ok = kvm_proto::s31image::check(first);
    if !ok {
        warn!("not an ESP32-S31 image");
    }
    ok
}

/// Restarts into the other slot's image, on trial.
pub fn start_other(l: Layout) {
    let (sector, e) = ota::switch(entries(), (l.other == SLOT_1) as usize);
    if write(sector, e) {
        crate::chip::restart();
    }
}
