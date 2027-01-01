//! One stream into the mix (a PC's sound, a phone's), matched to the DAC's clock.
//!
//! Every PC runs on its own clock, and so may the DAC: over time one side makes more samples than the other takes. The
//! PCs' sound card is a synchronous one, which needs no feedback endpoint (they are scarce), so the KVM evens it out: it
//! reads each stream a tiny bit faster or slower, up to [`MAX_PPM`], so that its buffer stays at its target. A phone's
//! stream comes at a rate of its own as well ([`Source::set_rate`]).

use crate::ring::Ring;
use crate::{Frame, RATE, WIDE_MAX};

/// Frames of a PC kept waiting: 8 ms, for packets that arrive late over the SPI link.
pub const TARGET: usize = 384;
/// Of a phone: some 65 ms, as its packets are 10 to 20 ms each and come late when the radio has to repeat them.
pub const WIRELESS_TARGET: usize = 3072;
/// The furthest the speed is bent. Two crystals are apart by 200 ppm at most; 0.1 % is not heard as pitch.
pub const MAX_PPM: f32 = 1000.0;
/// The buffer level is averaged over about a second (a call is 1 ms): packets come in lumps, which must not be heard as
/// flutter.
const SMOOTH: f32 = 1.0 / 1024.0;

/// The interpolation filter: a windowed sinc over [`TAPS`] frames, tabulated at [`PHASES`] places between two frames.
/// Flat to 15 kHz, with what it adds below -80 dB; simpler (cubic) interpolation is audibly worse in the treble.
const TAPS: usize = 16;
const PHASES: usize = 128;
/// Kaiser window: about 80 dB.
const BETA: f64 = 8.0;

/// sin(pi x) by its series, exact enough for |x| <= 0.5.
pub(crate) const fn sin_pi(x: f64) -> f64 {
    let y = x * core::f64::consts::PI;
    let (mut term, mut sum, mut k) = (y, y, 1);
    while k < 12 {
        term = -term * y * y / ((2 * k) * (2 * k + 1)) as f64;
        sum += term;
        k += 1;
    }
    sum
}

/// The window at `u` (its square; 0 the middle, 1 the ends): I0(beta sqrt(1 - u)), not normalized.
pub(crate) const fn window(u: f64) -> f64 {
    let q = BETA * BETA * (1.0 - u) / 4.0;
    let (mut term, mut sum, mut k) = (1.0, 1.0, 1);
    while k < 40 {
        term *= q / (k * k) as f64;
        sum += term;
        k += 1;
    }
    sum
}

const fn filter() -> [[f32; TAPS]; PHASES + 1] {
    let mut t = [[0.0; TAPS]; PHASES + 1];
    let mut p = 0;
    while p <= PHASES {
        let frac = p as f64 / PHASES as f64;
        // sin(pi (k - frac)) is +-sin(pi frac), whose argument is folded into the series' range
        let s = sin_pi(if frac > 0.5 { 1.0 - frac } else { frac });
        let mut row = [0.0f64; TAPS];
        let (mut i, mut sum) = (0, 0.0);
        while i < TAPS {
            let k = i as i32 - (TAPS as i32 / 2 - 1);
            let x = k as f64 - frac;
            let sinc = if x == 0.0 { 1.0 } else { (if k % 2 == 0 { -s } else { s }) / (core::f64::consts::PI * x) };
            let half = TAPS as f64 / 2.0;
            row[i] = sinc * window(x * x / (half * half));
            sum += row[i];
            i += 1;
        }
        i = 0;
        while i < TAPS {
            t[p][i] = (row[i] / sum) as f32;
            i += 1;
        }
        p += 1;
    }
    t
}

#[cfg_attr(all(target_arch = "arm", target_os = "none"), allow(unsafe_code), unsafe(link_section = ".data.filter"))]
static FILTER: [[f32; TAPS]; PHASES + 1] = filter();

