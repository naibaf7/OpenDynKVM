//! How many samples the next USB frame carries.
//!
//! A DAC on its own clock (asynchronous) says how many samples it plays per 1 ms frame, as a 10.14 fixed-point number
//! on its feedback endpoint (USB 2.0 §5.12.4.2). Any other DAC follows the KVM's frames and gets 48 every time.

use crate::{FRAMES_PER_MS, MAX_FRAMES};

const NOMINAL: u32 = (FRAMES_PER_MS as u32) << 14;
/// A crystal is good to 0.1 %; anything further off than this (1 %) is a broken reading.
const TOLERANCE: u32 = NOMINAL / 100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Pacer {
    /// Samples per frame, 10.14.
    rate: u32,
    /// The part of a sample owed, 0.14.
    owed: u32,
}

impl Default for Pacer {
    fn default() -> Self {
        Self::new()
    }
}

impl Pacer {
    pub const fn new() -> Self {
        Self { rate: NOMINAL, owed: 0 }
    }

    /// A packet from the feedback endpoint. False if it isn't a plausible rate (empty, or a DAC still starting): the
    /// last good one stays.
    pub fn feedback(&mut self, packet: &[u8]) -> bool {
        let &[a, b, c, ..] = packet else { return false };
        let rate = u32::from_le_bytes([a, b, c, 0]);
        if rate.abs_diff(NOMINAL) > TOLERANCE {
            return false;
        }
        self.rate = rate;
        true
    }

    /// Samples for the next frame, at most [`MAX_FRAMES`].
    pub fn next_frame(&mut self) -> usize {
        self.owed += self.rate;
        let n = ((self.owed >> 14) as usize).min(MAX_FRAMES);
        self.owed = (self.owed - ((n as u32) << 14)).min(1 << 14);
        n
    }

    /// The DAC's clock against the KVM's, in parts per million.
    pub fn ppm(&self) -> i32 {
        ((self.rate as i64 - NOMINAL as i64) * 1_000_000 / NOMINAL as i64) as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(samples: f64) -> [u8; 3] {
        let [a, b, c, _] = ((samples * 16384.0).round() as u32).to_le_bytes();
        [a, b, c]
    }

    #[test]
    fn nominal_is_48() {
        let mut p = Pacer::new();
        assert!((0..1000).all(|_| p.next_frame() == 48));
    }

    #[test]
    fn follows_the_feedback() {
        for samples in [48.024, 47.976, 48.4] {
            let mut p = Pacer::new();
            assert!(p.feedback(&packet(samples)));
            let n: usize = (0..10_000).map(|_| p.next_frame()).sum();
            assert!((n as f64 - samples * 10_000.0).abs() < 2.0, "{samples}: {n}");
        }
        let mut p = Pacer::new();
        p.feedback(&packet(48.048));
        assert!((p.ppm() - 1000).abs() < 5, "{}", p.ppm());
    }

    #[test]
    fn ignores_nonsense() {
        let mut p = Pacer::new();
        for bad in [&[][..], &[0, 0, 0], &[0xFF; 3], &packet(44.1), &packet(96.0), &[1, 2]] {
            assert!(!p.feedback(bad), "{bad:?}");
        }
        assert_eq!(p, Pacer::new());
    }
}
