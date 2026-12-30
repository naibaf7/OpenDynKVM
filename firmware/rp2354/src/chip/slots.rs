//! The RP2354B's two firmware slots: the A/B partitions of the boot ROM (RP2350 datasheet §5.1.16–5.1.17).
//!
//! - An update is a raw image linked at 0x1000_0000 (`cargo xtask dist` → `kvm-rp2354.bin`). Its first sector must hold
//!   an RP2350 Arm IMAGE_DEF, which gets the *try before you buy* flag here ([`prepare`]).
//! - A FLASH_UPDATE reboot starts the new image under the boot ROM's 16.7 s watchdog. The image buys itself ([`keep`]),
//!   and the ROM then erases the old image's first sector. If it doesn't, the watchdog reboots into the old image, which
//!   stays the preferred one.
//!
//! The same image without the flag (UF2 drag-and-drop, `picotool`, a debug probe) boots normally and needs no buy.
//! Without a partition table (flashed by a debug probe), updates are not offered (`caps::FW_UPDATE`).

use defmt::{info, warn};
use embassy_rp::rom_data;
use kvm_proto::ctrl::diag::FwUpdates;
use kvm_proto::rpimage;

use crate::chip::flash::{DATA, DATA_LEN, PARTITION_A, PARTITION_LEN, SECTOR};
use crate::flash;
use crate::update::{Layout, found};

pub const SLOT_LEN: u32 = PARTITION_LEN;
const XIP_BASE: u32 = 0x1000_0000;
const SECTOR_LEN: usize = SECTOR as usize;

#[repr(C, align(4))]
struct Work([u8; SECTOR_LEN]);

mod pt {
    pub const PT_INFO: u32 = 0x0001;
    pub const PARTITION_LOCATION_AND_FLAGS: u32 = 0x0010;
    pub const LINK_TYPE_A_PARTITION: u32 = 1 << 1;
    pub const LINK_MASK: u32 = 0x7E;
}

fn sectors(location: u32) -> (u32, u32) {
    let first = location & 0x1FFF;
    let last = (location >> 13) & 0x1FFF;
    (first * SECTOR, (last + 1 - first) * SECTOR)
}

/// The partition the boot ROM last booted, from `get_sys_info(BOOT_INFO)` (datasheet §5.4.8.16): word 0 is
/// `0xttppbbdd`, `pp` the partition (0xFF: none).
fn boot_partition() -> Option<u8> {
    const BOOT_INFO: u32 = 0x0040;
    let mut info = [0u32; 5];
    let n = unsafe { rom_data::get_sys_info(info.as_mut_ptr(), info.len(), BOOT_INFO) };
    (n >= 2 && info[0] & BOOT_INFO != 0).then(|| (info[1] >> 16) as u8).filter(|&p| p != 0xFF)
}

