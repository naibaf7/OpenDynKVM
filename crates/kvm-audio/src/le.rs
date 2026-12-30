//! LE Audio's sound (feature `le-audio`): LC3 in frames of 10 ms, the mix to the devices and their microphone back
//! ([`Music`], [`Speech`]); the other way round a host's sound into the mix ([`Heard`]) and the microphone to it
//! ([`Music`] again, with one channel). `kvm_leaudio` arranges it. The codec takes its memory from the heap, and only while there are streams.

use lc3::{Decoder, Encoder};

use crate::ring::Ring;
use crate::source::Source;
use crate::wireless::SPEECH_HZ;
use crate::{Frame, RATE};

const FRAME_US: u32 = 10_000;
/// Frames of the mix in one of the codec's.
const FRAMES: usize = (RATE / 100) as usize;
/// Samples of a microphone's frame.
const SPOKEN: usize = (SPEECH_HZ / 100) as usize;
/// The longest encoded frame the KVM asks for.
pub const MAX_OCTETS: usize = 100;

/// The longest a host may send.
pub const MAX_HEARD: usize = 120;
/// The two sides' packets of the same 10 ms come closer together than this.
const APART_US: u64 = 5_000;

/// Frames of the mix kept waiting, 20 ms: the codec takes 10 at once.
const WAITING: usize = 960;

/// What of the mix an encoded frame has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Left,
    Right,
    Mono,
}

struct Encoded {
    encoder: Encoder,
    frame: [u8; MAX_OCTETS],
}

/// The mix on its way to the devices.
pub struct Music {
    mix: Source<WAITING>,
    /// By [`Channel`].
    channels: [Option<Encoded>; 3],
    octets: usize,
}

impl Music {
    /// `channels` at `hz` in frames of `octets`; None: the codec has no such setting.
    pub fn new(hz: u32, octets: u16, channels: impl IntoIterator<Item = Channel>) -> Option<Music> {
        let octets = octets as usize;
        if !(lc3::MIN_FRAME_BYTES..=MAX_OCTETS).contains(&octets) {
            return None;
        }
        let mut m = Music { mix: Source::new(), channels: [const { None }; 3], octets };
        for c in channels {
            let e = &mut m.channels[c as usize];
            if e.is_none() {
                let encoder = Encoder::new(FRAME_US, hz, RATE).ok()?;
                *e = Some(Encoded { encoder, frame: [0; MAX_OCTETS] });
            }
        }
        Some(m)
    }

    /// Encodes the next 10 ms of the mix in `ring`: silence while there is too little.
    pub fn next<const N: usize>(&mut self, ring: &Ring<N>) {
        let mut mix = [[0i16; 2]; FRAMES];
        self.mix.read(ring, &mut mix);
        for (i, c) in self.channels.iter_mut().enumerate() {
            let Some(e) = c else { continue };
            let mut pcm = [0i16; FRAMES];
            for (s, f) in pcm.iter_mut().zip(&mix) {
                *s = match i {
                    0 => f[0],
                    1 => f[1],
                    _ => ((f[0] as i32 + f[1] as i32) / 2) as i16,
                };
            }
            // Both lengths are right, so it can't fail.
            let _ = e.encoder.encode(&pcm, &mut e.frame[..self.octets]);
        }
    }

    /// `c`'s frame of these 10 ms; empty if it isn't one of the channels.
    pub fn frame(&self, c: Channel) -> &[u8] {
        self.channels[c as usize].as_ref().map_or(&[], |e| &e.frame[..self.octets])
    }
}

/// A microphone: one channel at [`SPEECH_HZ`].
pub struct Speech(Decoder);

impl Speech {
    pub fn new() -> Option<Speech> {
        Decoder::new(FRAME_US, SPEECH_HZ, SPEECH_HZ).ok().map(Speech)
    }

    /// The next frame, or None for one that got lost, whose place the codec fills; into `ring`.
    pub fn receive<const N: usize>(&mut self, frame: Option<&[u8]>, ring: &Ring<N>) {
        let mut pcm = [0i16; SPOKEN];
        // A frame of a length the codec doesn't have is as good as lost.
        if self.0.decode(frame, &mut pcm).is_err() && self.0.decode(None, &mut pcm).is_err() {
            return;
        }
        ring.push(pcm.iter().map(|&s| -> Frame { [s, s] }));
    }
}

