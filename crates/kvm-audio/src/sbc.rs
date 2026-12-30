//! Bluetooth's SBC between the rings and the radio's packets (feature `bluetooth`): the codec is `bt-classic-sbc`'s.
//! `kvm_classic::avdtp` sets the streams up and has the packets' headers.

use bt_classic_sbc::{
    AllocationMethod, Blocks, ChannelMode, Config, Decoder, Encoder, MAX_FRAME_LEN, MAX_PCM_SAMPLES, SamplingFrequency,
    Subbands,
};

use crate::Frame;
use crate::ring::Ring;

/// The stream in SBC's codec element of A2DP: exactly one bit of each kind set, its bitpool the most allowed.
fn config(c: [u8; 4]) -> Option<Config> {
    // The element's bits run the other way than the frame header's values.
    let one = |bits: u8, top: u32| bits.is_power_of_two().then(|| (top - bits.trailing_zeros()) as u8);
    let config = Config {
        frequency: SamplingFrequency::from_raw(one(c[0] >> 4, 3)?)?,
        channel_mode: ChannelMode::from_raw(one(c[0] & 0x0F, 3)?)?,
        blocks: Blocks::from_raw(one(c[1] >> 4, 3)?)?,
        subbands: Subbands::from_raw(one(c[1] >> 2 & 3, 1)?),
        // Loudness is the lower bit, and 0 in the header.
        allocation: AllocationMethod::from_raw(1 - one(c[1] & 3, 1)?),
        bitpool: c[3],
    };
    config.validate().ok()?;
    Some(config)
}

/// The mix, on its way to a headset.
pub struct Out {
    encoder: Encoder,
    /// SBC frames in a packet.
    per_packet: usize,
    sequence: u16,
    time: u32,
}

/// A packet's place in the stream: what its header says.
pub struct Packed {
    pub sequence: u16,
    pub time: u32,
    pub frames: u8,
    pub len: usize,
}

impl Out {
    /// For packets with room for `room` bytes of SBC.
    pub fn new(codec: [u8; 4], room: usize) -> Option<Out> {
        let config = config(codec)?;
        // Stereo only: every headset takes it.
        if config.channels() != 2 {
            return None;
        }
        // The header counts them in four bits; more than five only add delay.
        let per_packet = (room / config.frame_len()).min(5);
        (per_packet > 0).then_some(Out { encoder: Encoder::new(config).ok()?, per_packet, sequence: 0, time: 0 })
    }

    /// Frames of sound in a packet.
    pub fn frames(&self) -> usize {
        self.per_packet * self.encoder.pcm_samples() / 2
    }

    /// The next packet's SBC into `out`, once `ring` has enough sound for it.
    pub fn packet<const N: usize>(&mut self, ring: &Ring<N>, out: &mut [u8]) -> Option<Packed> {
        if ring.len() < self.frames() {
            return None;
        }
        let samples = self.encoder.pcm_samples();
        let mut len = 0;
        for _ in 0..self.per_packet {
            let mut pcm = [0i16; MAX_PCM_SAMPLES];
            for f in pcm[..samples].as_chunks_mut::<2>().0 {
                *f = ring.pop()?;
            }
            len += self.encoder.encode(&pcm[..samples], out.get_mut(len..)?).ok()?;
        }
        let p = Packed { sequence: self.sequence, time: self.time, frames: self.per_packet as u8, len };
        self.sequence = self.sequence.wrapping_add(1);
        self.time = self.time.wrapping_add(self.frames() as u32);
        Some(p)
    }
}

/// A phone's sound.
#[derive(Default)]
pub struct In {
    decoder: Decoder,
}

impl In {
    pub fn new() -> In {
        In::default()
    }

    /// Decodes a packet's SBC frames into `ring`; false if one was damaged (the rest of the packet is dropped).
    pub fn packet<const N: usize>(&mut self, mut sbc: &[u8], ring: &Ring<N>) -> bool {
        while !sbc.is_empty() {
            let mut pcm = [0i16; MAX_PCM_SAMPLES];
            let Ok(d) = self.decoder.decode(sbc, &mut pcm) else { return false };
            let (samples, len) = (d.config.pcm_samples(), d.config.frame_len());
            if d.config.channels() == 2 {
                ring.push(pcm[..samples].as_chunks::<2>().0.iter().copied());
            } else {
                ring.push(pcm[..samples].iter().map(|&s| -> Frame { [s, s] }));
            }
            sbc = &sbc[len.min(sbc.len())..];
        }
        true
    }
}

