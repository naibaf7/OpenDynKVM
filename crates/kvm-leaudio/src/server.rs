//! The other way round: the KVM as an LE Audio device of a Bluetooth host (BAP's unicast server). The
//! host has the KVM paired as a keyboard and mouse; over the same pairing it plays into the KVM's mix, and hears its
//! microphone.
//!
//! [`Server`] is one host's: the state of the stream endpoints, what the host reads of them and writes to them, and what
//! the controller has to do ([`Server::poll`]). The values that never change are constants here ([`SINK_PAC`] and so
//! on). Like the rest of this crate it knows no radio.

use heapless::Vec;

use crate::ascs::{CONFIG_CODEC, CONFIG_QOS, ENABLE, INTERVAL, RECEIVER_READY, RELEASE, State};
use crate::group::Channels;
use crate::ltv;
use crate::pacs::{LC3, Setting, context};
use crate::uuid::{COMMON_AUDIO, STREAM_CONTROL};

/// Endpoints: two to play to (left and right, or both on one), and the microphone.
pub const ENDPOINTS: usize = 3;
const MICROPHONE: usize = 2;
/// Streams of one host.
pub const STREAMS: usize = 2;

const DISABLE: u8 = 5;
const RECEIVER_STOP: u8 = 6;
const METADATA: u8 = 7;

/// 16, 24, 32 and 48 kHz; 10 ms; one or two channels of 40 to 120 octets.
pub const SINK_PAC: [u8; 27] =
    [1, LC3, 0, 0, 0, 0, 19, 3, 1, 0xB4, 0, 2, 2, 2, 2, 3, 3, 5, 4, 40, 0, 120, 0, 2, 5, 2, 0];
/// 16, 24 and 32 kHz; 10 ms; one channel of 40 to 80 octets.
pub const SOURCE_PAC: [u8; 24] = [1, LC3, 0, 0, 0, 0, 16, 3, 1, 0x34, 0, 2, 2, 2, 2, 3, 1, 5, 4, 40, 0, 80, 0, 0];
/// Front left and front right.
pub const SINK_LOCATIONS: [u8; 4] = [3, 0, 0, 0];
pub const SOURCE_LOCATIONS: [u8; 4] = [1, 0, 0, 0];
/// What may be played: everything; what the microphone is for: calls, games, recording, assistants.
const PLAYED: u16 = 0x0FFF;
const RECORDED: u16 = context::UNSPECIFIED | context::CONVERSATIONAL | 1 << 3 | 1 << 5 | 1 << 6;
pub const SUPPORTED_CONTEXTS: [u8; 4] = contexts(PLAYED, RECORDED);
/// TMAP: Call Terminal and Unicast Media Receiver.
pub const TMAP_ROLE: [u8; 2] = [1 << 1 | 1 << 3, 0];

const fn contexts(played: u16, recorded: u16) -> [u8; 4] {
    let ([a, b], [c, d]) = (played.to_le_bytes(), recorded.to_le_bytes());
    [a, b, c, d]
}

/// What the KVM's settings let the hosts have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    pub sound: bool,
    pub microphone: bool,
}

impl Offer {
    /// The value of Available Audio Contexts.
    pub const fn contexts(self) -> [u8; 4] {
        contexts(if self.sound { PLAYED } else { 0 }, if self.microphone { RECORDED } else { 0 })
    }

    /// Service data for the advertisement (BAP 3.5.3, CAP 8.1.1), for hosts that look for such a device: its type
    /// byte and value of each. `ask`: the KVM wants to be connected to now.
    pub fn announcements(self, ask: bool) -> ([u8; 8], [u8; 3]) {
        let ([a, b], [c, d], [e, f, g, h]) =
            (STREAM_CONTROL.to_le_bytes(), COMMON_AUDIO.to_le_bytes(), self.contexts());
        ([a, b, ask as u8, e, f, g, h, 0], [c, d, ask as u8])
    }
}

/// An endpoint's value, the longest there is.
pub type Value = Vec<u8, 60>;
/// The control point's answer: its operation, the count, and three octets for each endpoint.
pub type Answer = Vec<u8, { 2 + 3 * 8 }>;

/// An answer's code and reason.
type Verdict = Result<(), (u8, u8)>;

const TRUNCATED: u8 = 0x02;
const NO_ENDPOINT: Verdict = Err((0x03, 0));
const WRONG_STATE: Verdict = Err((0x04, 0));
const WRONG_DIRECTION: Verdict = Err((0x05, 0));
const NO_CONTEXT: Verdict = Err((0x0B, 2));
const NO_ROOM: Verdict = Err((0x0D, 0));

