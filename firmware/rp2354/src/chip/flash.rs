//! The RP2354B's 2 MB flash, for the data store and the update writer (both on core 0, `crate::flash`).
//!
//! Layout (physical offsets, from `kvm_proto::rpimage::layout`; `cargo xtask dist` writes the partition table,
//! software.md §4.9):
//!
//! | Offset | Size | Use |
//! |---|---|---|
//! | 0 | 8 KB | partition table (boot ROM) |
//! | 8 KB | 896 KB | partition A: firmware |
//! | 904 KB | 896 KB | partition B: firmware (A/B pair with A) |
//! | 1800 KB | 244 KB | partition "data": config, keymap and macros (`kvm_core::store`, 61 sectors) |
//! | 2044 KB | 4 KB | left free (RP2350-E10 workaround block on A2 silicon) |
//!
//! Booted from a partition, XIP address 0x1000_0000 maps to that partition's start, but the ROM's erase and program
//! work on physical offsets. Reads of anything outside the running image therefore go through the untranslated XIP
//! alias ([`read`]).
//!
//! The data partition is used only once the partition table is known to be this one, or there is none (a debug
//! probe's image at the start of flash): on a board with the table of firmware before 0.1.51 it lies in that table's
//! partition B (`crate::flash::set_layout_ours`). The Bluetooth module's firmware is not kept here: the host software streams it
//! to the module through the RP2354B (`module.rs`).

use core::cell::RefCell;

use embassy_rp::flash::{Blocking, Flash};
use embassy_rp::peripherals::FLASH;
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::ThreadModeRawMutex;
use kvm_proto::rpimage::layout;

pub const SIZE: usize = 2 * 1024 * 1024;
pub const SECTOR: u32 = layout::SECTOR;
/// The partitions the partition table is expected to hold.
pub const PARTITION_A: u32 = layout::PARTITION_A_SECTOR * SECTOR;
pub const PARTITION_LEN: u32 = layout::PARTITION_SECTORS * SECTOR;
pub const DATA: u32 = layout::DATA_SECTOR * SECTOR;
pub const DATA_LEN: u32 = layout::DATA_SECTORS * SECTOR;
const _: () = assert!(PARTITION_A + 2 * PARTITION_LEN == DATA);

/// Uncached, untranslated XIP window (RP2350 datasheet §4.4).
const XIP_NOCACHE_NOALLOC_NOTRANSLATE_BASE: usize = 0x1C00_0000;

pub type RpFlash = Flash<'static, FLASH, Blocking, SIZE>;

static FLASH_DEV: Mutex<ThreadModeRawMutex, RefCell<Option<RpFlash>>> = Mutex::new(RefCell::new(None));

pub fn init(f: RpFlash) {
    FLASH_DEV.lock(|c| *c.borrow_mut() = Some(f));
}

/// Each call stalls XIP, and so both cores, for the duration.
fn with<R>(f: impl FnOnce(&mut RpFlash) -> R) -> R {
    FLASH_DEV.lock(|c| f(c.borrow_mut().as_mut().expect("flash not initialised")))
}

/// Reads at a physical offset, bypassing partition address translation and the XIP cache.
pub fn read(offset: u32, out: &mut [u8]) {
    let base = (XIP_NOCACHE_NOALLOC_NOTRANSLATE_BASE + offset as usize) as *const u8;
    for (i, b) in out.iter_mut().enumerate() {
        // SAFETY: inside the 16 MB XIP window; flash reads have no side effects.
        *b = unsafe { core::ptr::read_volatile(base.add(i)) };
    }
}

/// Erases the sector at a physical offset.
pub fn erase(offset: u32) -> bool {
    with(|f| f.blocking_erase(offset, offset + SECTOR).is_ok())
}

/// Programs erased flash at a physical offset. embassy-rp pads partial pages with 0xFF, which leaves the bytes around
/// `data` as they are.
pub fn program(offset: u32, data: &[u8]) -> bool {
    with(|f| f.blocking_write(offset, data).is_ok())
}
