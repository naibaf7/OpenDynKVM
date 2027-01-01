//! A USB sound card (DAC, headset) as the KVM's audio output: what it offers and how to set it up, by USB Audio Class 1
//! (Audio Devices 1.0, Audio Data Formats 1.0, Terminal Types 1.0).
//!
//! The KVM's USB host runs at full speed. A card that speaks Class 2 at high speed usually shows a Class 1 (or Class 2)
//! configuration there; Class 2 is not supported ([`Unusable::Class2`]).

use crate::{FRAMES_PER_MS, RATE};

const AUDIO: u8 = 1;
const AUDIOCONTROL: u8 = 1;
const AUDIOSTREAMING: u8 = 2;
const PROTOCOL_CLASS2: u8 = 0x20;
const INTERFACE: u8 = 4;
const ENDPOINT: u8 = 5;
const CS_INTERFACE: u8 = 0x24;
const CS_ENDPOINT: u8 = 0x25;
/// AudioControl descriptor subtypes.
const OUTPUT_TERMINAL: u8 = 3;
const FEATURE_UNIT: u8 = 6;
/// AudioStreaming descriptor subtypes.
const AS_GENERAL: u8 = 1;
const FORMAT_TYPE: u8 = 2;
const PCM: u16 = 1;
/// A terminal that is the USB stream itself.
const USB_STREAMING: u16 = 0x0101;
/// The longest a feedback endpoint waits between readings: 2^9 ms (Audio Devices 1.0 §4.6.2.1).
const MAX_REFRESH: u8 = 9;

/// How the endpoint gets along with the KVM's clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Sync {
    /// Its own clock: it says on its feedback endpoint how much it wants.
    Asynchronous,
    /// It follows what it gets.
    Adaptive,
    /// It follows the USB frames.
    Synchronous,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Feedback {
    /// Endpoint address (IN).
    pub ep: u8,
    pub period_ms: u16,
}

/// The sound quality wanted of a card, each way. One it doesn't have is no obstacle: it gets what it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Quality {
    /// The best for playing. From the microphone 16 bits if it has them: no PC gets more, and a packet is shorter.
    #[default]
    Auto,
    Bits16,
    /// 20 bits and more.
    Bits24,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Wish {
    pub output: Quality,
    pub microphone: Quality,
}

/// A 48 kHz stream of 16 bits or more: an alternate setting of an AudioStreaming interface.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Stream {
    pub iface: u8,
    pub alt: u8,
    /// Endpoint address.
    pub ep: u8,
    pub max_packet: u16,
    pub channels: u8,
    /// Bits of a sample, and the bytes they come in (2 to 4).
    pub bits: u8,
    pub bytes: u8,
    pub sync: Sync,
    pub feedback: Option<Feedback>,
    /// The rate has to be set ([`set_rate`]).
    pub rate_control: bool,
    /// The terminal it belongs to, for its [`Mute`].
    terminal: u8,
}

/// The mute switch of the playback path, or of the microphone's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Mute {
    /// The AudioControl interface.
    pub iface: u8,
    pub unit: u8,
    /// Channels that have one: bit 0 the master, bit n channel n.
    pub channels: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Card {
    pub playback: Stream,
    /// The card's microphone (mono or stereo), if it has one the KVM can read.
    pub capture: Option<Stream>,
    pub mute: Option<Mute>,
    pub capture_mute: Option<Mute>,
}

/// Why the KVM can't play to a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Unusable {
    /// Not a sound card, or one without an output (a microphone, a webcam).
    NoOutput,
    /// It speaks only USB Audio Class 2.
    Class2,
    /// It has an output, but not at 48 kHz in stereo with 16 bits or more.
    Format,
}

fn descriptors(raw: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut rest = raw;
    core::iter::from_fn(move || {
        let len = *rest.first()? as usize;
        if len < 2 || len > rest.len() {
            return None;
        }
        let (d, r) = rest.split_at(len);
        rest = r;
        Some(d)
    })
}

fn u16_at(d: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([d[at], d[at + 1]])
}

