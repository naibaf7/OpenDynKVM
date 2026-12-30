//! The module's flash, for the bonds ([`crate::bonds`]). The ESP32-S31 has its own
//! (`firmware/esp32s31/bt/src/flash.rs`), which it shares with the rest of the firmware.

pub use esp_storage::FlashStorage;

pub const SIZE: u32 = 4 * 1024 * 1024;