const fn invalid(reason: u8) -> Verdict {
    Err((0x09, reason))
}

struct Endpoint {
    state: State,
    /// The codec's configuration as the host wrote it, and what it means.
    codec: Vec<u8, 32>,
    setting: Setting,
    channels: Channels,
    /// As written: the group's and the stream's number, the interval, framing, PHY, SDU, retransmissions, latency and
    /// presentation delay.
    qos: [u8; 15],
    metadata: Vec<u8, 40>,
}

impl Endpoint {
    const fn new() -> Self {
        Endpoint {
            state: State::Idle,
            codec: Vec::new(),
            setting: Setting { hz: 0, octets: 0 },
            channels: Channels::Mono,
            qos: [0; 15],
            metadata: Vec::new(),
        }
    }

    /// The numbers of its group and stream, once it has them.
    fn stream(&self) -> Option<(u8, u8)> {
        (!matches!(self.state, State::Idle | State::CodecConfigured)).then_some((self.qos[0], self.qos[1]))
    }

    fn active(&self) -> bool {
        matches!(self.state, State::Enabling | State::Streaming | State::Disabling)
    }

    fn value(&self, id: u8) -> Value {
        let mut v = Value::new();
        let mut add = |b: &[u8]| {
            let _ = v.extend_from_slice(b);
        };
        add(&[id, self.state as u8]);
        match self.state {
            State::Idle | State::Releasing => {}
            State::CodecConfigured => {
                // Unframed as well, best on 2M; 5 retransmissions, 20 ms; 20 to 40 ms until it is heard, none liked best.
                add(&[0, 2, 5, 20, 0, 0x20, 0x4E, 0, 0x40, 0x9C, 0, 0, 0, 0, 0, 0, 0]);
                add(&[LC3, 0, 0, 0, 0, self.codec.len() as u8]);
                add(&self.codec);
            }
            State::QosConfigured => add(&self.qos),
            State::Enabling | State::Streaming | State::Disabling => {
                add(&[self.qos[0], self.qos[1], self.metadata.len() as u8]);
                add(&self.metadata);
            }
        }
        v
    }
}

/// A stream the host set up.
#[derive(Clone, Copy)]
struct Stream {
    id: (u8, u8),
    handle: u16,
    up: bool,
    /// The data path from the host, and to it.
    from: bool,
    to: bool,
    /// Its disconnection was asked for.
    leaving: bool,
}

/// What the controller is to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Do {
    /// Attach the KVM's data to a stream, the way to the host or from it; [`Server::attached`].
    Attach {
        handle: u16,
        to_host: bool,
    },
    Disconnect(u16),
}

/// What is streaming.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hearing {
    /// The host's sound: each stream, with its channels; the codec setting of all of them.
    pub streams: Vec<(u16, Channels), STREAMS>,
    pub setting: Setting,
    /// The stream the microphone goes out on.
    pub microphone: Option<(u16, Setting)>,
}

/// How long the host gets to take a released stream down itself.
const GRACE_MS: u64 = 500;

pub struct Server {
    offer: Offer,
    endpoints: [Endpoint; ENDPOINTS],
    streams: Vec<Stream, STREAMS>,
    /// Endpoints the host hasn't been told of, a bit each.
    changed: u8,
    /// When a released stream is taken down.
    down_at: Option<u64>,
}

impl Default for Server {
    fn default() -> Self {
        Self::new()
    }
}

impl Server {
    pub const fn new() -> Self {
        Server {
            offer: Offer { sound: false, microphone: false },
            endpoints: [const { Endpoint::new() }; ENDPOINTS],
            streams: Vec::new(),
            changed: 0,
            down_at: None,
        }
    }

    /// The host's connection ended: its streams are gone with it.
    pub fn reset(&mut self) {
        *self = Server { offer: self.offer, ..Server::new() };
    }

    /// What isn't offered any more stops.
    pub fn offer(&mut self, offer: Offer) {
        self.offer = offer;
        for i in 0..ENDPOINTS {
            if self.endpoints[i].active() && !self.offered(i) {
                self.go(i, State::Releasing);
            }
        }
    }

    fn offered(&self, i: usize) -> bool {
        if i == MICROPHONE { self.offer.microphone } else { self.offer.sound }
    }

    fn go(&mut self, i: usize, state: State) {
        self.endpoints[i].state = state;
        self.changed |= 1 << i;
        if state == State::Releasing {
            self.down_at = None;
        }
    }

    // What the host reads.

    /// Endpoint `i`'s value (0 and 1: to play to, 2: the microphone).
    pub fn value(&self, i: usize) -> Value {
        self.endpoints[i].value(i as u8 + 1)
    }