/// The frame at `pos` (0..1) between the two middle ones of `hist`. Not generic, so that this crate's own optimization
/// level counts.
#[cfg_attr(all(target_arch = "arm", target_os = "none"), allow(unsafe_code), unsafe(link_section = ".data.ram_func"))]
#[inline(never)]
fn between(hist: &[[f32; 2]; TAPS], pos: f32) -> [f32; 2] {
    let p = pos * PHASES as f32;
    let i = (p as usize).min(PHASES - 1);
    let t = p - i as f32;
    let mut sum = [0.0f32; 2];
    for ((h, a), b) in hist.iter().zip(&FILTER[i]).zip(&FILTER[i + 1]) {
        let c = a + (b - a) * t;
        sum[0] += h[0] * c;
        sum[1] += h[1] * c;
    }
    sum
}

/// Keeps `T` frames waiting; more than twice as many are too many: the reader has fallen behind (it paused), and the
/// excess is dropped at once.
pub struct Source<const T: usize = TARGET> {
    /// The last frames read, twice over, so that [`TAPS`] in a row are always in one piece from `at`.
    hist: [[f32; 2]; 2 * TAPS],
    at: usize,
    /// Where between them, 0..1.
    pos: f32,
    /// Frames of the stream per frame read, before the clocks are matched.
    speed: f32,
    level: f32,
    playing: bool,
    /// Times the stream ran dry while playing.
    pub underruns: u32,
}

impl<const T: usize> Default for Source<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// What a [`Source`] gives: 16 bits (for Bluetooth's codecs), or 24 (for the mix).
pub trait Sample: Copy {
    const ZERO: Self;
    /// From the scale of 16 bits.
    fn of(v: f32) -> Self;
}

#[inline(always)]
fn round(v: f32) -> f32 {
    if v < 0.0 { v - 0.5 } else { v + 0.5 }
}

impl Sample for i16 {
    const ZERO: i16 = 0;
    #[inline(always)]
    fn of(v: f32) -> i16 {
        // `as` saturates.
        round(v) as i16
    }
}

/// A sample of a [`Wide`](crate::Wide).
impl Sample for i32 {
    const ZERO: i32 = 0;
    #[inline(always)]
    fn of(v: f32) -> i32 {
        (round(v * 256.0) as i32).clamp(-WIDE_MAX - 1, WIDE_MAX)
    }
}

impl<const T: usize> Source<T> {
    /// Full correction at half a buffer off.
    const PPM_PER_FRAME: f32 = MAX_PPM / (T as f32 / 2.0);

    pub const fn new() -> Self {
        Self { hist: [[0.0; 2]; 2 * TAPS], at: 0, pos: 0.0, speed: 1.0, level: 0.0, playing: false, underruns: 0 }
    }

    #[inline(always)]
    fn put(&mut self, f: Frame) {
        let f = [f[0] as f32, f[1] as f32];
        self.hist[self.at] = f;
        self.hist[self.at + TAPS] = f;
        self.at = (self.at + 1) % TAPS;
    }

    /// The stream's sample rate, at most [`RATE`]: above it there would be aliasing.
    pub fn set_rate(&mut self, hz: u32) {
        self.speed = hz.min(RATE) as f32 / RATE as f32;
    }

    pub fn playing(&self) -> bool {
        self.playing
    }