/// A host's sound: one or two channels, on one stream or two, at [`RATE`].
pub struct Heard {
    /// Left (or the only channel) and right.
    sides: [Option<Side>; 2],
    /// When the first of the sides that wait came.
    since: u64,
}

struct Side {
    decoder: Decoder,
    pcm: [i16; FRAMES],
    /// `pcm` is new: the other side's of the same 10 ms hasn't come yet.
    waiting: bool,
}

impl Side {
    /// The next frame; None: it got lost, and the codec fills its place.
    fn decode(&mut self, frame: Option<&[u8]>) {
        // A frame of a length the codec doesn't have is as good as lost.
        if self.decoder.decode(frame, &mut self.pcm).is_err() && self.decoder.decode(None, &mut self.pcm).is_err() {
            self.pcm = [0; FRAMES];
        }
        self.waiting = true;
    }
}

impl Heard {
    /// For the channels of all streams together, at the codec's rate `hz`; None: it has no such setting. A channel
    /// alone is heard on both sides, whichever it is.
    pub fn new(hz: u32, channels: impl IntoIterator<Item = Channel>) -> Option<Heard> {
        let mut h = Heard { sides: [None, None], since: 0 };
        for c in channels {
            let side = &mut h.sides[(c == Channel::Right) as usize];
            if side.is_none() {
                let decoder = Decoder::new(FRAME_US, hz, RATE).ok()?;
                *side = Some(Side { decoder, pcm: [0; FRAMES], waiting: false });
            }
        }
        h.sides.iter().any(Option::is_some).then_some(h)
    }

    /// A stream's next 10 ms, which came at `now_us`: a frame for each of `channels`, one after the other, or None if
    /// they got lost. What is complete goes into `ring`.
    ///
    /// The streams of the sides may start one after the other, and a packet can go missing without a word. Their
    /// packets are paired by the time they come, or the sides would stay 10 ms apart from then on.
    pub fn receive<const N: usize>(&mut self, channels: &[Channel], sdu: Option<&[u8]>, now_us: u64, ring: &Ring<N>) {
        let waiting = |h: &Heard| h.sides.iter().flatten().any(|s| s.waiting);
        if waiting(self) && now_us.saturating_sub(self.since) > APART_US {
            self.complete(ring);
        }
        let each = sdu.map_or(0, |s| s.len() / channels.len().max(1));
        let mut frames = sdu.filter(|_| each > 0).map(|s| s.chunks_exact(each));
        for c in channels {
            let i = (*c == Channel::Right) as usize;
            let frame = frames.as_mut().and_then(Iterator::next);
            if self.sides[i].as_ref().is_some_and(|s| s.waiting) {
                self.complete(ring);
            }
            if !waiting(self) {
                self.since = now_us;
            }
            if let Some(s) = &mut self.sides[i] {
                s.decode(frame);
            }
            if self.sides.iter().flatten().all(|s| s.waiting) {
                self.pass(ring);
            }
        }
    }

    /// The side that is missing won't come any more.
    fn complete<const N: usize>(&mut self, ring: &Ring<N>) {
        for s in self.sides.iter_mut().flatten().filter(|s| !s.waiting) {
            s.decode(None);
        }
        self.pass(ring);
    }

