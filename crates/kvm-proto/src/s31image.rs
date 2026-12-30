//! The ESP32-S31 port's firmware image, an ESP-IDF application image for the ESP32-S31 (its image header: esp-idf
//! `esp_app_format.h`), and where things are in its 16 MB flash. Used by the firmware's update writer, by `odkvmctl`
//! and by `xtask`. Which firmware an image is says its [`FwId`](crate::rpimage::FwId), as in the RP2354B's.

/// The flash layout (`firmware/esp32s31/partitions.csv` is the same table; the test below compares them). The
/// bootloader is at 0x2000. The Bluetooth bonds are in the last four sectors.
pub mod layout {
    use crate::rpimage::layout::{DATA_SECTORS, SECTOR};

    /// The partition table, where the bootloader reads it. espflash writes it 4 KB before the first partition.
    pub const TABLE: u32 = 0x8000;
    pub const OTADATA: u32 = TABLE + SECTOR;
    /// One application slot.
    pub const SLOT_LEN: u32 = 4 * 1024 * 1024;
    pub const SLOT_0: u32 = 0x01_0000;
    pub const SLOT_1: u32 = SLOT_0 + SLOT_LEN;
    /// The settings: as many sectors as on the RP2354B, the same store.
    pub const DATA: u32 = SLOT_1 + SLOT_LEN;
    pub const DATA_LEN: u32 = DATA_SECTORS * SECTOR;
    pub const FLASH_LEN: u32 = 16 * 1024 * 1024;
    pub const BONDS: u32 = FLASH_LEN - 4 * SECTOR;

    const _: () = assert!(DATA + DATA_LEN <= BONDS);
}

/// How a partition table's entries begin.
pub const TABLE_MAGIC: [u8; 2] = [0xAA, 0x50];

const MAGIC: u8 = 0xE9;
/// `esp_chip_id_t`.
const CHIP_ID: u16 = 32;

/// Whether `image` starts as an ESP32-S31 application image does.
pub fn check(image: &[u8]) -> bool {
    image.len() >= 24 && image[0] == MAGIC && u16::from_le_bytes([image[12], image[13]]) == CHIP_ID
}

/// The OTA data (esp-idf `esp_flash_partitions.h`): one entry in each of its two sectors. The bootloader starts slot
/// (sequence number − 1) % 2 of the valid entry with the highest number, or slot 0 without one. An entry that is marked
/// as failed isn't valid, whether or not the bootloader was built with its rollback.
pub mod ota {
    pub const ENTRY_LEN: usize = 32;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[cfg_attr(feature = "defmt", derive(defmt::Format))]
    #[repr(u32)]
    pub enum State {
        /// Written by an update, not started yet.
        New = 0,
        /// Started, on trial.
        Trial = 1,
        Kept = 2,
        /// Its trial ended without [`State::Kept`].
        Failed = 4,
        Undefined = 0xFFFF_FFFF,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    #[cfg_attr(feature = "defmt", derive(defmt::Format))]
    pub struct Entry {
        pub seq: u32,
        pub state: State,
    }

    impl Entry {
        pub fn slot(self) -> usize {
            (self.seq.wrapping_sub(1) % 2) as usize
        }

        pub fn encode(self) -> [u8; ENTRY_LEN] {
            let mut b = [0xFF; ENTRY_LEN];
            b[..4].copy_from_slice(&self.seq.to_le_bytes());
            b[24..28].copy_from_slice(&(self.state as u32).to_le_bytes());
            b[28..].copy_from_slice(&crc(self.seq).to_le_bytes());
            b
        }