/// A FORMAT_TYPE_I descriptor's rates include 48 kHz.
fn has_rate(d: &[u8]) -> bool {
    let rate = |at: usize| d.get(at..at + 3).map(|b| u32::from_le_bytes([b[0], b[1], b[2], 0]));
    match d[7] {
        // continuous: lowest, highest
        0 => matches!((rate(8), rate(11)), (Some(lo), Some(hi)) if (lo..=hi).contains(&RATE)),
        n => (0..n as usize).any(|i| rate(8 + 3 * i) == Some(RATE)),
    }
}

/// An alternate setting while its descriptors are read.
#[derive(Default)]
struct Alt {
    iface: u8,
    alt: u8,
    terminal: u8,
    pcm: bool,
    channels: u8,
    /// Bits and bytes of a sample, if it is a format the KVM has.
    format: Option<(u8, u8)>,
    /// The data endpoint: address, attributes, packet size, synch address.
    data: Option<(u8, u8, u16, u8)>,
    rate_control: bool,
    feedback: Option<Feedback>,
}

impl Alt {
    fn stream(&self) -> Option<Stream> {
        let (ep, attributes, max_packet, _) = self.data?;
        let (bits, bytes) = self.format.filter(|_| self.pcm)?;
        let sync = match attributes >> 2 & 3 {
            1 => Sync::Asynchronous,
            2 => Sync::Adaptive,
            _ => Sync::Synchronous,
        };
        Some(Stream {
            iface: self.iface,
            alt: self.alt,
            ep,
            max_packet,
            channels: self.channels,
            bits,
            bytes,
            sync,
            feedback: self.feedback,
            rate_control: self.rate_control,
            terminal: self.terminal,
        })
    }
}

impl Stream {
    /// The larger, the further from what is wanted. `high`: that is more than 16 bits.
    fn off(&self, high: bool) -> u8 {
        // 24 bits in 3 bytes rather than in 4, which say no more and take longer.
        2 * ((self.bits > 16) != high) as u8 + (self.bytes == 4) as u8
    }
}

/// [`pick`] without a particular wish. Whether a card can be used at all doesn't depend on one.
pub fn find(config: &[u8]) -> Result<Card, Unusable> {
    pick(config, Wish::default())
}