    fn pass<const N: usize>(&mut self, ring: &Ring<N>) {
        let [left, right] = &self.sides;
        // `new` makes one of them at least.
        let (Some(l), Some(r)) = (left.as_ref().or(right.as_ref()), right.as_ref().or(left.as_ref())) else { return };
        ring.push(l.pcm.iter().zip(&r.pcm).map(|(l, r)| -> Frame { [*l, *r] }));
        for s in self.sides.iter_mut().flatten() {
            s.waiting = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(hz: f64, rate: f64, i: usize) -> i16 {
        (8000.0 * (core::f64::consts::TAU * hz * i as f64 / rate).sin()) as i16
    }

    fn level(s: &[i16]) -> f64 {
        (2.0 * s.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / s.len() as f64).sqrt()
    }

    /// What a device hears of `channel` when the left has a tone of `left` Hz and the right one of `right`.
    fn heard(setting: (u32, u16), channel: Channel, left: f64, right: f64) -> Vec<i16> {
        let ring = Ring::<4096>::new();
        let mut m = Music::new(setting.0, setting.1, [Channel::Left, channel]).unwrap();
        let mut d = Decoder::new(FRAME_US, setting.0, RATE).unwrap();
        let (mut i, mut out) = (0, Vec::new());
        for _ in 0..200 {
            while ring.len() < WAITING {
                ring.push([[sine(left, 48_000.0, i), sine(right, 48_000.0, i)]]);
                i += 1;
            }
            m.next(&ring);
            assert_eq!(m.frame(channel).len(), setting.1 as usize);
            let mut pcm = [0; FRAMES];
            d.decode(Some(m.frame(channel)), &mut pcm).unwrap();
            out.extend_from_slice(&pcm);
        }
        out.split_off(48_000)
    }

    /// The tone's pitch, from its zero crossings.
    fn pitch(s: &[i16]) -> f64 {
        s.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count() as f64 * RATE as f64 / s.len() as f64
    }

    #[test]
    fn each_side_gets_its_own() {
        for setting in [(48_000, 100), (32_000, 80), (24_000, 60), (16_000, 40)] {
            for (channel, hz) in [(Channel::Left, 500.0), (Channel::Right, 2000.0)] {
                let s = heard(setting, channel, 500.0, 2000.0);
                let (l, p) = (level(&s), pitch(&s));
                // A lone tone comes out up to 10 % louder at the lower rates, as from Google's liblc3, bit for bit.
                assert!((7500.0..9000.0).contains(&l), "{setting:?} {channel:?}: {l}");
                assert!((p - hz).abs() < 0.01 * hz, "{setting:?} {channel:?}: {p} Hz");
            }
            let both = level(&heard(setting, Channel::Mono, 1000.0, 1000.0));
            assert!((7500.0..9000.0).contains(&both), "{both}");
        }
    }

    #[test]
    fn a_microphone_is_heard_and_a_lost_frame_filled() {
        let ring = Ring::<2048>::new();
        let mut e = Encoder::new(FRAME_US, SPEECH_HZ, SPEECH_HZ).unwrap();
        let mut s = Speech::new().unwrap();
        let mut out = Vec::new();
        for n in 0..100 {
            let pcm: [i16; SPOKEN] = core::array::from_fn(|i| sine(1000.0, 16_000.0, n * SPOKEN + i));
            let mut f = [0; 40];
            e.encode(&pcm, &mut f).unwrap();
            // Every tenth is lost, once in a while one of no use comes.
            s.receive(if n % 10 == 9 { None } else { Some(if n == 55 { &f[..3] } else { &f }) }, &ring);
            assert_eq!(ring.len(), SPOKEN);
            while let Some(f) = ring.pop() {
                assert_eq!(f[0], f[1]);
                out.push(f[0]);
            }
        }
        let l = level(&out[3200..]);
        assert!((6500.0..8500.0).contains(&l), "{l}");
    }

    #[test]
    fn settings_it_does_not_have() {
        assert!(Music::new(44_000, 100, [Channel::Mono]).is_none());
        assert!(Music::new(48_000, 155, [Channel::Mono]).is_none());
        assert!(Music::new(48_000, 100, [Channel::Mono]).unwrap().frame(Channel::Left).is_empty());
    }

    /// A host that sends 500 Hz on the left and 2 kHz on the right.
    struct Playing {
        left: Encoder,
        right: Encoder,
        n: usize,
    }

    impl Playing {
        fn new(hz: u32) -> Playing {
            let e = || Encoder::new(FRAME_US, hz, RATE).unwrap();
            Playing { left: e(), right: e(), n: 0 }
        }

        fn next(&mut self, octets: usize) -> [Vec<u8>; 2] {
            let at = self.n * FRAMES;
            self.n += 1;
            [(&mut self.left, 500.0), (&mut self.right, 2000.0)].map(|(e, hz)| {
                let pcm: [i16; FRAMES] = core::array::from_fn(|i| sine(hz, 48_000.0, at + i));
                let mut f = vec![0; octets];
                e.encode(&pcm, &mut f).unwrap();
                f
            })
        }
    }

    fn drain(ring: &Ring<8192>, out: &mut [Vec<i16>; 2]) -> usize {
        let mut n = 0;
        while let Some(f) = ring.pop() {
            out[0].push(f[0]);
            out[1].push(f[1]);
            n += 1;
        }
        n
    }

    fn tones(out: &[Vec<i16>; 2], left: f64, right: f64) {
        for (s, hz) in out.iter().zip([left, right]) {
            let (l, p) = (level(&s[9600..]), pitch(&s[9600..]));
            assert!((7500.0..9000.0).contains(&l) && (p - hz).abs() < 0.02 * hz, "{l}, {p} Hz, not {hz}");
        }
    }

    #[test]
    fn a_host_is_heard_however_it_sends() {
        use Channel::*;
        for (hz, octets) in [(48_000, 120), (48_000, 75), (32_000, 80), (24_000, 60), (16_000, 40)] {
            let ring = Ring::<8192>::new();
            let mut out = [Vec::new(), Vec::new()];
            // Both sides in one stream.
            let (mut h, mut p) = (Heard::new(hz, [Left, Right]).unwrap(), Playing::new(hz));
            for n in 0..100u64 {
                h.receive(&[Left, Right], Some(&p.next(octets).concat()), n * 10_000, &ring);
                assert_eq!(drain(&ring, &mut out), FRAMES);
            }
            tones(&out, 500.0, 2000.0);
            // A stream each.
            let (mut h, mut p) = (Heard::new(hz, [Left, Right]).unwrap(), Playing::new(hz));
            let mut out = [Vec::new(), Vec::new()];
            for n in 0..100u64 {
                let [l, r] = p.next(octets);
                h.receive(&[Left], Some(&l), n * 10_000, &ring);
                assert_eq!(drain(&ring, &mut out), 0);
                h.receive(&[Right], Some(&r), n * 10_000 + 1_500, &ring);
                assert_eq!(drain(&ring, &mut out), FRAMES);
            }
            tones(&out, 500.0, 2000.0);
            // One channel, wherever it belongs.
            for (c, i, tone) in [(Mono, 0, 500.0), (Left, 0, 500.0), (Right, 1, 2000.0)] {
                let (mut h, mut p) = (Heard::new(hz, [c]).unwrap(), Playing::new(hz));
                let mut out = [Vec::new(), Vec::new()];
                for n in 0..100u64 {
                    h.receive(&[c], Some(&p.next(octets)[i]), n * 10_000, &ring);
                    assert_eq!(drain(&ring, &mut out), FRAMES);
                }
                tones(&out, tone, tone);
            }
        }
        assert!(Heard::new(44_000, [Left]).is_none() && Heard::new(48_000, []).is_none());
    }

    #[test]
    fn lost_packets_leave_the_sides_together() {
        use Channel::*;
        let ring = Ring::<8192>::new();
        let mut out = [Vec::new(), Vec::new()];
        let (mut h, mut p) = (Heard::new(48_000, [Left, Right]).unwrap(), Playing::new(48_000));
        for n in 0..400u64 {
            let ([l, r], now) = (p.next(100), n * 10_000);
            // The right side's stream starts first. Later some are reported as lost, some not at all, some are of no use.
            match n {
                0..3 => {}
                _ if n % 40 == 10 => h.receive(&[Left], None, now, &ring),
                _ if n % 40 == 20 => {}
                _ if n % 40 == 30 => h.receive(&[Left], Some(&l[..7]), now, &ring),
                _ => h.receive(&[Left], Some(&l), now, &ring),
            }
            // In time with the left side's of the same 10 ms, never with the next one's.
            if n % 40 != 35 {
                h.receive(&[Right], Some(&r), now + 2_000, &ring);
                assert_eq!(h.sides.iter().flatten().filter(|s| s.waiting).count(), (n < 3 || n % 40 == 20) as usize);
            }
            drain(&ring, &mut out);
        }
        // Not a frame too many or too few.
        assert_eq!((out[0].len(), out[1].len()), (400 * FRAMES, 400 * FRAMES));
        tones(&out, 500.0, 2000.0);
    }
}