    /// Fills `out` from `ring`; false (and silence) while the stream is stopped or filling its buffer.
    #[cfg_attr(
        all(target_arch = "arm", target_os = "none"),
        allow(unsafe_code),
        unsafe(link_section = ".data.ram_func")
    )]
    #[inline(never)]
    pub fn read<S: Sample, const N: usize>(&mut self, ring: &Ring<N>, out: &mut [[S; 2]]) -> bool {
        const { assert!(N > 2 * T) };
        out.fill([S::ZERO; 2]);
        let waiting = ring.len();
        if !self.playing {
            if waiting < T {
                return false;
            }
            ring.skip_to(T);
            *self =
                Self { playing: true, level: T as f32, speed: self.speed, underruns: self.underruns, ..Self::new() };
        } else if waiting > 2 * T {
            ring.skip_to(T);
            self.level = T as f32;
        }
        self.level += (waiting.min(2 * T) as f32 - self.level) * SMOOTH;
        let ppm = ((self.level - T as f32) * Self::PPM_PER_FRAME).clamp(-MAX_PPM, MAX_PPM);
        let step = self.speed * (1.0 + ppm * 1e-6);
        for o in out.iter_mut() {
            if let Some(h) = self.hist[self.at..].first_chunk() {
                *o = between(h, self.pos).map(S::of);
            }
            self.pos += step;
            while self.pos >= 1.0 {
                self.pos -= 1.0;
                let Some(f) = ring.pop() else {
                    // Ran dry: the PC stopped, or its packets did. Fill up before going on.
                    self.playing = false;
                    self.underruns += 1;
                    return true;
                };
                self.put(f);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `seconds` of a sine from a PC whose clock is `ppm` off, in 1 ms packets; returns the output.
    fn run(ppm: f64, hz: f64, seconds: usize) -> (Source, std::vec::Vec<Frame>) {
        let ring = Ring::<1024>::new();
        let mut s = Source::<TARGET>::new();
        let mut out = std::vec::Vec::new();
        let (mut made, mut due) = (0u64, 0.0);
        for _ in 0..seconds * 1000 {
            due += 48.0 * (1.0 + ppm * 1e-6);
            while made < due as u64 {
                let v = (made as f64 * std::f64::consts::TAU * hz / 48_000.0).sin() * 16_000.0;
                assert_eq!(ring.push([[v as i16, -v as i16]]), 1, "overflow at {ppm} ppm");
                made += 1;
            }
            let mut b = [[0; 2]; 48];
            s.read(&ring, &mut b);
            out.extend_from_slice(&b);
        }
        (s, out)
    }

    #[test]
    fn matches_clocks_without_gaps() {
        for ppm in [0.0, 200.0, -200.0, 500.0, -500.0] {
            let (s, out) = run(ppm, 1000.0, 30);
            assert_eq!(s.underruns, 0, "{ppm}");
            assert!(s.playing());
            // A gap or a repeated packet would be a step larger than the sine's steepest one (2094).
            for w in out[48 * 20..].windows(2) {
                assert!((w[1][0] as i32 - w[0][0] as i32).abs() < 2200, "{ppm}: {w:?}");
            }
        }
    }

    #[test]
    fn is_clean() {
        // The last 50 ms (while the speed hardly changes) against the best-fitting sine: what is left is noise and
        // distortion, and the sine's own size is the filter's gain there.
        for (hz, noise, loss) in [(1000.0, -80.0, 0.01), (10_000.0, -75.0, 0.05), (15_000.0, -70.0, 0.5)] {
            let (_, out) = run(100.0, hz, 40);
            let tail = &out[out.len() - 2400..];
            let n = tail.len() as f64;
            let (mut best, mut gain) = (f64::MAX, 0.0);
            for k in -300..=300 {
                let w = std::f64::consts::TAU * hz / 48_000.0 * (1.0 + (100.0 + k as f64) * 1e-6);
                // least squares for a sin + b cos
                let (mut ss, mut cc, mut sc, mut ys, mut yc) = (0.0, 0.0, 0.0, 0.0, 0.0);
                for (i, f) in tail.iter().enumerate() {
                    let ((s, c), y) = ((w * i as f64).sin_cos(), f[0] as f64);
                    (ss, cc, sc, ys, yc) = (ss + s * s, cc + c * c, sc + s * c, ys + y * s, yc + y * c);
                }
                let det = ss * cc - sc * sc;
                let (a, b) = ((ys * cc - yc * sc) / det, (yc * ss - ys * sc) / det);
                let err: f64 = tail
                    .iter()
                    .enumerate()
                    .map(|(i, f)| (f[0] as f64 - a * (w * i as f64).sin() - b * (w * i as f64).cos()).powi(2))
                    .sum::<f64>()
                    / n;
                let db = 10.0 * (err / ((a * a + b * b) / 2.0)).log10();
                if db < best {
                    (best, gain) = (db, 20.0 * ((a * a + b * b).sqrt() / 16_000.0).log10());
                }
            }
            println!("{hz} Hz: noise and distortion {best:.1} dB, gain {gain:.3} dB");
            assert!(best < noise && gain.abs() < loss, "{hz}: {best} {gain}");
        }
    }

    #[test]
    fn a_phones_44100_hz_come_out_at_48000() {
        let ring = Ring::<8192>::new();
        let mut s = Source::<WIRELESS_TARGET>::new();
        s.set_rate(44_100);
        let mut out = std::vec::Vec::new();
        let (mut made, mut due, mut late) = (0u64, 0.0, 0.0);
        // Packets of 5 SBC frames, its clock 100 ppm fast; now and then the radio holds them up for 40 ms.
        for ms in 0..60_000 {
            due += 44.1 * 1.0001;
            late = if ms % 3000 == 0 { 40.0 } else { f64::max(late - 1.0, 0.0) };
            while late == 0.0 && made + 640 <= due as u64 {
                let sine = (made..made + 640).map(|i| {
                    let v = (i as f64 * std::f64::consts::TAU * 1000.0 / 44_100.0).sin() * 16_000.0;
                    [v as i16; 2]
                });
                assert_eq!(ring.push(sine), 640);
                made += 640;
            }
            let mut b = [[0i16; 2]; 48];
            s.read(&ring, &mut b);
            out.extend_from_slice(&b);
        }
        assert_eq!(s.underruns, 0);
        let tail = &out[48 * 1000..];
        for w in tail.windows(2) {
            assert!((w[1][0] as i32 - w[0][0] as i32).abs() < 2200, "a gap: {w:?}");
        }
        let rising = tail.windows(2).filter(|w| w[0][0] < 0 && w[1][0] >= 0).count() as f64;
        let hz = rising / (tail.len() as f64 / 48_000.0);
        assert!((hz - 1000.1).abs() < 1.0, "{hz} Hz");
    }

    #[test]
    fn both_widths_say_the_same() {
        let ring = || {
            let r = Ring::<1024>::new();
            r.push(
                (0..900).map(|i| [(i * 397 % 65_536 - 32_768) as i16, if i % 48 < 24 { i16::MAX } else { i16::MIN }]),
            );
            r
        };
        let (a, b) = (ring(), ring());
        let (mut s, mut t) = (Source::<TARGET>::new(), Source::<TARGET>::new());
        for _ in 0..7 {
            let (mut narrow, mut wide) = ([[0i16; 2]; 48], [[0i32; 2]; 48]);
            assert!(s.read(&a, &mut narrow) && t.read(&b, &mut wide));
            for (n, w) in narrow.as_flattened().iter().zip(wide.as_flattened()) {
                assert!((crate::narrow(*w) as i32 - *n as i32).abs() <= 1, "{n} {w}");
                assert!((-WIDE_MAX - 1..=WIDE_MAX).contains(w));
            }
        }
    }

    #[test]
    fn stops_and_starts() {
        let ring = Ring::<1024>::new();
        let mut s = Source::<TARGET>::new();
        let mut b = [[0; 2]; 48];
        assert!(!s.read(&ring, &mut b));
        ring.push((0..TARGET).map(|_| [1000, 1000]));
        for _ in 0..20 {
            s.read(&ring, &mut b);
        }
        assert!(!s.playing());
        assert_eq!(s.underruns, 1);
        assert_eq!(b, [[0; 2]; 48], "silence once dry");
        ring.push((0..TARGET).map(|_| [1000, 1000]));
        assert!(s.read(&ring, &mut b) && s.playing());
    }
}