        /// The entry in a sector; None if there is none.
        pub fn decode(b: &[u8; ENTRY_LEN]) -> Option<Entry> {
            let word = |at: usize| u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]);
            let seq = word(0);
            if seq == 0 || seq == u32::MAX || word(28) != crc(seq) {
                return None;
            }
            let state = match word(24) {
                0 => State::New,
                1 => State::Trial,
                2 => State::Kept,
                // Invalid (3) or aborted.
                3 | 4 => State::Failed,
                _ => State::Undefined,
            };
            Some(Entry { seq, state })
        }
    }

    /// `esp_rom_crc32_le(UINT32_MAX, &seq, 4)`: the reflected CRC-32 with an initial register of 0.
    fn crc(seq: u32) -> u32 {
        let mut c = 0u32;
        for b in seq.to_le_bytes() {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 };
            }
        }
        !c
    }

    /// Which of the two sectors the bootloader goes by, and its entry.
    pub fn active(entries: [Option<Entry>; 2]) -> Option<(usize, Entry)> {
        let valid = |k: usize| entries[k].filter(|e| e.state != State::Failed).map(|e| (k, e));
        match (valid(0), valid(1)) {
            (Some(a), Some(b)) => Some(if a.1.seq >= b.1.seq { a } else { b }),
            (a, b) => a.or(b),
        }
    }

    /// The sector and entry that make the bootloader start `slot` next, on trial. The active entry stays as it is.
    pub fn switch(entries: [Option<Entry>; 2], slot: usize) -> (usize, Entry) {
        let (sector, last) = active(entries).map_or((0, 0), |(k, e)| (1 - k, e.seq));
        let mut seq = last + 1;
        while (Entry { seq, state: State::New }).slot() != slot {
            seq += 1;
        }
        (sector, Entry { seq, state: State::New })
    }
}

#[cfg(test)]
mod tests {
    use super::ota::*;
    use super::*;

    #[test]
    fn the_partition_table_is_this_layout() {
        let csv = include_str!("../../../firmware/esp32s31/partitions.csv");
        let row = |name: &str| {
            let r = csv.lines().find(|l| l.split(',').next().unwrap().trim() == name).unwrap();
            let n = |i: usize| {
                let s = r.split(',').nth(i).unwrap().trim();
                u32::from_str_radix(s.strip_prefix("0x").unwrap(), 16).unwrap()
            };
            (n(3), n(4))
        };
        assert_eq!(row("otadata"), (layout::OTADATA, 0x2000));
        let first = csv.lines().find(|l| !l.starts_with('#')).unwrap();
        assert!(first.starts_with("otadata,"), "espflash puts the table right before it");
        assert_eq!(row("ota_0"), (layout::SLOT_0, layout::SLOT_LEN));
        assert_eq!(row("ota_1"), (layout::SLOT_1, layout::SLOT_LEN));
        assert_eq!(row("settings"), (layout::DATA, layout::DATA_LEN));
        assert_eq!(row("bonds"), (layout::BONDS, 0x4000));
    }

    #[test]
    fn only_this_chips_images() {
        let mut image = [0u8; 32];
        image[0] = 0xE9;
        image[12] = 32;
        assert!(check(&image));
        image[12] = 5;
        assert!(!check(&image));
        assert!(!check(&[0xFF; 32]));
        assert!(!check(&[0xE9]));
    }

    #[test]
    fn the_entry_is_esp_idfs() {
        // What esp-idf's otatool writes for sequence numbers 1 and 2.
        let e = Entry { seq: 1, state: State::Undefined }.encode();
        assert_eq!(e[28..], 0x4743_989Au32.to_le_bytes());
        let e = Entry { seq: 2, state: State::Undefined }.encode();
        assert_eq!(e[28..], 0x55F6_3774u32.to_le_bytes());
        assert_eq!(Entry::decode(&e), Some(Entry { seq: 2, state: State::Undefined }));
        assert_eq!(Entry::decode(&[0xFF; ENTRY_LEN]), None);
    }

    /// Updates back and forth, one of them failing its trial: the slot that runs next is always the one meant.
    #[test]
    fn slots_alternate_and_a_failed_trial_goes_back() {
        let mut flash: [Option<Entry>; 2] = [None, None];
        let mut runs = 0;
        for (n, fails) in [false, false, true, false, true, true, false].into_iter().enumerate() {
            let (sector, e) = switch(flash, 1 - runs);
            assert_ne!(active(flash).map(|a| a.0), Some(sector), "update {n} spares the running slot's entry");
            flash[sector] = Some(e);
            let (k, e) = active(flash).unwrap();
            assert_eq!((k, e.slot(), e.state), (sector, 1 - runs, State::New));
            flash[k] = Some(Entry { state: if fails { State::Failed } else { State::Kept }, ..e });
            if !fails {
                runs = 1 - runs;
            }
            assert_eq!(active(flash).map_or(0, |a| a.1.slot()), runs, "update {n}");
        }
    }
}
