//! Speech to and from a headset (feature `bluetooth`): mSBC, 16 kHz mono, a packet of [`PACKET`] bytes every 7.5 ms
//! each way. `kvm_classic::hfp` arranges it.

use bt_classic_sbc::{MSBC_PACKET_LEN, MSBC_PCM_SAMPLES, MsbcDecoder, MsbcEncoder, h2_sequence};

use crate::ring::Ring;
use crate::source::{Source, sin_pi, window};
use crate::wireless::SPEECH_HZ;
use crate::{Frame, RATE};

pub const PACKET: usize = MSBC_PACKET_LEN;
const SAMPLES: usize = MSBC_PCM_SAMPLES;
/// The mix has this many frames for one of speech.
const DOWN: usize = (RATE / SPEECH_HZ) as usize;
/// mSBC's own sync word, behind the packet's header.
const SYNC: u8 = 0xAD;

/// Frames of the mix kept waiting, 20 ms: a packet takes 360 at once, and the radio repeats some late.
const WAITING: usize = 960;

/// The low-pass before two of three samples go: flat to 6.5 kHz, what would fold back below -60 dB.
const TAPS: usize = 96;
const CUTOFF: f64 = 7_300.0;

/// sin(pi x) for any x.
const fn sin_pi_any(x: f64) -> f64 {
    let whole = (if x < 0.0 { x - 0.5 } else { x + 0.5 }) as i64;
    let s = sin_pi(x - whole as f64);
    if whole % 2 == 0 { s } else { -s }
}

const fn low_pass() -> [f32; TAPS] {
    let mut row = [0.0f64; TAPS];
    let (mut i, mut sum) = (0, 0.0);
    let half = TAPS as f64 / 2.0;
    while i < TAPS {
        // Between two taps, so never 0.
        let x = i as f64 + 0.5 - half;
        let w = 2.0 * CUTOFF / RATE as f64;
        row[i] = sin_pi_any(w * x) / (core::f64::consts::PI * x) * window(x * x / (half * half));
        sum += row[i];
        i += 1;
    }
    let mut t = [0.0f32; TAPS];
    i = 0;
    while i < TAPS {
        t[i] = (row[i] / sum) as f32;
        i += 1;
    }
    t
}

static LOW_PASS: [f32; TAPS] = low_pass();

/// One call: both directions. The packets that come set the pace: one goes out for each.
pub struct Voice {
    encoder: MsbcEncoder,
    mix: Source<WAITING>,
    /// The last of the mix, mono, before the filter.
    last: [f32; TAPS],
    decoder: MsbcDecoder,
    /// What came and isn't a whole packet yet: the controller's pieces needn't start where a packet does.
    part: [u8; 2 * PACKET],
    len: usize,
    /// Bytes passed over since the last packet, in search of the next.
    lost: usize,
}

impl Default for Voice {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether a packet may start with `b`, as far as it goes.
fn starts(b: &[u8]) -> bool {
    b.first().is_none_or(|&x| x == 0x01)
        && b.get(1).is_none_or(|&x| h2_sequence(x).is_some())
        && b.get(2).is_none_or(|&x| x == SYNC)
}

impl Voice {
    pub fn new() -> Voice {
        Voice {
            encoder: MsbcEncoder::new(),
            mix: Source::new(),
            last: [0.0; TAPS],
            decoder: MsbcDecoder::new(),
            part: [0; 2 * PACKET],
            len: 0,
            lost: 0,
        }
    }

    /// The headset's next packet, from the mix (48 kHz) in `ring`: silence while there is too little.
    pub fn packet<const N: usize>(&mut self, ring: &Ring<N>) -> [u8; PACKET] {
        let mut frames = [[0i16; 2]; DOWN * SAMPLES];
        self.mix.read(ring, &mut frames);
        let mut pcm = [0i16; SAMPLES];
        for (s, f) in pcm.iter_mut().zip(frames.as_chunks::<DOWN>().0) {
            self.last.copy_within(DOWN.., 0);
            for (l, f) in self.last[TAPS - DOWN..].iter_mut().zip(f) {
                *l = (f[0] as f32 + f[1] as f32) / 2.0;
            }
            // `as` saturates.
            *s = self.last.iter().zip(&LOW_PASS).map(|(a, b)| a * b).sum::<f32>() as i16;
        }
        let mut out = [0; PACKET];
        // Both lengths are right, so it can't fail.
        let _ = self.encoder.encode_packet(&pcm, &mut out);
        out
    }