/// Finds the output (and the microphone) in a configuration descriptor: of its formats the one closest to `wish`.
pub fn pick(config: &[u8], wish: Wish) -> Result<Card, Unusable> {
    let mut why = Unusable::NoOutput;
    let (mut playback, mut capture) = (None::<Stream>, None::<Stream>);
    // The first of several that are equally good.
    let better = |s: &Stream, than: &Option<Stream>, high| than.is_none_or(|t| s.off(high) < t.off(high));
    let mut done = |a: &Alt| {
        let Some((ep, _, max_packet, _)) = a.data else { return };
        let out = ep & 0x80 == 0;
        if out && why == Unusable::NoOutput {
            why = Unusable::Format;
        }
        let Some(s) = a.stream() else { return };
        let room = max_packet as usize >= FRAMES_PER_MS * s.channels as usize * s.bytes as usize;
        if out && s.channels == 2 && room {
            if better(&s, &playback, wish.output != Quality::Bits16) {
                playback = Some(s);
            }
        } else if !out && (1..=2).contains(&s.channels) && room {
            // A packet larger than one of 48 kHz is for a higher rate, which isn't asked for.
            if better(&s, &capture, wish.microphone == Quality::Bits24) {
                capture = Some(s);
            }
        }
    };
    let mut class2 = false;
    let mut subclass = 0;
    let mut alt = Alt::default();
    for d in descriptors(config) {
        match d[1] {
            INTERFACE if d.len() >= 9 => {
                done(&alt);
                alt = Alt { iface: d[2], alt: d[3], ..Alt::default() };
                subclass = if d[5] == AUDIO && d[7] != PROTOCOL_CLASS2 { d[6] } else { 0 };
                class2 |= d[5] == AUDIO && d[7] == PROTOCOL_CLASS2;
            }
            _ if subclass != AUDIOSTREAMING => {}
            CS_INTERFACE if d.len() >= 7 && d[2] == AS_GENERAL => {
                alt.terminal = d[3];
                alt.pcm = u16_at(d, 5) == PCM;
            }
            // type I, PCM: 16 bits in two bytes, or more in three or four
            CS_INTERFACE if d.len() >= 11 && d[2] == FORMAT_TYPE => {
                alt.channels = d[4];
                let (bytes, bits) = (d[5], d[6]);
                let fits = matches!((bytes, bits), (2, 16) | (3, 17..=24) | (4, 17..=32));
                alt.format = (d[3] == 1 && fits && has_rate(d)).then_some((bits, bytes));
            }
            // isochronous
            ENDPOINT if d.len() >= 7 && d[3] & 3 == 1 => {
                let feedback_of = alt.data.filter(|_| d[2] & 0x80 != 0).map(|(_, _, _, synch)| synch);
                if alt.data.is_none() {
                    alt.data = Some((d[2], d[3], u16_at(d, 4) & 0x7FF, d.get(8).copied().unwrap_or(0)));
                } else if feedback_of.is_some_and(|s| s == 0 || s == d[2]) {
                    let refresh = d.get(7).copied().unwrap_or(0).clamp(1, MAX_REFRESH);
                    alt.feedback = Some(Feedback { ep: d[2], period_ms: 1 << refresh });
                }
            }
            // the data endpoint's: it can set the sampling frequency
            CS_ENDPOINT if d.len() >= 4 && alt.feedback.is_none() => alt.rate_control |= d[3] & 1 != 0,
            _ => {}
        }
    }
    done(&alt);
    let Some(playback) = playback else {
        return Err(if class2 && why == Unusable::NoOutput { Unusable::Class2 } else { why });
    };
    let capture_mute = capture.and_then(|c| find_capture_mute(config, c.terminal));
    Ok(Card { playback, capture, mute: find_mute(config, playback.terminal), capture_mute })
}

/// The AudioControl interface's own descriptors, with its number.
fn control(config: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let (mut iface, mut on) = (0, false);
    descriptors(config).filter_map(move |d| {
        if d[1] == INTERFACE && d.len() >= 9 {
            (iface, on) = (d[2], d[5] == AUDIO && d[6] == AUDIOCONTROL);
        }
        (on && d[1] == CS_INTERFACE && d.len() >= 3).then_some((iface, d))
    })
}

/// The feature unit right behind the stream's terminal, or right before an output that isn't USB.
fn find_mute(config: &[u8], terminal: u8) -> Option<Mute> {
    let speaker = control(config)
        .find(|(_, d)| d[2] == OUTPUT_TERMINAL && d.len() >= 9 && u16_at(d, 4) != USB_STREAMING)
        .map(|(_, d)| d[7]);
    mute_of(config, |d| d[4] == terminal || Some(d[3]) == speaker)
}

/// The feature unit right before the microphone's stream, whose `terminal` is an output of the card's insides.
fn find_capture_mute(config: &[u8], terminal: u8) -> Option<Mute> {
    let (_, t) = control(config).find(|(_, d)| d[2] == OUTPUT_TERMINAL && d.len() >= 9 && d[3] == terminal)?;
    mute_of(config, |d| d[3] == t[7])
}

/// The first feature unit `is` picks that has a mute.
fn mute_of(config: &[u8], is: impl Fn(&[u8]) -> bool) -> Option<Mute> {
    control(config)
        .filter(|(_, d)| d[2] == FEATURE_UNIT && d.len() >= 7 && is(d))
        .find_map(|(iface, d)| {
            let size = d[5].max(1) as usize;
            // one control map per channel, the master's first; the string index ends the descriptor
            let maps = d[6..d.len() - 1].chunks_exact(size).take(8).enumerate();
            let channels = maps.fold(0u8, |c, (i, m)| c | (m[0] & 1) << i);
            (channels != 0).then_some(Mute { iface, unit: d[3], channels })
        })
}

