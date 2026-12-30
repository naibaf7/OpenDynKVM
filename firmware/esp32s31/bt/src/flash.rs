//! The chip's flash, which both cores write: the settings and firmware updates on core 0, the Bluetooth bonds on core 1.
//!
//! - A write stops the other core for as long as it takes (esp-storage parks it by an interrupt: code and PSRAM are
//!   behind the cache that the write takes down). A sector's erase is 45 ms typically.
//! - Two cores that wrote at once would each wait for the other to stop. So one handle, behind a lock that is waited
//!   for with interrupts on.
//! - Only from thread mode, and never inside a critical section: the other core may be waiting for that one.

use core::cell::UnsafeCell;
use core::marker::PhantomData;
use core::sync::atomic::{AtomicBool, Ordering};

use esp_storage::FlashStorageError;

pub const SIZE: u32 = kvm_proto::s31image::layout::FLASH_LEN;
const SECTOR: u32 = 4096;

struct Shared {
    busy: AtomicBool,
    flash: UnsafeCell<Option<esp_storage::FlashStorage<'static>>>,
}

// SAFETY: `flash` is only touched by whoever set `busy`.
unsafe impl Sync for Shared {}

static SHARED: Shared = Shared { busy: AtomicBool::new(false), flash: UnsafeCell::new(None) };

/// Before anything reads or writes; once.
pub fn init(flash: esp_hal::peripherals::FLASH<'static>) {
    let f = esp_storage::FlashStorage::new(flash).multicore_auto_park();
    // SAFETY: nothing else uses it yet.
    unsafe { *SHARED.flash.get() = Some(f) };
}

/// Runs `f` on the flash; the other core waits its turn.
pub fn with<R>(f: impl FnOnce(&mut esp_storage::FlashStorage<'static>) -> R) -> Option<R> {
    while SHARED.busy.compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
        core::hint::spin_loop();
    }
    // SAFETY: `busy` is ours.
    let r = unsafe { &mut *SHARED.flash.get() }.as_mut().map(f);
    SHARED.busy.store(false, Ordering::Release);
    r
}

pub fn read(offset: u32, buf: &mut [u8]) -> bool {
    with(|f| f.read(offset, buf).is_ok()).unwrap_or(false)
}

/// Erases the sector at `offset`.
pub fn erase(offset: u32) -> bool {
    with(|f| f.erase(offset, offset + SECTOR).is_ok()).unwrap_or(false)
}

/// Programs erased flash; what of its words lies around `data` stays as it is.
pub fn program(offset: u32, data: &[u8]) -> bool {
    let mut done = 0;
    while done < data.len() {
        let at = offset + done as u32;
        let lead = (at % 4) as usize;
        let mut chunk = [0xFFu8; 256];
        let n = (data.len() - done).min(chunk.len() - lead);
        chunk[lead..lead + n].copy_from_slice(&data[done..done + n]);
        let len = (lead + n).next_multiple_of(4);
        if !with(|f| f.write_nor(at - lead as u32, &chunk[..len]).is_ok()).unwrap_or(false) {
            return false;
        }
        done += n;
    }
    true
}

/// What the bonds are kept through (`firmware/esp32c3/src/bonds.rs`), with esp-storage's names.
pub struct FlashStorage<'d>(PhantomData<&'d ()>);

impl FlashStorage<'static> {
    #[allow(clippy::new_without_default, reason = "as esp-storage's")]
    pub fn new() -> Self {
        FlashStorage(PhantomData)
    }

    pub fn read(&mut self, offset: u32, buf: &mut [u8]) -> Result<(), FlashStorageError> {
        with(|f| f.read(offset, buf)).unwrap_or(Err(FlashStorageError::IoError))
    }

    /// Writes `data` over what is there: the sector is erased and put back with it.
    pub fn write(&mut self, offset: u32, data: &[u8]) -> Result<(), FlashStorageError> {
        with(|f| f.write(offset, data)).unwrap_or(Err(FlashStorageError::IoError))
    }
}
