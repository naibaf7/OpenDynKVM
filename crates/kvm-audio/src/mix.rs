//! Volumes, and the sum of the PCs' streams.

use crate::{MAX_FRAMES, WIDE_MAX, Wide};

/// A volume in percent, 0 to 100, as the host software shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Volume {
    pub percent: u8,
    pub muted: bool,
}

impl Default for Volume {
    fn default() -> Self {
        Self::FULL
    }
}

impl Volume {
    pub const FULL: Volume = Volume { percent: 100, muted: false };

    /// The factor in 1.15 fixed point. The square of the percentage: 50 % is -12 dB, which sounds about half as loud.
    pub fn gain(self) -> i32 {
        let p = self.percent.min(100) as i32;
        if self.muted { 0 } else { p * p * 32768 / 10_000 }
    }
}

/// One output packet being summed.
pub struct Mix {
    sum: [[i32; 2]; MAX_FRAMES],
}

impl Default for Mix {
    fn default() -> Self {
        Self::new()
    }
}

/// Above this the sum is bent rather than cut off: one stream alone never gets there at full volume but in its peaks.
const KNEE: i32 = 28_000 << 8;

/// Rounds the peaks of several loud streams off instead of clipping them; what stays below [`KNEE`] is unchanged.
#[inline(always)]
fn limit(v: i32) -> i32 {
    let a = v.abs();
    if a <= KNEE {
        return v;
    }
    let room = WIDE_MAX - KNEE;
    let over = a - KNEE;
    let y = KNEE + (room as i64 * over as i64 / (room as i64 + over as i64)) as i32;
    if v < 0 { -y } else { y }
}

impl Mix {
    pub const fn new() -> Self {
        Self { sum: [[0; 2]; MAX_FRAMES] }
    }

    pub fn clear(&mut self) {
        self.sum = [[0; 2]; MAX_FRAMES];
    }

    /// Adds a stream at `gain` ([`Volume::gain`]).
    #[cfg_attr(
        all(target_arch = "arm", target_os = "none"),
        allow(unsafe_code),
        unsafe(link_section = ".data.ram_func")
    )]
    #[inline(never)]
    pub fn add(&mut self, frames: &[Wide], gain: i32) {
        for (s, f) in self.sum.iter_mut().zip(frames) {
            s[0] += both(f[0], gain);
            s[1] += both(f[1], gain);
        }
    }

    /// The sum at the master `gain`.
    #[cfg_attr(
        all(target_arch = "arm", target_os = "none"),
        allow(unsafe_code),
        unsafe(link_section = ".data.ram_func")
    )]
    #[inline(never)]
    pub fn finish(&self, gain: i32, out: &mut [Wide]) {
        for (o, s) in out.iter_mut().zip(&self.sum) {
            *o = s.map(|v| limit(both(v, gain)));
        }
    }
}

/// The factor (as [`Volume::gain`]'s) of a PC's own volume control: `volume` in 1/256 dB, at most 0; −60 dB and less are
/// silence, as the slider's lowest position should be.
pub fn gain_db(volume: i16) -> i32 {
    /// −1 dB.
    const STEP: i64 = 29_205;
    let down = -(volume.min(0) as i64);
    if down >= 60 * 256 {
        return 0;
    }
    let (whole, part) = (down / 256, down % 256);
    let g = (0..whole).fold(32768i64 << 8, |g, _| (g * STEP) >> 15);
    let next = (g * STEP) >> 15;
    ((g + (next - g) * part / 256) >> 8) as i32
}

/// One factor after another; or a sample with its factor.
#[inline(always)]
pub fn both(a: i32, b: i32) -> i32 {
    ((a as i64 * b as i64) >> 15) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volumes() {
        assert_eq!(Volume::FULL.gain(), 32768);
        assert_eq!(Volume { percent: 50, muted: false }.gain(), 8192);
        assert_eq!(Volume { percent: 0, muted: false }.gain(), 0);
        assert_eq!(Volume { percent: 200, muted: false }.gain(), 32768);
        assert_eq!(Volume { percent: 80, muted: true }.gain(), 0);
    }

    #[test]
    fn one_quiet_stream_is_unchanged_and_loud_ones_never_wrap() {
        let mut m = Mix::new();
        m.add(&[[KNEE, -1_234_567]], Volume::FULL.gain());
        let mut out = [[0; 2]];
        m.finish(Volume::FULL.gain(), &mut out);
        assert_eq!(out, [[KNEE, -1_234_567]]);
        for _ in 0..3 {
            m.add(&[[WIDE_MAX, -WIDE_MAX - 1]], Volume::FULL.gain());
        }
        m.finish(Volume::FULL.gain(), &mut out);
        assert!(out[0][0] > 30_000 << 8 && out[0][1] < -30_000 << 8, "{out:?}");
        // Five sources at their loudest.
        let ramp: std::vec::Vec<i32> = (0..5 * WIDE_MAX).step_by(101).map(limit).collect();
        assert!(ramp.is_sorted() && ramp.iter().all(|v| *v <= WIDE_MAX));
        assert_eq!(limit(-50_000 << 8), -limit(50_000 << 8));
        m.clear();
        m.finish(Volume::FULL.gain(), &mut out);
        assert_eq!(out, [[0; 2]]);
    }

    #[test]
    fn decibels() {
        assert_eq!((gain_db(0), gain_db(100)), (32768, 32768));
        assert_eq!((gain_db(-60 * 256), gain_db(i16::MIN)), (0, 0));
        for v in (-59 * 256..0).step_by(100) {
            let want = 32768.0 * 10f64.powf(v as f64 / 256.0 / 20.0);
            assert!((gain_db(v as i16) as f64 - want).abs() < want * 0.005 + 1.5, "{v}");
        }
        assert_eq!(both(32768, 8192), 8192);
    }
}
