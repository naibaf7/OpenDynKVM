//! The status LED: one SK6812SIDE-A on PA7 through the 74AHCT1G125 (hardware block 7).
//!
//! 24 bits, green-red-blue, MSB first, timed on the cycle counter with the interrupts off (~30 µs; the LINK UART's
//! DMA keeps receiving meanwhile). SK6812: T0H 0.3 µs, T1H 0.6 µs, bit 1.25 µs (±0.15 µs), reset ≥ 80 µs low.

use crate::board::{LED, cycles};

const T0H: u32 = cycles::from_us(3) / 10;
const T1H: u32 = cycles::from_us(6) / 10;
const BIT: u32 = cycles::from_us(125) / 100;

pub fn show(r: u8, g: u8, b: u8) {
    let word = (g as u32) << 16 | (r as u32) << 8 | b as u32;
    critical_section::with(|_| {
        for i in (0..24).rev() {
            let start = cycles::now();
            LED.set(true);
            cycles::wait_since(start, if word & 1 << i != 0 { T1H } else { T0H });
            LED.set(false);
            cycles::wait_since(start, BIT);
        }
    });
    // the latch: the line stays low for the next >= 80 µs
}

/// `c` scaled by `level` (0-255).
pub fn dim(c: [u8; 3], level: u8) -> [u8; 3] {
    c.map(|v| ((v as u16 * level as u16) / 255) as u8)
}

/// The input colours: A, B, C.
pub const INPUT_COLOURS: [[u8; 3]; 3] = [[0, 180, 255], [255, 0, 200], [255, 140, 0]];