/// A class or standard request with its data stage.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Request {
    pub setup: [u8; 8],
    data: [u8; 3],
    len: u8,
}

impl Request {
    fn new(request_type: u8, request: u8, value: u16, index: u16, data: &[u8]) -> Self {
        let ([v0, v1], [i0, i1]) = (value.to_le_bytes(), index.to_le_bytes());
        let mut d = [0; 3];
        d[..data.len()].copy_from_slice(data);
        Self { setup: [request_type, request, v0, v1, i0, i1, data.len() as u8, 0], data: d, len: data.len() as u8 }
    }

    pub fn data(&self) -> &[u8] {
        &self.data[..self.len as usize]
    }
}

const SET_CUR: u8 = 0x01;

/// Starts the stream (`on`), or stops it (alternate setting 0 has no bandwidth).
pub fn select(s: &Stream, on: bool) -> Request {
    Request::new(0x01, 0x0B, if on { s.alt as u16 } else { 0 }, s.iface as u16, &[])
}

/// 48 kHz, after [`select`]; only for a stream with `rate_control`.
pub fn set_rate(s: &Stream) -> Request {
    Request::new(0x22, SET_CUR, 0x0100, s.ep as u16, &RATE.to_le_bytes()[..3])
}

/// Turns the mute off, channel by channel. The card's own volume stays as it is: the KVM has no way of knowing how loud
/// it is in the ears.
pub fn unmute(m: &Mute) -> impl Iterator<Item = Request> {
    let m = *m;
    (0..8u16)
        .filter(move |c| m.channels >> c & 1 != 0)
        .map(move |c| Request::new(0x21, SET_CUR, 0x0100 | c, (m.unit as u16) << 8 | m.iface as u16, &[0]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    fn control(protocol: u8) -> Vec<u8> {
        #[rustfmt::skip]
        let d = [
            9, 2, 0, 0, 4, 1, 0, 0x80, 50,
            9, 4, 0, 0, 0, 1, 1, protocol, 0,
            10, 0x24, 1, 0, 1, 0, 0, 2, 1, 2,
            12, 0x24, 2, 1, 0x01, 0x01, 0, 2, 3, 0, 0, 0,        // USB stream in, ID 1
            9, 0x24, 3, 3, 0x02, 0x03, 0, 2, 0,                  // headphones, ID 3, from unit 2
            10, 0x24, 6, 2, 1, 1, 0x01, 0x02, 0x02, 0,           // feature unit 2: master mute, volumes
        ];
        d.to_vec()
    }

    fn alt0(iface: u8) -> [u8; 9] {
        [9, 4, iface, 0, 0, 1, 2, 0, 0]
    }

    /// An alternate setting with one format; `ep` = address, attributes, packet size.
    fn stream(iface: u8, alt: u8, ch: u8, bits: u8, rates: &[u32], ep: (u8, u8, u16), feedback: bool) -> Vec<u8> {
        let mut d = Vec::from([9, 4, iface, alt, 1 + feedback as u8, 1, 2, 0, 0, 7, 0x24, 1, 1, 1, 1, 0]);
        d.extend([8 + 3 * rates.len() as u8, 0x24, 2, 1, ch, bits / 8, bits, rates.len() as u8]);
        rates.iter().for_each(|r| d.extend(&r.to_le_bytes()[..3]));
        let [l, h] = ep.2.to_le_bytes();
        d.extend([9, 5, ep.0, ep.1, l, h, 1, 0, if feedback { 0x81 } else { 0 }, 7, 0x25, 1, 1, 0, 0, 0]);
        if feedback {
            d.extend([9, 5, 0x81, 1, 3, 0, 1, 3, 0]);
        }
        d
    }

    fn adaptive() -> Vec<u8> {
        [control(0), alt0(1).to_vec(), stream(1, 1, 2, 16, &[44_100, 48_000], (0x01, 0x09, 200), false)].concat()
    }

    #[test]
    fn a_simple_dongle() {
        let c = find(&adaptive()).unwrap();
        let p = c.playback;
        assert_eq!((p.iface, p.alt, p.ep, p.max_packet, p.sync), (1, 1, 1, 200, Sync::Adaptive));
        assert!(p.rate_control && p.feedback.is_none() && c.capture.is_none());
        assert_eq!(c.mute, Some(Mute { iface: 0, unit: 2, channels: 1 }));
        assert_eq!(select(&p, true).setup, [0x01, 0x0B, 1, 0, 1, 0, 0, 0]);
        assert_eq!(select(&p, false).setup, [0x01, 0x0B, 0, 0, 1, 0, 0, 0]);
        let r = set_rate(&p);
        assert_eq!((r.setup, r.data()), ([0x22, 1, 0, 1, 1, 0, 3, 0], &[0x80, 0xBB, 0][..]));
        let m: Vec<_> = unmute(&c.mute.unwrap()).collect();
        assert_eq!(m.len(), 1);
        assert_eq!((m[0].setup, m[0].data()), ([0x21, 1, 0, 1, 0, 2, 1, 0], &[0][..]));
    }

    #[test]
    fn asynchronous_with_feedback_and_a_microphone() {
        let cfg = [
            control(0),
            alt0(1).to_vec(),
            stream(1, 1, 2, 24, &[48_000], (0x01, 0x05, 294), true),
            stream(1, 2, 2, 16, &[48_000], (0x01, 0x05, 196), true),
            alt0(2).to_vec(),
            stream(2, 1, 1, 16, &[48_000], (0x82, 0x0D, 96), false),
        ]
        .concat();
        let c = find(&cfg).unwrap();
        assert_eq!((c.playback.alt, c.playback.bits, c.playback.sync), (1, 24, Sync::Asynchronous));
        assert_eq!(c.playback.feedback, Some(Feedback { ep: 0x81, period_ms: 8 }));
        let mic = c.capture.unwrap();
        assert_eq!((mic.iface, mic.ep, mic.channels, mic.sync), (2, 0x82, 1, Sync::Synchronous));
    }

    #[test]
    fn the_quality_is_what_was_asked_for_or_what_there_is() {
        use Quality::*;
        let card = |play: &[u8], mic: &[u8]| {
            let mut c = [control(0), alt0(1).to_vec()].concat();
            for (i, bits) in play.iter().enumerate() {
                let size = 49 * 2 * (*bits as u16 / 8);
                c.extend(stream(1, i as u8 + 1, 2, *bits, &[48_000, 96_000], (0x01, 0x05, size), true));
            }
            c.extend(alt0(2));
            for (i, bits) in mic.iter().enumerate() {
                let size = 49 * 2 * (*bits as u16 / 8);
                c.extend(stream(2, i as u8 + 1, 2, *bits, &[48_000], (0x82, 0x05, size), false));
            }
            c
        };
        let got = |c: &[u8], output, microphone| {
            let c = pick(c, Wish { output, microphone }).unwrap();
            let (p, m) = (c.playback, c.capture.unwrap());
            ((p.bits, p.bytes), (m.bits, m.bytes))
        };
        let (b16, b24) = ((16, 2), (24, 3));
        for both in [card(&[16, 24], &[16, 24]), card(&[24, 16], &[24, 16]), card(&[32, 16, 24], &[32, 24, 16])] {
            assert_eq!(got(&both, Auto, Auto), (b24, b16));
            assert_eq!(got(&both, Bits16, Bits24), (b16, b24));
            assert_eq!(got(&both, Bits24, Bits16), (b24, b16));
        }
        // The Sound Blaster G8's USB-1 port has nothing but 24 bits, and many dongles nothing but 16.
        for q in [Auto, Bits16, Bits24] {
            assert_eq!(got(&card(&[24], &[24]), q, q), (b24, b24));
            assert_eq!(got(&card(&[16], &[16]), q, q), (b16, b16));
            assert_eq!(got(&card(&[32], &[32]), q, q), ((32, 4), (32, 4)));
        }
    }

    /// The Sound Blaster G8's USB-2 port: microphone → unit 3 → USB, USB → unit 18 → headphones, a mute in each unit.
    #[test]
    fn the_microphone_has_a_mute_of_its_own() {
        #[rustfmt::skip]
        let control = [
            9, 2, 0, 0, 3, 1, 0, 0x80, 50,
            9, 4, 0, 0, 0, 1, 1, 0, 0,
            10, 0x24, 1, 0, 1, 0, 0, 2, 1, 2,
            12, 0x24, 2, 1, 0x01, 0x02, 0, 1, 0, 0, 0, 0,        // microphone, ID 1
            9, 0x24, 6, 3, 1, 1, 0x01, 0x02, 0,                  // its unit 3
            9, 0x24, 3, 4, 0x01, 0x01, 0, 3, 0,                  // USB stream out, ID 4, from unit 3
            12, 0x24, 2, 17, 0x01, 0x01, 0, 2, 3, 0, 0, 0,       // USB stream in, ID 17
            10, 0x24, 6, 18, 17, 1, 0x01, 0x02, 0x02, 0,         // its unit 18
            9, 0x24, 3, 19, 0x01, 0x03, 0, 18, 0,                // speaker, ID 19, from unit 18
        ];
        let with_terminal = |mut s: Vec<u8>, t: u8| {
            s[12] = t;
            s
        };
        let play = with_terminal(stream(1, 1, 2, 16, &[48_000], (0x03, 0x09, 196), false), 17);
        let mic = with_terminal(stream(2, 1, 1, 16, &[48_000], (0x84, 0x05, 194), false), 4);
        let c = find(&[control.to_vec(), play.clone(), mic].concat()).unwrap();
        assert_eq!(c.mute, Some(Mute { iface: 0, unit: 18, channels: 1 }));
        assert_eq!(c.capture_mute, Some(Mute { iface: 0, unit: 3, channels: 1 }));
        let c = find(&[control.to_vec(), play].concat()).unwrap();
        assert_eq!((c.capture, c.capture_mute), (None, None));
    }

    #[test]
    fn a_continuous_range() {
        let mut cfg =
            [control(0), alt0(1).to_vec(), stream(1, 1, 2, 16, &[8_000, 96_000], (1, 9, 192), false)].concat();
        let at = cfg.len() - 16 - 14 + 7;
        assert_eq!(cfg[at], 2);
        cfg[at] = 0;
        assert!(find(&cfg).is_ok());
    }

    #[test]
    fn what_cannot_be_used() {
        let with = |s: Vec<u8>| find(&[control(0), alt0(1).to_vec(), s].concat()).unwrap_err();
        assert_eq!(with(stream(1, 1, 2, 16, &[44_100], (1, 9, 180), false)), Unusable::Format);
        assert_eq!(with(stream(1, 1, 2, 8, &[48_000], (1, 9, 98), false)), Unusable::Format);
        assert_eq!(with(stream(1, 1, 2, 24, &[48_000], (1, 9, 196), false)), Unusable::Format, "no room for it");
        assert_eq!(with(stream(1, 1, 1, 16, &[48_000], (1, 9, 96), false)), Unusable::Format);
        assert_eq!(with(stream(1, 1, 1, 16, &[48_000], (0x81, 9, 96), false)), Unusable::NoOutput, "a microphone");
        assert_eq!(find(&[]), Err(Unusable::NoOutput));
        // Class 2: its interfaces carry another protocol number
        let mut c2 = control(0x20);
        c2.extend([9, 4, 1, 1, 1, 1, 2, 0x20, 0]);
        assert_eq!(find(&c2), Err(Unusable::Class2));
    }

    #[test]
    fn damaged_descriptors_never_panic() {
        let whole = adaptive();
        for n in 0..whole.len() {
            let _ = find(&whole[..n]);
        }
        for at in 0..whole.len() {
            for v in [0, 1, 2, 3, 7, 0x24, 0x7F, 0xFF] {
                let mut c = whole.clone();
                c[at] = v;
                let _ = find(&c);
            }
        }
    }
}