    /// Whether there is one for [`Server::take_changed`].
    pub fn changed(&self) -> bool {
        self.changed != 0
    }

    /// The next endpoint whose value the host is to be told.
    pub fn take_changed(&mut self) -> Option<usize> {
        let i = self.changed.trailing_zeros() as usize;
        (i < ENDPOINTS).then(|| {
            self.changed &= !(1 << i);
            i
        })
    }

    // What the host writes.

    /// A write to the control point: the answer, to be notified before the endpoints that changed.
    pub fn write(&mut self, data: &[u8]) -> Answer {
        let mut answer = Answer::new();
        let (op, count, rest) = match *data {
            [op, count, ref rest @ ..] => (op, count, rest),
            [op] => (op, 0, &[][..]),
            [] => (0, 0, &[][..]),
        };
        let whole = |code| Answer::from_slice(&[op, 0xFF, 0, code, 0]).unwrap_or_default();
        if !(CONFIG_CODEC..=RELEASE).contains(&op) {
            return whole(0x01);
        }
        // All of it is read before any of it is done.
        if count == 0 || count > 8 || parts(op, count, rest).is_none() {
            return whole(TRUNCATED);
        }
        let _ = answer.extend_from_slice(&[op, count]);
        let mut rest = rest;
        for _ in 0..count {
            let Some((part, r)) = part(op, rest) else { break };
            rest = r;
            let (code, reason) = match self.operate(op, part) {
                Ok(()) => (0, 0),
                Err(e) => e,
            };
            let _ = answer.extend_from_slice(&[part[0], code, reason]);
        }
        answer
    }

    /// `part`: the endpoint's number and the operation's parameters for it, complete.
    fn operate(&mut self, op: u8, part: &[u8]) -> Verdict {
        use State::*;
        let (id, p) = (part[0], &part[1..]);
        let Some(i) = (id as usize).checked_sub(1).filter(|i| *i < ENDPOINTS) else { return NO_ENDPOINT };
        let state = self.endpoints[i].state;
        let source = i == MICROPHONE;
        let next = match (op, state) {
            (CONFIG_CODEC, Idle | CodecConfigured | QosConfigured) => {
                let (setting, channels) = codec(source, p)?;
                let e = &mut self.endpoints[i];
                let Ok(codec) = Vec::from_slice(&p[8..]) else { return NO_ROOM };
                (e.codec, e.setting, e.channels) = (codec, setting, channels);
                CodecConfigured
            }
            (CONFIG_QOS, CodecConfigured | QosConfigured) => {
                self.qos(i, p)?;
                QosConfigured
            }
            (ENABLE, QosConfigured) => {
                self.metadata(i, &p[1..])?;
                Enabling
            }
            (METADATA, Enabling | Streaming) => {
                self.metadata(i, &p[1..])?;
                state
            }
            (RECEIVER_READY | RECEIVER_STOP, _) if !source => return WRONG_DIRECTION,
            (RECEIVER_READY, Enabling) if self.stream_of(i).is_some_and(|s| s.up) => Streaming,
            (RECEIVER_STOP, Disabling) => QosConfigured,
            // The host says when it stops hearing the microphone.
            (DISABLE, Enabling | Streaming) if source => Disabling,
            (DISABLE, Enabling | Streaming) => QosConfigured,
            (RELEASE, CodecConfigured | QosConfigured | Enabling | Streaming | Disabling) => Releasing,
            _ => return WRONG_STATE,
        };
        self.go(i, next);
        Ok(())
    }

    fn qos(&mut self, i: usize, p: &[u8]) -> Verdict {
        let Some(&q) = p.first_chunk::<15>() else { return invalid(0) };
        let u24 = |i: usize| u32::from_le_bytes([q[i], q[i + 1], q[i + 2], 0]);
        let e = &self.endpoints[i];
        let sdu = u16::from_le_bytes([q[7], q[8]]);
        let delay = u24(12);
        if u24(2) != INTERVAL {
            return invalid(3);
        }
        if q[5] > 1 {
            return invalid(4);
        }
        if q[6] & 7 == 0 {
            return invalid(5);
        }
        if sdu != e.setting.octets * e.channels.count() as u16 {
            return invalid(6);
        }
        if !(20_000..=40_000).contains(&delay) {
            return invalid(9);
        }
        // Two endpoints of one direction can't share a stream.
        let twin = (0..ENDPOINTS).find(|&j| {
            j != i && (j == MICROPHONE) == (i == MICROPHONE) && self.endpoints[j].stream() == Some((q[0], q[1]))
        });
        if twin.is_some() {
            return invalid(0x0A);
        }
        self.endpoints[i].qos = q;
        Ok(())
    }

