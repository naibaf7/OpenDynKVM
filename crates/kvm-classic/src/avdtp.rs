//! AVDTP (1.3) as A2DP uses it: the signaling that sets one SBC stream up over a Classic link, either way, and the
//! header of its media packets. The ESP32-S31 port only.
//!
//! - [`Way::Out`]: the KVM is the source, the device a headset or speaker. [`Way::In`]: the KVM is the sink, the device
//!   a phone.
//! - Either side may set the stream up. The KVM does with [`Avdtp::begin`]: discover, capabilities, configuration, open;
//!   then [`Event::ConnectMedia`] asks for the second L2CAP channel. A device that does it itself finds both of the KVM's
//!   endpoints and gets its answers from [`Avdtp::receive`].
//! - One stream per link, one command under way at a time, and no fragmented messages: nothing here comes near an MTU.
//!
//! The codec itself is `kvm_audio::sbc`'s; here it is its four bytes of A2DP §4.3.2.

use heapless::Vec;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Out,
    In,
}

/// A message on the signaling channel.
pub type Msg = Vec<u8, 32>;
pub type Msgs = Vec<Msg, 2>;
/// SBC's codec information element: rates and channel modes, blocks/subbands/allocation, least and most bitpool.
pub type Codec = [u8; 4];

/// The KVM's endpoints.
const SOURCE: u8 = 1;
const SINK: u8 = 2;

mod signal {
    pub const DISCOVER: u8 = 0x01;
    pub const GET_CAPABILITIES: u8 = 0x02;
    pub const SET_CONFIGURATION: u8 = 0x03;
    pub const GET_CONFIGURATION: u8 = 0x04;
    pub const RECONFIGURE: u8 = 0x05;
    pub const OPEN: u8 = 0x06;
    pub const START: u8 = 0x07;
    pub const CLOSE: u8 = 0x08;
    pub const SUSPEND: u8 = 0x09;
    pub const ABORT: u8 = 0x0A;
    pub const GET_ALL_CAPABILITIES: u8 = 0x0C;
    pub const DELAY_REPORT: u8 = 0x0D;
}

const COMMAND: u8 = 0;
const GENERAL_REJECT: u8 = 1;
const ACCEPT: u8 = 2;
const REJECT: u8 = 3;

mod error {
    pub const BAD_ACP_SEID: u8 = 0x12;
    pub const SEP_IN_USE: u8 = 0x13;
    pub const UNSUPPORTED_CONFIGURATION: u8 = 0x29;
    pub const BAD_STATE: u8 = 0x31;
}

const MEDIA_TRANSPORT: u8 = 1;
const MEDIA_CODEC: u8 = 7;

// The first two bytes' bits.
const HZ_44100: u8 = 0x20;
const HZ_48000: u8 = 0x10;
const MONO: u8 = 0x08;
const DUAL: u8 = 0x04;
const STEREO: u8 = 0x02;
const JOINT: u8 = 0x01;
const BLOCKS: u8 = 0xF0;
const SUBBANDS: u8 = 0x0C;
const ALLOCATION: u8 = 0x03;
/// 16 blocks, 8 subbands, loudness: what every sink takes.
const BEST: u8 = 0x15;

/// What the KVM sends: its mix is at 48 kHz, which every sink must take; the most bits A2DP recommends (328 kbit/s).
const SOURCE_CODEC: Codec = [HZ_48000 | STEREO | JOINT, BEST, 2, 51];
/// What it takes: everything a sink has to.
const SINK_CODEC: Codec = [HZ_44100 | HZ_48000 | MONO | DUAL | STEREO | JOINT, 0xFF, 2, 53];

fn offered(way: Way) -> Codec {
    match way {
        Way::Out => SOURCE_CODEC,
        Way::In => SINK_CODEC,
    }
}

/// The sample rate of a chosen codec.
pub fn rate(c: Codec) -> u32 {
    if c[0] & HZ_44100 != 0 { 44_100 } else { 48_000 }
}