/// The most SBC in a packet: five frames.
pub const MAX_PACKET: usize = 5 * MAX_FRAME_LEN;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RATE;

    fn sine(i: usize, hz: f64, rate: f64) -> i16 {
        ((i as f64 * std::f64::consts::TAU * hz / rate).sin() * 12_000.0) as i16
    }

    /// How far `got` is from the sine at its best delay, in dB below it.
    fn quality(got: &[i16], hz: f64) -> f64 {
        // Least squares against sine and cosine, so that no delay has to be known.
        let (mut s, mut c) = (0.0, 0.0);
        let w = std::f64::consts::TAU * hz / RATE as f64;
        for (i, &v) in got.iter().enumerate() {
            s += v as f64 * (i as f64 * w).sin();
            c += v as f64 * (i as f64 * w).cos();
        }
        let n = got.len() as f64 / 2.0;
        let (s, c) = (s / n, c / n);
        let (mut signal, mut noise) = (0.0, 0.0);
        for (i, &v) in got.iter().enumerate() {
            let want = s * (i as f64 * w).sin() + c * (i as f64 * w).cos();
            signal += want * want;
            noise += (v as f64 - want).powi(2);
        }
        assert!((s.hypot(c) - 12_000.0).abs() < 300.0, "level {}", s.hypot(c));
        10.0 * (signal / noise).log10()
    }

    #[test]
    fn the_codec_element() {
        // 48 kHz joint stereo, 16 blocks, 8 subbands, loudness: what most headsets choose.
        let c = config([0x11, 0x15, 2, 51]).unwrap();
        assert_eq!((c.frequency.hertz(), c.channels(), c.blocks.count()), (48_000, 2, 16));
        assert_eq!((c.subbands.count(), c.is_joint_stereo()), (8, true));
        assert_eq!(c.allocation, AllocationMethod::Loudness);
        assert_eq!(c.frame_len(), 115);
        let c = config([0x28, 0x8A, 2, 20]).unwrap();
        assert_eq!((c.frequency.hertz(), c.channels(), c.blocks.count()), (44_100, 1, 4));
        assert_eq!((c.subbands.count(), c.allocation), (4, AllocationMethod::Snr));
        // Nothing chosen, or two of a kind.
        for bad in [[0x01, 0x15, 2, 51], [0x10, 0x15, 2, 51], [0x31, 0x15, 2, 51], [0x11, 0x05, 2, 51]] {
            assert!(config(bad).is_none(), "{bad:x?}");
        }
        for bad in [[0x11, 0x11, 2, 51], [0x11, 0x14, 2, 51], [0x11, 0x15, 2, 0]] {
            assert!(config(bad).is_none(), "{bad:x?}");
        }
    }

    #[test]
    fn there_and_back() {
        for codec in [[0x11, 0x15, 2, 51], [0x12, 0x15, 2, 35]] {
            let (to, from) = (Ring::<4096>::new(), Ring::<8192>::new());
            let mut out = Out::new(codec, 659).unwrap();
            let mut inp = In::new();
            let (mut made, mut got) = (0, std::vec::Vec::new());
            for n in 0..200u16 {
                while to.len() < out.frames() {
                    to.push([[sine(made, 1000.0, 48e3), sine(made, 3000.0, 48e3)]]);
                    made += 1;
                }
                let mut buf = [0; MAX_PACKET];
                let p = out.packet(&to, &mut buf).unwrap();
                assert_eq!((p.sequence, p.time, p.frames), (n, n as u32 * 640, 5));
                assert!(p.len <= 659);
                assert!(inp.packet(&buf[..p.len], &from));
                while let Some(f) = from.pop() {
                    got.push(f);
                }
            }
            assert_eq!(got.len(), 200 * 640);
            let side = |c: usize| got[4800..4800 + 48_000].iter().map(|f| f[c]).collect::<std::vec::Vec<_>>();
            let (l, r) = (quality(&side(0), 1000.0), quality(&side(1), 3000.0));
            std::println!("{codec:x?}: {l:.1} dB, {r:.1} dB");
            assert!(l > 40.0 && r > 40.0, "{l} {r}");
        }
    }

    #[test]
    fn small_packets_and_too_little_sound() {
        let ring = Ring::<4096>::new();
        // A headset with a small MTU gets fewer frames in a packet; one without room for any gets no stream.
        let mut out = Out::new([0x11, 0x15, 2, 51], 240).unwrap();
        assert_eq!(out.frames(), 256);
        assert!(Out::new([0x11, 0x15, 2, 51], 100).is_none());
        let mut buf = [0; MAX_PACKET];
        ring.push([[1, 1]; 255]);
        assert!(out.packet(&ring, &mut buf).is_none());
        assert_eq!(ring.len(), 255);
        ring.push([[1, 1]]);
        assert_eq!(out.packet(&ring, &mut buf).unwrap().len, 230);
        assert!(ring.is_empty());
    }

    #[test]
    fn damage_is_noticed() {
        let ring = Ring::<4096>::new();
        ring.push([[1000, -1000]; 640]);
        let mut buf = [0; MAX_PACKET];
        let n = Out::new([0x11, 0x15, 2, 51], 659).unwrap().packet(&ring, &mut buf).unwrap().len;
        let into = Ring::<4096>::new();
        // The third frame lost its start.
        buf[2 * 115] = 0;
        assert!(!In::new().packet(&buf[..n], &into));
        assert_eq!(into.len(), 256);
        assert!(!In::new().packet(&buf[..100], &into));
        // Whatever comes in, it does not panic.
        let mut x = 1u32;
        for len in 0..600 {
            for b in &mut buf[..len] {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                *b = (x >> 16) as u8;
            }
            buf[0] = 0x9C;
            In::new().packet(&buf[..len], &into);
            into.skip_to(0);
        }
    }
}