    /// The headset's microphone: `data` as it came, into `ring` at [`SPEECH_HZ`].
    pub fn receive<const N: usize>(&mut self, mut data: &[u8], ring: &Ring<N>) {
        while !data.is_empty() {
            let n = data.len().min(self.part.len() - self.len);
            self.part[self.len..self.len + n].copy_from_slice(&data[..n]);
            self.len += n;
            data = &data[n..];
            let mut at = 0;
            while at < self.len {
                let rest = &self.part[at..self.len];
                if !starts(rest) {
                    at += 1;
                    self.lost += 1;
                    if self.lost == PACKET {
                        self.lost = 0;
                        self.conceal(ring);
                    }
                    continue;
                }
                let Some(p) = rest.first_chunk::<PACKET>().copied() else { break };
                at += PACKET;
                self.lost = 0;
                let mut pcm = [0i16; SAMPLES];
                match self.decoder.decode_packet(&p, &mut pcm) {
                    Ok(_) => push(&pcm, ring),
                    Err(_) => self.conceal(ring),
                }
            }
            self.part.copy_within(at..self.len, 0);
            self.len -= at;
        }
    }

    /// For a packet the radio lost: the last one again, quieter.
    fn conceal<const N: usize>(&mut self, ring: &Ring<N>) {
        let mut pcm = [0i16; SAMPLES];
        if self.decoder.conceal(&mut pcm).is_ok() {
            push(&pcm, ring);
        }
    }
}

fn push<const N: usize>(pcm: &[i16; SAMPLES], ring: &Ring<N>) {
    ring.push(pcm.iter().map(|&s| -> Frame { [s, s] }));
}

#[cfg(test)]
mod tests {
    extern crate std;
    use std::vec::Vec;

    use super::*;

    fn sine(hz: f64, rate: f64, i: usize) -> i16 {
        (8000.0 * (core::f64::consts::TAU * hz * i as f64 / rate).sin()) as i16
    }

    /// The share of a tone of `hz` in `s`, as its amplitude.
    fn amplitude(s: &[i16], hz: f64, rate: f64) -> f64 {
        let (mut a, mut b) = (0.0, 0.0);
        for (i, &v) in s.iter().enumerate() {
            let w = core::f64::consts::TAU * hz * i as f64 / rate;
            a += v as f64 * w.cos();
            b += v as f64 * w.sin();
        }
        2.0 * (a * a + b * b).sqrt() / s.len() as f64
    }

    /// The mix goes out as speech: what a headset hears of a tone of `hz`.
    fn heard(hz: f64) -> Vec<i16> {
        let ring = Ring::<4096>::new();
        let (mut v, mut d) = (Voice::new(), MsbcDecoder::new());
        let (mut i, mut out) = (0, Vec::new());
        for _ in 0..200 {
            while ring.len() < WAITING {
                let s = sine(hz, 48_000.0, i);
                ring.push([[s, s]].into_iter());
                i += 1;
            }
            let mut pcm = [0; SAMPLES];
            d.decode_packet(&v.packet(&ring), &mut pcm).unwrap();
            out.extend_from_slice(&pcm);
        }
        out.split_off(8000)
    }

    #[test]
    fn the_mix_becomes_speech() {
        // Its level as a sine's: matching the clocks moves the pitch a little, so not at one frequency.
        let level = |s: &[i16]| (2.0 * s.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt();
        for hz in [300.0, 1000.0, 5000.0] {
            let a = level(&heard(hz));
            assert!((7500.0..8500.0).contains(&a), "{hz}: {a}");
        }
        // 11 kHz would come back as 5.
        let a = level(&heard(11_000.0));
        assert!(a < 20.0, "{a}");
    }

    /// A headset's packets of a 1 kHz tone.
    fn spoken(n: usize) -> Vec<[u8; PACKET]> {
        let mut e = MsbcEncoder::new();
        (0..n)
            .map(|p| {
                let pcm: [i16; SAMPLES] = core::array::from_fn(|i| sine(1000.0, 16_000.0, p * SAMPLES + i));
                let mut out = [0; PACKET];
                e.encode_packet(&pcm, &mut out).unwrap();
                out
            })
            .collect()
    }

    fn drain(ring: &Ring<2048>, out: &mut Vec<i16>) {
        while let Some([s, _]) = ring.pop() {
            out.push(s);
        }
    }

    #[test]
    fn a_microphone_in_pieces_of_any_size() {
        let bytes: Vec<u8> = spoken(40).concat();
        for size in [24, 30, 48, 60, 7, 200] {
            let (mut v, ring, mut out) = (Voice::new(), Ring::<2048>::new(), Vec::new());
            // Starts in the middle of a packet.
            for piece in bytes[17..].chunks(size) {
                v.receive(piece, &ring);
                drain(&ring, &mut out);
            }
            assert_eq!(out.len(), 39 * SAMPLES, "{size}");
            let a = amplitude(&out[1200..1200 + 3200], 1000.0, 16_000.0);
            assert!((7500.0..8500.0).contains(&a), "{size}: {a}");
        }
    }

    #[test]
    fn a_lost_packet_leaves_no_gap() {
        let (mut v, ring, mut out) = (Voice::new(), Ring::<2048>::new(), Vec::new());
        for (i, p) in spoken(20).iter().enumerate() {
            v.receive(if i == 10 { &[0; PACKET] } else { p }, &ring);
            drain(&ring, &mut out);
        }
        assert_eq!(out.len(), 20 * SAMPLES);
    }
}
