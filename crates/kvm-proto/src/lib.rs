//! Wire formats shared by both firmwares and the host software (software.md §6–§8).
//!
//! - [`link`]: the 72-byte SPI frame between the RP2354B and each AT32F405, its go-back-N ARQ and messages.
//! - [`ext`]: the LINK chain to the extension devices over USB (switch boxes, input devices, displays;
//!   link-protocol.md).
//! - [`descset`]: the descriptor set the RP2354B sends to an AT32F405 (what a PC enumerates).
//! - [`ctrl`]: the control protocol spoken over the vendor HID interface by `odkvmctl`.
//! - [`rpimage`]: the RP2350 image metadata an RP2354B update image must carry, and the RP2354B's flash layout.
//! - [`modimage`]: the Bluetooth module's firmware as the RP2354B keeps it.
#![cfg_attr(not(test), no_std)]

pub mod crc;
pub mod ctrl;
pub mod descset;
pub mod ext;
pub mod link;
pub mod modimage;
pub mod place;
pub mod rpimage;
pub mod s31image;
pub mod wire;

/// A version as carried in `Hello` and `Info`: `major << 16 | minor << 8 | patch`.
pub const fn version_u32(major: u8, minor: u8, patch: u8) -> u32 {
    (major as u32) << 16 | (minor as u32) << 8 | patch as u32
}

/// The firmware's version, the same on the main chip and both AT32F405s (DEVELOPMENT.md "Versions"): the host software's version
/// of the release that last changed the firmware. It is never ahead of the host software and doesn't move with every
/// host release.
pub const FIRMWARE_VERSION: (u8, u8, u8) = (0, 1, 86);

/// The board the firmware is built for (DEVELOPMENT.md "Versions"). A new major version is a different board; minor
/// versions are revisions of one. One RP2354B image serves 0.12.0, 0.21.0 and [`HARDWARE_VERSION_1`], the ESP32-S31
/// port ([`HARDWARE_VERSION_2`]) has its own. The board carries no ID, so this is the version `Info` reports, or
/// [`HARDWARE_VERSION_PCS4`] on a board with four rear PC ports.
pub const HARDWARE_VERSION: (u8, u8, u8) = (0, 12, 0);

/// The first board with four rear PC ports (PC3 / PC4 on the middle ports, the PWR/SERVICE port gone) and the Aux 1
/// front port. The firmware tells it from the boards before by the straps of its service switches and its CC
/// controllers (scratch/4USB_firmware_plan.md §2), and then reports this version (`ctrl::caps::PCS4`). Boards 0.13.0 to
/// 0.20.0 were never built.
pub const HARDWARE_VERSION_PCS4: (u8, u8, u8) = (0, 21, 0);

/// The production board: 0.21.0's circuit and pins, and the RP2354B's image. It tells itself apart by a 10 kΩ pull-up on
/// DBG_TX (GPIO36), which the firmware reads at boot.
pub const HARDWARE_VERSION_1: (u8, u8, u8) = (1, 0, 0);

/// The ESP32-S31 port (experimental): that chip in place of the RP2354B and the Bluetooth module, with its own image.
/// The rest is 0.21.0's.
pub const HARDWARE_VERSION_2: (u8, u8, u8) = (2, 0, 0);

#[cfg(test)]
mod tests {
    #[test]
    fn the_firmware_is_never_ahead_of_the_host_software() {
        // This crate's version is the workspace's, the host software's.
        let host: std::vec::Vec<u8> = env!("CARGO_PKG_VERSION").split('.').map(|p| p.parse().unwrap()).collect();
        let (a, b, c) = super::FIRMWARE_VERSION;
        assert!([a, b, c] <= [host[0], host[1], host[2]], "firmware {a}.{b}.{c}, host {host:?}");
    }
}