/// The best stream both sides have, from the device's capabilities.
fn choose(way: Way, theirs: Codec) -> Option<Codec> {
    let ours = offered(way);
    let both = [ours[0] & theirs[0], ours[1] & theirs[1]];
    let first = |v: u8, order: &[u8]| order.iter().copied().find(|b| v & b != 0);
    let a = first(both[0], &[HZ_48000, HZ_44100])? | first(both[0], &[JOINT, STEREO, DUAL, MONO])?;
    let b = first(both[1], &[0x10, 0x20, 0x40, 0x80])? | first(both[1], &[0x04, 0x08])? | first(both[1], &[1, 2])?;
    let (least, most) = (ours[2].max(theirs[2]), ours[3].min(theirs[3]));
    (least <= most).then_some([a, b, least, most])
}

/// Whether `c` is one stream (one bit of each kind) the KVM's endpoint for `way` takes.
fn takes(way: Way, c: Codec) -> bool {
    let ours = offered(way);
    let one = |v: u8, mask: u8, have: u8| (v & mask).count_ones() == 1 && v & mask & !have == 0;
    one(c[0], 0xF0, ours[0])
        && one(c[0], 0x0F, ours[0])
        && one(c[1], BLOCKS, ours[1])
        && one(c[1], SUBBANDS, ours[1])
        && one(c[1], ALLOCATION, ours[1])
        && c[2] <= c[3]
        && c[2] <= ours[3]
}

/// The SBC element among the service capabilities `s`.
fn sbc(mut s: &[u8]) -> Option<Codec> {
    while let [category, len, rest @ ..] = s {
        let body = rest.get(..*len as usize)?;
        if *category == MEDIA_CODEC
            && let [media, codec, a, b, c, d, ..] = *body
            && media >> 4 == 0
            && codec == 0
        {
            return Some([a, b, c, d]);
        }
        s = &rest[body.len()..];
    }
    None
}

