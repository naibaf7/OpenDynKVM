//! The microphone on its way to one PC: samples come in a KVM's milliseconds and leave in the PC's.
//!
//! The PC takes a packet per USB frame of its own, whose size is up to us. So the clocks are matched by a sample more or
//! less in a packet now and then, and no sample is ever changed.

use crate::mix::both;
use crate::ring::Ring;
use crate::{FRAMES_PER_MS, Frame, MAX_FRAMES, narrow};

/// Samples kept waiting: 5 ms, enough for the link to be stuck for 2.
const TARGET: usize = 5 * FRAMES_PER_MS;
/// How far the level may stray before a packet makes up for it. (It jumps by the 32 samples of a link message; making up
/// for that too costs nothing.)
const BAND: usize = 32;
/// Beyond this it has piled up (the PC paused): the oldest is dropped.
const MOST: usize = 3 * TARGET;

/// The largest packet to a PC: [`MAX_FRAMES`] samples, mono, 16 bit.
pub const MAX_BYTES: usize = MAX_FRAMES * 2;

/// A USB packet of `channels` channels, `bytes` (2 to 4) per sample, as mono frames at `gain`
/// ([`crate::mix::Volume::gain`]).
pub fn mono(packet: &[u8], channels: u8, bytes: u8, gain: i32) -> impl Iterator<Item = Frame> + Clone + '_ {
    let (n, size) = (channels.max(1) as usize, bytes.clamp(2, 4) as usize);
    packet.chunks_exact(size * n).map(move |c| {
        // The bits are at the top: 24 of them are all we need.
        let sample = |b: &[u8]| b.iter().fold(0u32, |v, b| v >> 8 | (*b as u32) << 24) as i32 >> 8;
        let sum: i32 = c.chunks_exact(size).map(sample).sum();
        let v = narrow(both(sum / n as i32, gain));
        [v, v]
    })
}

/// The next packet's worth out of a ring.
#[derive(Debug, Default)]
pub struct Feed {
    running: bool,
}

impl Feed {
    pub const fn new() -> Self {
        Self { running: false }
    }

    /// Fills `out` and returns the packet's length. Silence until enough has come, and again once it runs dry (nobody
    /// speaks into this PC, or the link is down).
    pub fn packet<const N: usize>(&mut self, ring: &Ring<N>, out: &mut [u8; MAX_BYTES]) -> usize {
        let level = ring.len();
        if level < if self.running { MAX_FRAMES } else { TARGET } {
            if self.running {
                // What is left is old by the time more comes.
                ring.skip_to(0);
            }
            self.running = false;
            out.fill(0);
            return FRAMES_PER_MS * 2;
        }
        if !self.running || level > MOST {
            ring.skip_to(TARGET);
        }
        self.running = true;
        let n = match ring.len() {
            l if l > TARGET + BAND => FRAMES_PER_MS + 1,
            l if l < TARGET - BAND => FRAMES_PER_MS - 1,
            _ => FRAMES_PER_MS,
        };
        for o in out[..2 * n].as_chunks_mut::<2>().0 {
            o.copy_from_slice(&ring.pop().map_or(0, |f| f[0]).to_le_bytes());
        }
        2 * n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mix::Volume;
    use std::vec::Vec;

    fn samples(p: &[u8]) -> Vec<i16> {
        p.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])).collect()
    }

    #[test]
    fn mono_from_either() {
        let full = Volume::FULL.gain();
        let p: Vec<u8> = [100i16, 300, -32768, -32768].iter().flat_map(|v| v.to_le_bytes()).collect();
        assert_eq!(mono(&p, 2, 2, full).collect::<Vec<_>>(), [[200, 200], [-32768, -32768]]);
        assert_eq!(mono(&p, 1, 2, full).count(), 4);
        assert!(mono(&p, 1, 2, 0).all(|f| f == [0, 0]));
        // An odd rest is no sample.
        assert_eq!(mono(&p[..7], 2, 2, full).count(), 1);
        // The same with 24 bits, in three bytes and in four.
        for bytes in [3u8, 4] {
            let p: Vec<u8> = [100i32, 300, -32768, -32768]
                .iter()
                .flat_map(|v| (v << 16).to_le_bytes()[4 - bytes as usize..].to_vec())
                .collect();
            assert_eq!(mono(&p, 2, bytes, full).collect::<Vec<_>>(), [[200, 200], [-32768, -32768]]);
            assert_eq!(mono(&p, 1, bytes, full).count(), 4);
        }
    }

    /// A minute with the PC's clock off by `ppm`, samples arriving in lots of 32 and with the link stuck now and then:
    /// every sample gets there, in order.
    fn run(ppm: i64) {
        let ring = Ring::<1024>::new();
        let mut feed = Feed::new();
        let mut out = [0; MAX_BYTES];
        let (mut sent, mut want, mut due) = (0u16, None::<u16>, 0i64);
        for ms in 0..60_000i64 {
            due += 48_000 + 48 * ppm / 1000;
            // The link stuck for 2 ms each second.
            while due >= 32_000 && ms % 1000 > 1 {
                due -= 32_000;
                let lot: Vec<Frame> = (0..32).map(|i| [sent.wrapping_add(i) as i16; 2]).collect();
                assert_eq!(ring.push(lot), 32);
                sent = sent.wrapping_add(32);
            }
            let n = feed.packet(&ring, &mut out);
            assert!([94, 96, 98].contains(&n));
            if !feed.running {
                assert!(want.is_none(), "ran dry at {ms} ms");
                continue;
            }
            for s in samples(&out[..n]) {
                assert_eq!(s as u16, *want.get_or_insert(s as u16), "at {ms} ms");
                want = want.map(|w| w.wrapping_add(1));
            }
        }
        assert!(want.is_some());
    }

    #[test]
    fn nothing_is_lost_on_either_side_of_the_clock() {
        [0, 200, -200, 1000, -1000].into_iter().for_each(run);
    }

    #[test]
    fn silence_when_it_runs_dry_and_a_fresh_start() {
        let ring = Ring::<1024>::new();
        let mut feed = Feed::new();
        let mut out = [1; MAX_BYTES];
        assert_eq!((feed.packet(&ring, &mut out), out[0]), (96, 0));
        ring.push([[7, 7]; 900]);
        assert_eq!((feed.packet(&ring, &mut out), out[0]), (96, 7));
        assert_eq!(ring.len(), TARGET - 48, "what had piled up is gone");
        while feed.running {
            feed.packet(&ring, &mut out);
        }
        assert_eq!((ring.len(), out[0]), (0, 0));
    }
}