/// Reads the partition table through the boot ROM and checks that it is the one `cargo xtask dist` writes: the A/B
/// pair and the data partition. Records what it found (`update::FOUND`), and whether the data partition may be used
/// ([`flash::set_layout_ours`]: the table is this one, or there is none).
pub fn discover() -> Option<Layout> {
    let mut work = Work([0; SECTOR_LEN]);
    let mut buf = [0u32; 16];
    let flags = pt::PT_INFO | pt::PARTITION_LOCATION_AND_FLAGS;
    let query = |buf: &mut [u32; 16]| unsafe { rom_data::get_partition_table_info(buf.as_mut_ptr(), buf.len(), flags) };
    let mut n = query(&mut buf);
    if n < 0 {
        // Not loaded after a watchdog boot, or changed since the ROM loaded it (datasheet §5.4.8.16): (re)load it.
        // Without the force, a table the ROM considers loaded is not read again, and the query fails the same way.
        let r = unsafe { rom_data::load_partition_table(work.0.as_mut_ptr(), work.0.len(), true) };
        n = query(&mut buf);
        if n < 0 {
            warn!("partition table: query {}, load {}: firmware updates over USB are off", n, r);
            found(FwUpdates::ReadFailed, (n as u8 as u32) | (r as u8 as u32) << 8);
            return None;
        }
    }
    let read = (buf[1] & 0x1FF) | (buf[0] & 0x7F) << 9 | (n.clamp(0, 255) as u32) << 16;
    if n >= 2 && buf[1] & 0x100 == 0 {
        info!("no partition table: firmware updates over USB are off");
        found(FwUpdates::NoTable, read);
        flash::set_layout_ours(true);
        return None;
    }
    if n < 10 || buf[0] & flags != flags || buf[1] & 0xFF != 3 {
        warn!(
            "not the KVM's partition table ({} words, {=u32:#x} {=u32:#x}): firmware updates over USB are off",
            n, buf[0], buf[1]
        );
        found(FwUpdates::OtherTable, read);
        return None;
    }
    let (a, b, data) = (sectors(buf[4]), sectors(buf[6]), sectors(buf[8]));
    let b_links_a = buf[7] & pt::LINK_MASK == pt::LINK_TYPE_A_PARTITION;
    let differs = (a != (PARTITION_A, PARTITION_LEN)) as u32
        | ((b != (PARTITION_A + PARTITION_LEN, PARTITION_LEN)) as u32) << 1
        | ((data != (DATA, DATA_LEN)) as u32) << 2
        | (!b_links_a as u32) << 3;
    if differs != 0 {
        warn!("unexpected partition table (A {:?}, B {:?}, data {:?}): firmware updates over USB are off", a, b, data);
        found(FwUpdates::OtherLayout, differs | (a.1 / SECTOR) << 4);
        return None;
    }
    flash::set_layout_ours(true);
    // Which partition runs: the QMI address translation the boot ROM set up. `flash_runtime_to_storage_addr` returns
    // the untranslated address in the XIP window, 0x1000_0000 + the flash offset (measured on the first board,
    // 2026-11-12: comparing it with the bare offset turned updates off). The bare offset and the partition the ROM
    // says it booted are fallbacks.
    let running = unsafe { rom_data::flash_runtime_to_storage_addr(XIP_BASE) } as u32;
    let booted = boot_partition();
    let pick = |r: u32| [a.0, b.0].iter().position(|&p| p == r);
    let (k, source) = match (pick(running.wrapping_sub(XIP_BASE)), pick(running), booted) {
        (Some(k), _, _) => (k, 0),
        (None, Some(k), _) => (k, 1),
        (None, None, Some(p @ (0 | 1))) => (p as usize, 2),
        _ => {
            warn!("running from {=u32:#x} (boot partition {:?}), outside the A/B pair", running, booted);
            found(FwUpdates::UnknownPartition, (running >> 12) & 0xFFFF | (booted.unwrap_or(0xFF) as u32) << 16);
            return None;
        }
    };
    let l = if k == 0 { Layout { running: a.0, other: b.0 } } else { Layout { running: b.0, other: a.0 } };
    info!("running from partition {} (source {})", if k == 0 { "A" } else { "B" }, source);
    found(if k == 0 { FwUpdates::PartitionA } else { FwUpdates::PartitionB }, source);
    Some(l)
}

/// Keeps the running image if it is on trial; true if it was.
pub fn keep() -> bool {
    let mut work = Work([0; SECTOR_LEN]);
    // The ROM rewrites flash here: like embassy-rp's own flash calls, run with core 1 parked in RAM and no
    // interrupts (XIP is gone meanwhile).
    embassy_rp::multicore::pause_core1();
    let r = critical_section::with(|_| unsafe { rom_data::explicit_buy(work.0.as_mut_ptr(), work.0.len() as u32) });
    embassy_rp::multicore::resume_core1();
    info!("explicit_buy: {}", r);
    // 0 only when this boot was a trial of a new image, which ran under the ROM's watchdog: this image is now the
    // one to boot, so stop it. Otherwise (not a trial, or the buy failed) leave the watchdog as it is.
    if r == 0 {
        embassy_rp::pac::WATCHDOG.ctrl().modify(|w| w.set_enable(false));
    }
    r == 0
}

/// Checks the first sector of an update and gives it the *try before you buy* flag.
pub fn prepare(first: &mut [u8; SECTOR_LEN]) -> bool {
    match rpimage::set_tbyb(first) {
        Ok(()) => true,
        Err(e) => {
            warn!("not an RP2350 Arm image: {}", e);
            false
        }
    }
}

/// Restarts into the other partition's image, on trial.
pub fn start_other(l: Layout) {
    const REBOOT_TYPE_FLASH_UPDATE: u32 = 0x0004;
    rom_data::reboot(REBOOT_TYPE_FLASH_UPDATE, 10, XIP_BASE + l.other, 0);
}