    fn metadata(&mut self, i: usize, m: &[u8]) -> Verdict {
        let offered = u16::from_le_bytes(if i == MICROPHONE {
            [self.offer.contexts()[2], self.offer.contexts()[3]]
        } else {
            [self.offer.contexts()[0], self.offer.contexts()[1]]
        });
        // Streaming_Audio_Contexts; without it the use is unspecified.
        let wanted = ltv(m)
            .find_map(|(ty, v)| (ty == 2).then(|| v.try_into().map(u16::from_le_bytes)))
            .unwrap_or(Ok(context::UNSPECIFIED));
        match wanted {
            Ok(w) if w & offered != 0 => {}
            Ok(_) => return NO_CONTEXT,
            Err(_) => return Err((0x0C, 2)),
        }
        let Ok(m) = Vec::from_slice(m) else { return NO_ROOM };
        self.endpoints[i].metadata = m;
        Ok(())
    }

    // The streams, as the controller tells of them.

    fn stream_of(&self, i: usize) -> Option<&Stream> {
        let id = self.endpoints[i].stream()?;
        self.streams.iter().find(|s| s.id == id)
    }

    /// The host asks to connect stream `cis` of its group `cig` as `handle`: whether to accept.
    pub fn requested(&mut self, cig: u8, cis: u8, handle: u16) -> bool {
        let id = (cig, cis);
        let known = self.endpoints.iter().any(|e| e.stream() == Some(id) && e.state != State::Releasing);
        if !known || self.streams.iter().any(|s| s.id == id) {
            return false;
        }
        self.streams.push(Stream { id, handle, up: false, from: false, to: false, leaving: false }).is_ok()
    }

    /// Whether `handle` is one of this host's streams.
    pub fn has(&self, handle: u16) -> bool {
        self.streams.iter().any(|s| s.handle == handle)
    }

    pub fn connected(&mut self, handle: u16, ok: bool) {
        if !ok {
            self.disconnected(handle);
        } else if let Some(s) = self.streams.iter_mut().find(|s| s.handle == handle) {
            s.up = true;
        }
    }

    pub fn disconnected(&mut self, handle: u16) {
        let Some(at) = self.streams.iter().position(|s| s.handle == handle) else { return };
        let id = self.streams.swap_remove(at).id;
        for i in 0..ENDPOINTS {
            if self.endpoints[i].stream() == Some(id) && self.endpoints[i].active() {
                self.go(i, State::QosConfigured);
            }
        }
    }

    /// What [`Do::Attach`] came to.
    pub fn attached(&mut self, handle: u16, to_host: bool, ok: bool) {
        let Some(s) = self.streams.iter_mut().find(|s| s.handle == handle) else { return };
        if !ok {
            s.leaving = true;
        } else if to_host {
            s.to = true;
        } else {
            s.from = true;
        }
    }

    /// Another host's sound comes now: this one's ends.
    pub fn give_way(&mut self) {
        for i in 0..ENDPOINTS {
            if self.endpoints[i].active() {
                self.go(i, State::Releasing);
            }
        }
        for s in &mut self.streams {
            s.leaving = true;
        }
    }

    /// A stream is up or on its way.
    pub fn busy(&self) -> bool {
        !self.streams.is_empty() || self.endpoints.iter().any(|e| e.active())
    }

    /// What the controller is to do next, `now` in ms. To be asked again until there is nothing.
    pub fn poll(&mut self, now: u64) -> Option<Do> {
        for i in 0..ENDPOINTS {
            let stream = self.stream_of(i).copied();
            match (self.endpoints[i].state, stream) {
                (State::Enabling | State::Streaming, Some(s)) if s.up && !s.leaving => {
                    let to_host = i == MICROPHONE;
                    if !(if to_host { s.to } else { s.from }) {
                        return Some(Do::Attach { handle: s.handle, to_host });
                    }
                    // The KVM is ready to hear as soon as the data is attached. For the microphone the host says so.
                    if !to_host && self.endpoints[i].state == State::Enabling {
                        self.go(i, State::Streaming);
                    }
                }
                (State::Releasing, None) => self.go(i, State::Idle),
                _ => {}
            }
        }
        // Released streams go: the host takes them down, or the KVM does after a while.
        let released = |s: &Stream| {
            !s.leaving
                && self.endpoints.iter().any(|e| e.stream() == Some(s.id) && e.state == State::Releasing)
                && !self.endpoints.iter().any(|e| e.stream() == Some(s.id) && e.state != State::Releasing)
        };
        if self.streams.iter().any(released) {
            let at = *self.down_at.get_or_insert(now + GRACE_MS);
            if now >= at {
                let gone: Vec<u16, STREAMS> = self.streams.iter().filter(|s| released(s)).map(|s| s.handle).collect();
                for s in self.streams.iter_mut().filter(|s| gone.contains(&s.handle)) {
                    s.leaving = true;
                }
            }
        }
        // `leaving` with `up`: the disconnection still has to be asked for.
        let s = self.streams.iter_mut().find(|s| s.leaving && s.up)?;
        s.up = false;
        Some(Do::Disconnect(s.handle))
    }