fn services(c: Codec) -> [u8; 10] {
    [MEDIA_TRANSPORT, 0, MEDIA_CODEC, 6, 0, 0, c[0], c[1], c[2], c[3]]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum State {
    #[default]
    Idle,
    Configured,
    Open,
    Streaming,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// The KVM opened the stream: its media channel next (a second one to the same PSM).
    ConnectMedia,
    Started,
    Stopped,
    /// The stream is gone; the signaling channel stays.
    Closed,
    /// The device has no stream the KVM can use this way.
    Unusable,
}

/// One link's stream.
#[derive(Debug, Default)]
pub struct Avdtp {
    label: u8,
    state: State,
    way: Option<Way>,
    codec: Codec,
    /// The device's endpoint.
    remote: u8,
    /// The command waiting for its answer.
    asked: Option<u8>,
    /// Endpoints of the device still to be asked for their capabilities.
    candidates: Vec<u8, 8>,
}

impl Avdtp {
    pub fn new() -> Self {
        Self::default()
    }

    /// Which way the stream goes, once there is one.
    pub fn way(&self) -> Option<Way> {
        self.way.filter(|_| self.state != State::Idle)
    }

    pub fn codec(&self) -> Codec {
        self.codec
    }

    pub fn streaming(&self) -> bool {
        self.state == State::Streaming
    }

    /// Set up, or on the way to it.
    pub fn busy(&self) -> bool {
        self.state != State::Idle || self.asked.is_some()
    }

    fn command(&mut self, signal: u8, body: &[u8]) -> Msg {
        self.label = (self.label + 1) & 0x0F;
        self.asked = Some(signal);
        let mut m = Msg::new();
        let _ = m.extend_from_slice(&[self.label << 4 | COMMAND, signal]);
        let _ = m.extend_from_slice(body);
        m
    }

    /// Sets a stream up; the first command. None while there is one, or one is being set up.
    pub fn begin(&mut self, way: Way) -> Option<Msg> {
        if self.busy() {
            return None;
        }
        self.way = Some(way);
        Some(self.command(signal::DISCOVER, &[]))
    }

    /// Starts the open stream.
    pub fn start(&mut self) -> Option<Msg> {
        (self.state == State::Open && self.asked.is_none()).then(|| self.command(signal::START, &[self.remote << 2]))
    }

    /// Stops it, still open: the radio is free.
    pub fn suspend(&mut self) -> Option<Msg> {
        (self.state == State::Streaming && self.asked.is_none())
            .then(|| self.command(signal::SUSPEND, &[self.remote << 2]))
    }

    /// The media channel went, or never came.
    pub fn lost(&mut self) {
        *self = Self { label: self.label, ..Self::default() };
    }

    /// A message came: what to send goes into `out`.
    pub fn receive(&mut self, m: &[u8], out: &mut Msgs) -> Option<Event> {
        let &[head, id, ref body @ ..] = m else { return None };
        // Single packets only.
        if head & 0x0C != 0 {
            return None;
        }
        match head & 0x03 {
            COMMAND => self.asked_for(head >> 4, id & 0x3F, body, out),
            kind => {
                if head >> 4 != self.label || self.asked != Some(id & 0x3F) {
                    return None;
                }
                self.asked = None;
                self.answered(id & 0x3F, kind == ACCEPT, body, out)
            }
        }
    }

    fn asked_for(&mut self, label: u8, id: u8, body: &[u8], out: &mut Msgs) -> Option<Event> {
        let mut answer = |kind: u8, body: &[u8]| {
            let mut m = Msg::new();
            let _ = m.extend_from_slice(&[label << 4 | kind, id]);
            let _ = m.extend_from_slice(body);
            let _ = out.push(m);
        };
        let seid = body.first().map_or(0, |b| b >> 2);
        let way = match seid {
            SOURCE => Some(Way::Out),
            SINK => Some(Way::In),
            _ => None,
        };
        let ours = way.is_some() && self.way() == way;
        match id {
            signal::DISCOVER => {
                let used = |way| if self.way() == Some(way) { 0x02 } else { 0 };
                // Media type audio; bit 3: a sink.
                answer(ACCEPT, &[SOURCE << 2 | used(Way::Out), 0x00, SINK << 2 | used(Way::In), 0x08]);
                None
            }
            signal::GET_CAPABILITIES | signal::GET_ALL_CAPABILITIES => {
                match way {
                    Some(way) => answer(ACCEPT, &services(offered(way))),
                    None => answer(REJECT, &[error::BAD_ACP_SEID]),
                }
                None
            }
            signal::SET_CONFIGURATION => {
                let codec = body.get(2..).and_then(sbc);
                match (way, codec) {
                    (None, _) => answer(REJECT, &[0, error::BAD_ACP_SEID]),
                    _ if self.state != State::Idle => answer(REJECT, &[0, error::SEP_IN_USE]),
                    (Some(way), Some(c)) if takes(way, c) => {
                        self.way = Some(way);
                        self.codec = [c[0], c[1], c[2], c[3].min(offered(way)[3])];
                        self.remote = body[1] >> 2;
                        self.state = State::Configured;
                        answer(ACCEPT, &[]);
                    }
                    _ => answer(REJECT, &[MEDIA_CODEC, error::UNSUPPORTED_CONFIGURATION]),
                }
                None
            }
            signal::RECONFIGURE => {
                match body.get(1..).and_then(sbc).zip(way) {
                    Some((c, way)) if ours && self.state == State::Open && takes(way, c) => {
                        self.codec = [c[0], c[1], c[2], c[3].min(offered(way)[3])];
                        answer(ACCEPT, &[]);
                    }
                    _ => answer(REJECT, &[MEDIA_CODEC, error::UNSUPPORTED_CONFIGURATION]),
                }
                None
            }
            signal::GET_CONFIGURATION => {
                if ours {
                    answer(ACCEPT, &services(self.codec))
                } else {
                    answer(REJECT, &[error::BAD_STATE])
                }
                None
            }
            signal::OPEN if ours && self.state == State::Configured => {
                self.state = State::Open;
                answer(ACCEPT, &[]);
                None
            }
            signal::START if ours && matches!(self.state, State::Open | State::Streaming) => {
                let was = core::mem::replace(&mut self.state, State::Streaming);
                answer(ACCEPT, &[]);
                (was != State::Streaming).then_some(Event::Started)
            }
            signal::SUSPEND if ours && self.state == State::Streaming => {
                self.state = State::Open;
                answer(ACCEPT, &[]);
                Some(Event::Stopped)
            }
            signal::CLOSE if ours => {
                answer(ACCEPT, &[]);
                self.lost();
                Some(Event::Closed)
            }
            // Always accepted, whatever the state.
            signal::ABORT => {
                answer(ACCEPT, &[]);
                if !ours {
                    return None;
                }
                self.lost();
                Some(Event::Closed)
            }
            signal::DELAY_REPORT if ours => {
                answer(ACCEPT, &[]);
                None
            }
            // These two say which endpoint failed.
            signal::START | signal::SUSPEND => {
                answer(REJECT, &[seid << 2, error::BAD_STATE]);
                None
            }
            signal::OPEN | signal::CLOSE | signal::DELAY_REPORT => {
                answer(REJECT, &[error::BAD_STATE]);
                None
            }
            _ => {
                answer(GENERAL_REJECT, &[]);
                None
            }
        }
    }

    fn answered(&mut self, id: u8, accepted: bool, body: &[u8], out: &mut Msgs) -> Option<Event> {
        // The device set a stream up itself meanwhile: that one it is.
        let setting_up = matches!(id, signal::DISCOVER | signal::GET_CAPABILITIES | signal::SET_CONFIGURATION);
        if setting_up && self.state != State::Idle {
            return None;
        }
        let way = self.way?;
        match id {
            signal::DISCOVER if accepted => {
                let wanted = if way == Way::Out { 0x08 } else { 0x00 };
                self.candidates.clear();
                for e in body.as_chunks::<2>().0 {
                    // Not in use, audio, and the other end of the stream.
                    if e[0] & 0x02 == 0 && e[1] >> 4 == 0 && e[1] & 0x08 == wanted {
                        let _ = self.candidates.push(e[0] >> 2);
                    }
                }
                self.next(out)
            }
            signal::GET_CAPABILITIES => {
                let Some(codec) = accepted.then(|| sbc(body)).flatten().and_then(|c| choose(way, c)) else {
                    return self.next(out);
                };
                self.codec = codec;
                let ours = if way == Way::Out { SOURCE } else { SINK };
                let mut b = Vec::<u8, 12>::new();
                let _ = b.extend_from_slice(&[self.remote << 2, ours << 2]);
                let _ = b.extend_from_slice(&services(codec));
                let m = self.command(signal::SET_CONFIGURATION, &b);
                let _ = out.push(m);
                None
            }
            signal::SET_CONFIGURATION if accepted => {
                self.state = State::Configured;
                let m = self.command(signal::OPEN, &[self.remote << 2]);
                let _ = out.push(m);
                None
            }
            signal::OPEN if accepted => {
                self.state = State::Open;
                Some(Event::ConnectMedia)
            }
            signal::START => {
                if !accepted {
                    return Some(Event::Stopped);
                }
                let was = core::mem::replace(&mut self.state, State::Streaming);
                (was != State::Streaming).then_some(Event::Started)
            }
            // A device that refuses to stop gets nothing more to play either way.
            signal::SUSPEND => {
                self.state = State::Open;
                Some(Event::Stopped)
            }
            _ => {
                self.lost();
                Some(Event::Unusable)
            }
        }
    }

    /// The next endpoint's capabilities.
    fn next(&mut self, out: &mut Msgs) -> Option<Event> {
        if self.candidates.is_empty() {
            self.lost();
            return Some(Event::Unusable);
        }
        self.remote = self.candidates.remove(0);
        let m = self.command(signal::GET_CAPABILITIES, &[self.remote << 2]);
        let _ = out.push(m);
        None
    }
}

/// A media packet's headers: RTP's and SBC's.
pub const MEDIA_HEADER: usize = 13;

/// `time`: the first frame's place in the stream, in samples.
pub fn media_header(sequence: u16, time: u32, frames: u8) -> [u8; MEDIA_HEADER] {
    let (s, t) = (sequence.to_be_bytes(), time.to_be_bytes());
    // Version 2, dynamic payload type 96, source 1.
    [0x80, 0x60, s[0], s[1], t[0], t[1], t[2], t[3], 0, 0, 0, 1, frames & 0x0F]
}

/// The SBC frames of a media packet, one after the other. None for one that isn't whole frames.
pub fn media_payload(p: &[u8]) -> Option<&[u8]> {
    let head = *p.first()?;
    if head >> 6 != 2 {
        return None;
    }
    let mut at = 12 + 4 * (head & 0x0F) as usize;
    if head & 0x10 != 0 {
        at += 4 + 4 * u16::from_be_bytes([*p.get(at + 2)?, *p.get(at + 3)?]) as usize;
    }
    let (sbc, frames) = p.get(at..)?.split_first()?;
    (sbc & 0x80 == 0).then_some(frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hands messages back and forth until neither side has more to say; what happened on each.
    fn talk(a: &mut Avdtp, b: &mut Avdtp, first: Msg) -> (std::vec::Vec<Event>, std::vec::Vec<Event>) {
        let (mut ea, mut eb) = (std::vec![], std::vec![]);
        let mut to_b = std::vec![first];
        while !to_b.is_empty() {
            let (mut from_a, mut from_b) = (Msgs::new(), Msgs::new());
            for m in to_b.drain(..) {
                eb.extend(b.receive(&m, &mut from_b));
            }
            for m in &from_b {
                ea.extend(a.receive(m, &mut from_a));
            }
            to_b.extend(from_a);
        }
        (ea, eb)
    }

    #[test]
    fn either_side_sets_a_stream_up() {
        for (way, other) in [(Way::Out, Way::In), (Way::In, Way::Out)] {
            let (mut kvm, mut device) = (Avdtp::new(), Avdtp::new());
            let first = kvm.begin(way).unwrap();
            assert!(kvm.begin(way).is_none(), "one at a time");
            assert_eq!(talk(&mut kvm, &mut device, first), (std::vec![Event::ConnectMedia], std::vec![]));
            assert_eq!((kvm.way(), device.way()), (Some(way), Some(other)));
            assert_eq!(kvm.codec(), device.codec());
            assert_eq!((kvm.codec(), rate(kvm.codec())), ([HZ_48000 | JOINT, BEST, 2, 51], 48_000));
            let start = kvm.start().unwrap();
            assert_eq!(talk(&mut kvm, &mut device, start), (std::vec![Event::Started], std::vec![Event::Started]));
            assert!(kvm.streaming() && device.streaming());
            let stop = device.suspend().unwrap();
            assert_eq!(talk(&mut device, &mut kvm, stop), (std::vec![Event::Stopped], std::vec![Event::Stopped]));
            assert!(!kvm.streaming() && kvm.start().is_some());
        }
    }

    #[test]
    fn a_phone_sets_44100_hz_up_and_closes() {
        let mut kvm = Avdtp::new();
        let mut ask = |m: &[u8]| {
            let mut out = Msgs::new();
            let e = kvm.receive(m, &mut out);
            (e, out.first().map(|m| m.to_vec()).unwrap_or_default())
        };
        assert_eq!(ask(&[0x10, 0x01]).1, [0x12, 0x01, 0x04, 0x00, 0x08, 0x08]);
        assert_eq!(ask(&[0x20, 0x0C, 0x08]).1, [0x22, 0x0C, 1, 0, 7, 6, 0, 0, 0x3F, 0xFF, 2, 53]);
        // To the sink from its endpoint 5; opening before that isn't possible.
        assert_eq!(ask(&[0x30, 0x06, 0x08]).1, [0x33, 0x06, 0x31]);
        let set = [0x40, 0x03, 0x08, 0x14, 1, 0, 7, 6, 0, 0, HZ_44100 | JOINT, BEST, 2, 53];
        assert_eq!(ask(&set).1, [0x42, 0x03]);
        assert_eq!(ask(&set).1, [0x43, 0x03, 0, 0x13], "in use");
        assert_eq!(ask(&[0x50, 0x06, 0x08]).1, [0x52, 0x06]);
        assert_eq!(ask(&[0x60, 0x07, 0x08]), (Some(Event::Started), std::vec![0x62, 0x07]));
        assert_eq!(ask(&[0x70, 0x08, 0x08]), (Some(Event::Closed), std::vec![0x72, 0x08]));
        assert_eq!(ask(&[0x80, 0x07, 0x08]).1, [0x83, 0x07, 0x08, 0x31], "nothing to start");
        assert_eq!(ask(&[0x90, 0x3E]).1, [0x91, 0x3E], "no such signal");
        kvm.receive(&set, &mut Msgs::new());
        assert_eq!((kvm.way(), rate(kvm.codec())), (Some(Way::In), 44_100));
    }

    #[test]
    fn a_stream_it_cannot_take_is_refused() {
        let mut kvm = Avdtp::new();
        for codec in [
            // Two rates; 16 kHz; a source endpoint asked for 44.1 kHz; another codec.
            [0x08, 0, 0x31, BEST, 2, 53],
            [0x08, 0, 0x81, BEST, 2, 53],
            [0x04, 0, 0x21, BEST, 2, 53],
            [0x08, 2, 0x21, BEST, 2, 53],
        ] {
            let mut m = std::vec![0x10, 0x03, codec[0], 0x04, 7, 6, 0];
            m.extend_from_slice(&codec[1..]);
            let mut out = Msgs::new();
            assert_eq!(kvm.receive(&m, &mut out), None);
            assert_eq!(out[0].as_slice(), &[0x13, 0x03, 7, 0x29], "{codec:?}");
            assert!(!kvm.busy());
        }
    }

    #[test]
    fn endpoints_without_sbc_are_passed_over() {
        let mut kvm = Avdtp::new();
        let discover = kvm.begin(Way::Out).unwrap();
        assert_eq!(discover.as_slice(), &[0x10, 0x01]);
        // A source, a sink in use, a sink with AAC only, one with SBC.
        let mut out = Msgs::new();
        kvm.receive(&[0x12, 0x01, 0x04, 0x00, 0x0A, 0x08, 0x0C, 0x08, 0x10, 0x08], &mut out);
        assert_eq!(out[0].as_slice(), &[0x20, 0x02, 0x0C]);
        out.clear();
        kvm.receive(&[0x22, 0x02, 1, 0, 7, 8, 0, 2, 0x80, 0x01, 0x04, 0x03, 0xE8, 0x00], &mut out);
        assert_eq!(out[0].as_slice(), &[0x30, 0x02, 0x10]);
        out.clear();
        // An answer with an old label isn't one.
        assert_eq!(kvm.receive(&[0x22, 0x02, 1, 0], &mut out), None);
        kvm.receive(&[0x32, 0x02, 1, 0, 7, 6, 0, 0, 0xFF, 0xFF, 2, 35], &mut out);
        let set = [0x40, 0x03, 0x10, 0x04, 1, 0, 7, 6, 0, 0, 0x11, 0x15, 2, 35];
        assert_eq!(out[0].as_slice(), &set, "no more bits than it takes");
        // It refuses: nothing left.
        assert_eq!(kvm.receive(&[0x43, 0x03, 7, 0x29], &mut out), Some(Event::Unusable));
        assert!(!kvm.busy());
    }

    #[test]
    fn media_packets() {
        let mut p = media_header(0x1234, 640, 5).to_vec();
        p.extend_from_slice(&[0x9C, 1, 2]);
        assert_eq!(media_payload(&p), Some(&[0x9C, 1, 2][..]));
        // With an extension of one word.
        let mut x = std::vec![0x90, 0x60, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0xBE, 0xDE, 0, 1, 9, 9, 9, 9, 0x01, 0x9C];
        assert_eq!(media_payload(&x), Some(&[0x9C][..]));
        x[20] = 0x81;
        assert_eq!(media_payload(&x), None, "a piece of a frame");
        assert_eq!(media_payload(&[0x80; 5]), None);
    }
}
