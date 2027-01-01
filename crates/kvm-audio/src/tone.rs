//! A 1 kHz test tone at -20 dB, for a DAC without a PC playing.

use crate::Wide;

/// A quarter of the sine: at 48 kHz, 1 kHz is 48 samples.
const QUARTER: [i16; 13] = [0, 428, 848, 1254, 1638, 1995, 2317, 2600, 2838, 3028, 3165, 3249, 3277];

#[derive(Debug, Default, Clone, Copy)]
pub struct Tone {
    at: usize,
}

impl Tone {
    pub const fn new() -> Self {
        Self { at: 0 }
    }

    pub fn read(&mut self, out: &mut [Wide]) {
        for o in out {
            let half = self.at % 24;
            let v = (QUARTER[if half <= 12 { half } else { 24 - half }] as i32) << 8;
            let v = if self.at < 24 { v } else { -v };
            *o = [v, v];
            self.at = (self.at + 1) % 48;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_a_sine() {
        let mut t = Tone::new();
        let mut b = [[0; 2]; 31];
        let mut i = 0;
        for _ in 0..10 {
            t.read(&mut b);
            for f in b {
                let want = (i as f64 * std::f64::consts::TAU / 48.0).sin() * 3276.7;
                assert!((f[0] as f64 / 256.0 - want).abs() <= 1.0 && f[0] == f[1], "{i}: {} {want}", f[0]);
                i += 1;
            }
        }
    }
}