    /// What streams now, or nothing.
    pub fn hearing(&self) -> Option<Hearing> {
        let runs = |i: usize| {
            let s = self.stream_of(i)?;
            let e = &self.endpoints[i];
            let ready = if i == MICROPHONE { s.to } else { s.from };
            (e.state == State::Streaming && s.up && ready).then_some((s.handle, e))
        };
        let mut h = Hearing { streams: Vec::new(), setting: Setting { hz: 0, octets: 0 }, microphone: None };
        for (handle, e) in (0..MICROPHONE).filter_map(runs) {
            if h.streams.is_empty() || e.setting == h.setting {
                h.setting = e.setting;
                let _ = h.streams.push((handle, e.channels));
            }
        }
        h.microphone = runs(MICROPHONE).map(|(handle, e)| (handle, e.setting));
        (!h.streams.is_empty() || h.microphone.is_some()).then_some(h)
    }
}

/// The next endpoint's part of an operation's parameters (its number first), and the rest.
fn part(op: u8, data: &[u8]) -> Option<(&[u8], &[u8])> {
    let len = match op {
        // Latency, PHY, codec, the length of its configuration.
        CONFIG_CODEC => 9 + *data.get(8)? as usize,
        CONFIG_QOS => 16,
        ENABLE | METADATA => 2 + *data.get(1)? as usize,
        _ => 1,
    };
    data.split_at_checked(len)
}

/// Whether `data` has all `count` parts, and nothing more.
fn parts(op: u8, count: u8, mut data: &[u8]) -> Option<()> {
    for _ in 0..count {
        data = part(op, data)?.1;
    }
    data.is_empty().then_some(())
}

/// What the host's codec configuration means: latency, PHY, codec, length and configuration.
fn codec(source: bool, p: &[u8]) -> Result<(Setting, Channels), (u8, u8)> {
    if p[2..7] != [LC3, 0, 0, 0, 0] {
        return Err((0x09, 1));
    }
    let (mut hz, mut ten, mut location, mut octets, mut frames) = (0, false, 0, 0, 1);
    for (ty, v) in ltv(&p[8..]) {
        match (ty, v) {
            (1, &[c]) => hz = Setting::rate(c),
            (2, &[d]) => ten = d == 1,
            (3, &[a, b, c, d]) => location = u32::from_le_bytes([a, b, c, d]),
            (4, &[a, b]) => octets = u16::from_le_bytes([a, b]),
            (5, &[f]) => frames = f,
            _ => {}
        }
    }
    let channels = match location & 3 {
        // One channel, wherever the device is.
        0 => Channels::Mono,
        1 => Channels::Left,
        2 => Channels::Right,
        _ => Channels::Stereo,
    };
    let most = if source { (32_000, 80) } else { (48_000, 120) };
    let fits = ten
        && frames == 1
        && hz != 0
        && hz <= most.0
        && (40..=most.1).contains(&octets)
        && (!source || channels != Channels::Stereo)
        && location & !3 == 0;
    if fits { Ok((Setting { hz, octets }, channels)) } else { Err((0x07, 2)) }
}

/// The volume a host sets for its own sound (VCS 1.0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Volume {
    pub level: u8,
    pub muted: bool,
    counter: u8,
}

/// VCS's own errors.
const INVALID_COUNTER: u8 = 0x80;
const NOT_SUPPORTED: u8 = 0x81;
const STEP: u8 = 16;

impl Default for Volume {
    fn default() -> Self {
        Self::FULL
    }
}

impl Volume {
    pub const FULL: Volume = Volume { level: 255, muted: false, counter: 0 };
    /// Volume Flags: the volume is not one the host set before.
    pub const FLAGS: u8 = 0;

    pub const fn value(&self) -> [u8; 3] {
        [self.level, self.muted as u8, self.counter]
    }

    pub fn percent(&self) -> u8 {
        ((self.level as u16 * 100 + 127) / 255) as u8
    }

