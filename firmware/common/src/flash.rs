//! The data partition (config, keymap, macros: `kvm_core::store`) and whole sectors for the update writer, over the
//! chip's flash ([`crate::chip::flash`], which says where things are). Both are used on core 0 only.
//!
//! The data partition is used only once the chip's partition table is known to be this firmware's
//! ([`set_layout_ours`]).

use core::sync::atomic::{AtomicBool, Ordering};

use kvm_proto::rpimage::layout;

use crate::chip::flash::{self, DATA};

pub const SECTOR: u32 = layout::SECTOR;
pub const DATA_LEN: u32 = layout::DATA_SECTORS * SECTOR;
pub const DATA_SECTORS: usize = layout::DATA_SECTORS as usize;

/// Whether the data partition is where this firmware has it (`update::init`).
static OURS: AtomicBool = AtomicBool::new(false);

/// The partition table is this firmware's, or there is none: the data partition may be used.
pub fn set_layout_ours(ours: bool) {
    OURS.store(ours, Ordering::Relaxed);
}

pub fn layout_ours() -> bool {
    OURS.load(Ordering::Relaxed)
}

/// Erases and programs one whole sector, then reads it back.
pub fn write_sector(offset: u32, data: &[u8; SECTOR as usize]) -> bool {
    let ok = flash::erase(offset) && flash::program(offset, data);
    let mut back = [0u8; 256];
    ok && data.chunks(256).enumerate().all(|(i, chunk)| {
        flash::read(offset + (i * 256) as u32, &mut back);
        back == chunk
    })
}

/// The data partition, as the store's flash (offsets relative to its start).
pub struct DataFlash;

impl kvm_core::store::Nor for DataFlash {
    fn read(&mut self, at: u32, buf: &mut [u8]) {
        flash::read(DATA + at, buf);
    }

    fn erase(&mut self, at: u32) -> bool {
        layout_ours() && at + SECTOR <= DATA_LEN && flash::erase(DATA + at)
    }

    fn program(&mut self, at: u32, data: &[u8]) -> bool {
        layout_ours() && at as usize + data.len() <= DATA_LEN as usize && flash::program(DATA + at, data)
    }
}