    /// A write to the volume's control point: whether it changed, or the error for the host.
    pub fn write(&mut self, data: &[u8]) -> Result<bool, u8> {
        let (&op, rest) = data.split_first().ok_or(0x0D)?;
        if op > 6 {
            return Err(NOT_SUPPORTED);
        }
        let (counter, level) = match (op, rest) {
            (4, &[c, l]) => (c, l),
            (0..=3 | 5 | 6, &[c]) => (c, self.level),
            // Invalid Attribute Value Length.
            _ => return Err(0x0D),
        };
        if counter != self.counter {
            return Err(INVALID_COUNTER);
        }
        let before = (self.level, self.muted);
        match op {
            0 | 2 => self.level = level.saturating_sub(STEP),
            1 | 3 => self.level = level.saturating_add(STEP),
            _ => self.level = level,
        }
        match op {
            2 | 3 | 5 => self.muted = false,
            6 => self.muted = true,
            _ => {}
        }
        let changed = before != (self.level, self.muted);
        self.counter = self.counter.wrapping_add(changed as u8);
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ascs::{self, Qos};
    use crate::pacs::Records;

    const BOTH: Offer = Offer { sound: true, microphone: true };
    const MUSIC: Setting = Setting { hz: 48_000, octets: 100 };
    const SPEECH: Setting = Setting { hz: 16_000, octets: 40 };

    fn server() -> Server {
        let mut s = Server::new();
        s.offer(BOTH);
        s
    }

    fn qos(cis: u8, sdu: u16) -> Qos {
        Qos { cig: 1, cis, framed: false, phy: 2, sdu, retransmissions: 5, latency: 20, delay: 40_000 }
    }

    /// One endpoint's operation: its code and reason.
    fn ask(s: &mut Server, m: &[u8]) -> (u8, u8) {
        let a = s.write(m);
        assert_eq!((a[0], a[1], a[2], a.len()), (m[0], 1, m[2], 5));
        (a[3], a[4])
    }

    fn states(s: &Server) -> [u8; 3] {
        core::array::from_fn(|i| s.value(i)[1])
    }

    fn changes(s: &mut Server) -> std::vec::Vec<usize> {
        core::iter::from_fn(|| s.take_changed()).collect()
    }

    /// Both ways on stream 0, up to where they stream.
    fn streaming() -> Server {
        let mut s = server();
        assert_eq!(ask(&mut s, &ascs::config_codec(1, MUSIC, 3, true)), (0, 0));
        assert_eq!(ask(&mut s, &ascs::config_codec(3, SPEECH, 1, true)), (0, 0));
        assert_eq!(ask(&mut s, &ascs::config_qos(1, &qos(0, 200))), (0, 0));
        assert_eq!(ask(&mut s, &ascs::config_qos(3, &qos(0, 40))), (0, 0));
        assert_eq!(ask(&mut s, &ascs::enable(1, context::CONVERSATIONAL)), (0, 0));
        assert_eq!(ask(&mut s, &ascs::enable(3, context::CONVERSATIONAL)), (0, 0));
        assert_eq!(states(&s), [3, 0, 3]);
        assert_eq!(ask(&mut s, &ascs::receiver_ready(3)), (4, 0), "no stream yet");
        assert!(s.requested(1, 0, 0x60) && !s.requested(1, 1, 0x61) && !s.requested(1, 0, 0x62));
        assert_eq!(s.poll(0), None);
        s.connected(0x60, true);
        assert_eq!(s.hearing(), None);
        assert_eq!(s.poll(0), Some(Do::Attach { handle: 0x60, to_host: false }));
        s.attached(0x60, false, true);
        assert_eq!(s.poll(0), Some(Do::Attach { handle: 0x60, to_host: true }));
        s.attached(0x60, true, true);
        assert_eq!(s.poll(0), None);
        assert_eq!(states(&s), [4, 0, 3], "the host says when it hears the microphone");
        assert_eq!(ask(&mut s, &ascs::receiver_ready(3)), (0, 0));
        assert_eq!(changes(&mut s), [0, 2]);
        s
    }

    #[test]
    fn records_say_what_the_codec_takes() {
        let mut r = Records::default();
        r.add(&SINK_PAC);
        for (hz, octets) in [(48_000, 120), (48_000, 100), (32_000, 80), (24_000, 60), (16_000, 40)] {
            assert!(r.takes(Setting { hz, octets }, 1) && r.takes(Setting { hz, octets }, 2), "{hz}");
        }
        let mut r = Records::default();
        r.add(&SOURCE_PAC);
        assert!(r.takes(SPEECH, 1) && !r.takes(SPEECH, 2) && !r.takes(MUSIC, 1));
    }

    #[test]
    fn both_ways_and_back() {
        let mut s = streaming();
        let h = s.hearing().unwrap();
        assert_eq!((&h.streams[..], h.setting), (&[(0x60, Channels::Stereo)][..], MUSIC));
        assert_eq!(h.microphone, Some((0x60, SPEECH)));
        assert_eq!(s.value(0)[..], [1, 4, 1, 0, 4, 3, 2, 2, 0]);
        // The host stops: the microphone in two steps.
        assert_eq!(ask(&mut s, &[DISABLE, 1, 1]), (0, 0));
        assert_eq!(ask(&mut s, &[DISABLE, 1, 3]), (0, 0));
        assert_eq!(states(&s), [2, 0, 5]);
        assert_eq!(ask(&mut s, &[RECEIVER_STOP, 1, 3]), (0, 0));
        assert_eq!((states(&s), s.hearing()), ([2, 0, 2], None));
        // Enabled anew on the stream that is still there.
        assert_eq!(ask(&mut s, &ascs::enable(1, context::MEDIA)), (0, 0));
        assert_eq!(s.poll(0), None);
        assert_eq!(states(&s), [4, 0, 2]);
        // It breaks off.
        s.disconnected(0x60);
        assert_eq!((states(&s), s.busy()), ([2, 0, 2], false));
    }

    #[test]
    fn a_released_stream_is_taken_down_by_the_host_or_the_kvm() {
        for host in [true, false] {
            let mut s = streaming();
            assert_eq!(ask(&mut s, &ascs::release(1)), (0, 0));
            assert_eq!(s.poll(0), None);
            assert_eq!(s.poll(10_000), None, "the microphone is still on it");
            assert_eq!(ask(&mut s, &ascs::release(3)), (0, 0));
            assert_eq!(changes(&mut s), [0, 2]);
            assert_eq!(s.poll(10_000), None);
            if !host {
                assert_eq!(s.poll(10_499), None);
                assert_eq!(s.poll(10_500), Some(Do::Disconnect(0x60)));
                assert_eq!(s.poll(10_501), None);
            }
            assert_eq!(states(&s), [6, 0, 6]);
            s.disconnected(0x60);
            assert_eq!(s.poll(10_502), None);
            assert_eq!((states(&s), changes(&mut s)), ([0, 0, 0], vec![0, 2]));
        }
    }

    #[test]
    fn another_host_takes_over() {
        let mut s = streaming();
        s.give_way();
        assert_eq!((states(&s), s.hearing()), ([6, 0, 6], None));
        assert_eq!(s.poll(0), Some(Do::Disconnect(0x60)));
        s.disconnected(0x60);
        assert_eq!(s.poll(0), None);
        assert_eq!((states(&s), s.busy()), ([0, 0, 0], false));
    }

    #[test]
    fn the_settings_say_what_there_is() {
        let mut s = streaming();
        s.offer(Offer { sound: true, microphone: false });
        assert_eq!(states(&s), [4, 0, 6]);
        assert_eq!(s.hearing().unwrap().microphone, None);
        let mut s = Server::new();
        ask(&mut s, &ascs::config_codec(1, MUSIC, 1, false));
        ask(&mut s, &ascs::config_qos(1, &qos(0, 100)));
        assert_eq!(ask(&mut s, &ascs::enable(1, context::MEDIA)), (0x0B, 2));
        assert_eq!((Offer::default().contexts(), BOTH.contexts()), ([0; 4], [0xFF, 0x0F, 0x6B, 0]));
        assert_eq!(BOTH.announcements(true), ([0x4E, 0x18, 1, 0xFF, 0x0F, 0x6B, 0, 0], [0x53, 0x18, 1]));
    }

    #[test]
    fn refuses_what_does_not_fit() {
        let mut s = server();
        let config = |s: &mut Server, id, hz, octets, location| {
            ask(s, &ascs::config_codec(id, Setting { hz, octets }, location, false))
        };
        assert_eq!(config(&mut s, 4, 48_000, 100, 1), (3, 0));
        assert_eq!(config(&mut s, 1, 48_000, 155, 1), (7, 2));
        assert_eq!(config(&mut s, 3, 48_000, 80, 1), (7, 2));
        assert_eq!(config(&mut s, 3, 16_000, 40, 3), (7, 2));
        let mut other = ascs::config_codec(1, MUSIC, 1, false);
        other[5] = 0xFF;
        assert_eq!(ask(&mut s, &other), (9, 1));
        assert_eq!(ask(&mut s, &ascs::config_qos(1, &qos(0, 100))), (4, 0));
        assert_eq!(config(&mut s, 1, 48_000, 100, 1), (0, 0));
        assert_eq!(config(&mut s, 2, 48_000, 100, 2), (0, 0));
        assert_eq!(ask(&mut s, &ascs::config_qos(1, &qos(0, 200))), (9, 6));
        assert_eq!(ask(&mut s, &ascs::config_qos(1, &Qos { delay: 50_000, ..qos(0, 100) })), (9, 9));
        assert_eq!(ask(&mut s, &ascs::config_qos(1, &qos(0, 100))), (0, 0));
        assert_eq!(ask(&mut s, &ascs::config_qos(2, &qos(0, 100))), (9, 0x0A));
        assert_eq!(ask(&mut s, &ascs::receiver_ready(1)), (5, 0));
        assert_eq!(ask(&mut s, &[DISABLE, 1, 1]), (4, 0));
    }

    #[test]
    fn several_endpoints_in_one_message() {
        let mut s = server();
        let (a, b) = (ascs::config_codec(1, MUSIC, 1, false), ascs::config_codec(2, MUSIC, 2, false));
        let both: std::vec::Vec<u8> = [&[1, 2], &a[2..], &b[2..]].concat();
        assert_eq!(s.write(&both)[..], [1, 2, 1, 0, 0, 2, 0, 0]);
        assert_eq!(states(&s), [1, 1, 0]);
        // Cut off, with too much, of nothing, unknown: nothing of it is done.
        for n in 2..both.len() {
            let mut s = server();
            assert_eq!(s.write(&both[..n])[..], [1, 0xFF, 0, 2, 0], "{n}");
            assert_eq!(states(&s), [0; 3]);
        }
        assert_eq!(s.write(&[8, 1, 1, 9])[..], [8, 0xFF, 0, 2, 0]);
        assert_eq!(s.write(&[8, 0])[..], [8, 0xFF, 0, 2, 0]);
        assert_eq!(s.write(&[9, 1, 1])[..], [9, 0xFF, 0, 1, 0]);
        assert_eq!(s.write(&[])[..], [0, 0xFF, 0, 1, 0]);
        assert_eq!(states(&s), [1, 1, 0]);
    }

    /// Whatever a host writes, the KVM stays up, and its values fit.
    #[test]
    fn takes_anything() {
        let mut seed = 0x1234_5678_9ABC_DEF1u64;
        let mut next = move |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let mut s = server();
        let good = [
            ascs::config_codec(1, MUSIC, 1, false),
            ascs::config_codec(3, SPEECH, 0, false),
            ascs::config_qos(1, &qos(0, 100)),
            ascs::config_qos(3, &qos(0, 40)),
            ascs::enable(1, 4),
            ascs::enable(3, 2),
            ascs::receiver_ready(3),
            ascs::release(1),
            ascs::release(3),
        ];
        let mut streamed = 0;
        for now in 0..200_000 {
            let mut m = good[next(good.len() as u64) as usize].clone();
            if next(4) == 0 {
                let i = next(m.len() as u64) as usize;
                m[i] = next(256) as u8;
            }
            assert!(s.write(&m).len() >= 5);
            match next(6) {
                0 => {
                    s.requested(1, 0, 0x60);
                }
                1 => s.connected(0x60, next(8) != 0),
                2 if next(8) == 0 => s.disconnected(0x60),
                3 if next(8) == 0 => s.give_way(),
                _ => {}
            }
            while let Some(d) = s.poll(now) {
                match d {
                    Do::Attach { handle, to_host } => s.attached(handle, to_host, next(10) != 0),
                    Do::Disconnect(h) => s.disconnected(h),
                }
            }
            streamed += s.hearing().is_some() as u32;
            while let Some(i) = s.take_changed() {
                assert_eq!(s.value(i)[0], i as u8 + 1);
            }
        }
        assert!(streamed > 1000, "{streamed}");
    }

    #[test]
    fn volume() {
        let mut v = Volume::FULL;
        assert_eq!((v.value(), v.percent()), ([255, 0, 0], 100));
        assert_eq!(v.write(&[4, 0, 128]), Ok(true));
        assert_eq!((v.value(), v.percent()), ([128, 0, 1], 50));
        assert_eq!(v.write(&[4, 0, 9]), Err(0x80));
        assert_eq!(v.write(&[4, 1, 128]), Ok(false));
        assert_eq!((v.write(&[6, 1]), v.value()), (Ok(true), [128, 1, 2]));
        assert_eq!((v.write(&[3, 2]), v.value()), (Ok(true), [144, 0, 3]));
        assert_eq!((v.write(&[0, 3]), v.value()), (Ok(true), [128, 0, 4]));
        assert_eq!(
            [v.write(&[7, 4]), v.write(&[4, 4]), v.write(&[]), v.write(&[6, 4, 1])],
            [Err(0x81), Err(0x0D), Err(0x0D), Err(0x0D)]
        );
    }
}
