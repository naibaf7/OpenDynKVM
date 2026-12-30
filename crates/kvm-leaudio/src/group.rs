//! The streams to a headset, or to a pair of earbuds, from the first message to the last: a state machine that says what
//! to do ([`Group::poll`]) and is told what came of it. It knows no radio and no time but what it is given.
//!
//! The way there (BAP 5.6): configure each endpoint's codec, set up the group of streams in the controller, configure
//! the endpoints' QoS, enable them, connect the streams, attach their data, start. There is one way back, whatever
//! changes (the microphone, an earbud that comes or goes) and whatever fails: release the endpoints, disconnect the
//! streams, remove the group. What failed is tried again, less and less often.

use heapless::Vec;

use crate::ascs::{self, Message, Preference, Qos, State};
use crate::pacs::{self, Records, Setting, context};

/// Devices in the group: a headset, or two earbuds.
pub const MEMBERS: usize = 2;
/// Streams, as many as the controller has.
pub const STREAMS: usize = 2;
/// No handle is this one.
const NONE: u16 = 0xFFFF;
/// The group's number in the controller.
pub const GROUP: u8 = 1;

/// How long a step may take.
const STEP_MS: u64 = 5_000;
/// How long an earbud plays nothing while the other one of its set may still come.
const SETTLE_MS: u64 = 3_000;
/// Between a failure and the next try, doubling up to `BACKOFF_MAX_MS`.
const BACKOFF_MS: u64 = 2_000;
const BACKOFF_MAX_MS: u64 = 30_000;
/// Streams that held this long end a row of failures.
const HELD_MS: u64 = 10_000;

/// What the KVM offers, best first: BAP's settings 48_2, 32_2, 24_2 and 16_2 for low latency, with their retransmissions
/// and latency (ms).
const SETTINGS: [(Setting, u8, u16); 4] = [
    (Setting { hz: 48_000, octets: 100 }, 5, 20),
    (Setting { hz: 32_000, octets: 80 }, 2, 10),
    (Setting { hz: 24_000, octets: 60 }, 2, 10),
    (Setting { hz: 16_000, octets: 40 }, 2, 10),
];
/// The microphone's, at the rate of the KVM's microphone path, and always supported (BAP 3.5.1). The mix starts at
/// 32 kHz next to it: both directions share the air.
const SPEECH: usize = 3;
const WITH_MICROPHONE: usize = 1;

/// What a device can do in one direction.
#[derive(Clone, Debug, Default)]
pub struct Side {
    pub records: Records,
    pub locations: u32,
    /// The numbers of its endpoints.
    pub endpoints: Vec<u8, 2>,
}

/// A device of the group, as read from its services.
#[derive(Clone, Debug, Default)]
pub struct Member {
    /// Its connection's handle.
    pub link: u16,
    pub plays: Side,
    pub records: Side,
    /// (playing, recording).
    pub contexts: (u16, u16),
    /// How many devices its set has; 1 without a set.
    pub set_size: u8,
}

impl Member {
    fn context(&self, plays: bool, microphone: bool) -> Option<u16> {
        let available = if plays { self.contexts.0 } else { self.contexts.1 };
        let first = if microphone { context::CONVERSATIONAL } else { context::MEDIA };
        [first, context::MEDIA, context::UNSPECIFIED].into_iter().find(|c| available & c != 0)
    }

    fn has_microphone(&self) -> bool {
        !self.records.endpoints.is_empty()
            && self.records.records.takes(SETTINGS[SPEECH].0, 1)
            && self.context(false, true).is_some()
    }
}

/// What of the mix a stream carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channels {
    Left,
    Right,
    /// Both, left first.
    Stereo,
    /// Both mixed into one.
    Mono,
}

impl Channels {
    pub const fn count(self) -> u8 {
        match self {
            Channels::Stereo => 2,
            _ => 1,
        }
    }
}

/// A stream's parameters, for the controller. `out` is to the device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stream {
    pub cis: u8,
    pub sdu_out: u16,
    pub sdu_in: u16,
    pub retransmissions_out: u8,
    pub retransmissions_in: u8,
}

/// The group's parameters, for the controller; an SDU every [`ascs::INTERVAL`] both ways.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameters {
    pub framed: bool,
    /// As in HCI: bit 0: 1M, bit 1: 2M.
    pub phy: u8,
    pub latency_out: u16,
    pub latency_in: u16,
    pub streams: Vec<Stream, STREAMS>,
}

/// What is to be done next.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Do {
    /// Write to member `0`'s control point; a failure goes to [`Group::write_failed`].
    Write(usize, Message),
    /// Make the group; [`Group::made`].
    Make(Parameters),
    /// Connect the streams (their handle, their device's connection); [`Group::connecting`].
    Connect(Vec<(u16, u16), STREAMS>),
    /// Attach the host's data to a stream, the way to the device or from it; [`Group::attached`].
    Attach {
        handle: u16,
        out: bool,
    },
    Disconnect(u16),
    /// Remove the group; [`Group::removed`].
    Remove,
}

/// Why the streams stopped by themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// The device refused an operation on an endpoint.
    Refused { operation: u8, endpoint: u8, code: u8, reason: u8 },
    /// The controller refused.
    Controller(Step),
    /// Writing to the device failed.
    Write,
    /// A step took too long.
    Late(Step),
    /// A stream broke off, or the device left it.
    Lost,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Idle,
    Codec,
    Make,
    Qos,
    Enable,
    Connect,
    Attach,
    Start,
    Streaming,
    Stopping,
    Removing,
}

/// What is streaming.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Playing {
    /// The codec setting of each channel to the devices.
    pub setting: Setting,
    pub streams: Vec<(u16, Channels), STREAMS>,
    /// The stream the microphone comes on: [`Playing::MICROPHONE`], one channel.
    pub microphone: Option<u16>,
}

impl Playing {
    pub const MICROPHONE: Setting = SETTINGS[SPEECH].0;
}

/// An endpoint as its device last notified it.
#[derive(Clone, Copy, Debug)]
struct Endpoint {
    id: u8,
    state: State,
    want: Preference,
    /// Notified since the last thing asked of it.
    fresh: bool,
    release: Release,
}

/// Where an endpoint is on its way back. What it notified before may still come after it was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Release {
    Done,
    Asked,
    Releasing,
}

struct Present {
    member: Member,
    endpoints: Vec<Endpoint, 4>,
    since: u64,
}

/// An endpoint in use.
#[derive(Clone, Copy)]
struct Leg {
    member: usize,
    id: u8,
    plays: bool,
    cis: usize,
    channels: Channels,
    location: u32,
    /// This step's message to it went.
    asked: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Link {
    Down,
    Asked,
    Up,
}

/// A stream of the group.
#[derive(Clone, Copy)]
struct Cis {
    member: usize,
    handle: u16,
    link: Link,
    /// Its disconnection was asked for.
    leaving: bool,
}

/// What the streams are for: what is wanted, and who is there. They start anew when it changes.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Shape {
    sound: bool,
    microphone: bool,
    members: u8,
}

pub struct Group {
    members: [Option<Present>; MEMBERS],
    sound: bool,
    microphone: bool,
    step: Step,
    /// When the step is late.
    deadline: u64,
    now: u64,
    /// Not before then.
    wait: u64,
    failures: u8,
    /// Settings left out because they were refused.
    skip: usize,
    fault: Option<Fault>,
    shape: Shape,
    setting: usize,
    legs: Vec<Leg, 4>,
    streams: Vec<Cis, STREAMS>,
    /// The controller has the group.
    exists: bool,
    /// The step's own command went.
    asked: bool,
}

impl Default for Group {
    fn default() -> Self {
        Self::new()
    }
}

impl Group {
    pub const fn new() -> Self {
        Group {
            members: [const { None }; MEMBERS],
            sound: false,
            microphone: false,
            step: Step::Idle,
            deadline: 0,
            now: 0,
            wait: 0,
            failures: 0,
            skip: 0,
            fault: None,
            shape: Shape { sound: false, microphone: false, members: 0 },
            setting: 0,
            legs: Vec::new(),
            streams: Vec::new(),
            exists: false,
            asked: false,
        }
    }

    // What is wanted, and who is there.

    /// Something is to be heard; somebody wants the microphone.
    pub fn want(&mut self, sound: bool, microphone: bool) {
        (self.sound, self.microphone) = (sound, microphone);
    }

    /// Device `m` is ready. Its endpoints' values follow ([`Group::endpoint`]).
    pub fn join(&mut self, m: usize, member: Member) {
        self.members[m] = Some(Present { member, endpoints: Vec::new(), since: self.now });
        self.start_over();
    }

    /// Device `m`'s connection ended.
    pub fn leave(&mut self, m: usize) {
        if self.members[m].take().is_some() {
            self.start_over();
        }
    }

    /// Another device, another chance.
    fn start_over(&mut self) {
        (self.failures, self.skip) = (0, 0);
        self.wait = self.wait.min(self.now);
    }

    pub fn present(&self, m: usize) -> bool {
        self.members[m].is_some()
    }

    /// One of the devices has a microphone the KVM can use.
    pub fn has_microphone(&self) -> bool {
        self.members.iter().flatten().any(|p| p.member.has_microphone())
    }

    // What the devices say.

    /// Device `m`'s available contexts changed.
    pub fn contexts(&mut self, m: usize, value: &[u8]) {
        if let (Some(p), Some(c)) = (&mut self.members[m], pacs::contexts(value)) {
            p.member.contexts = c;
        }
    }

    /// The value of one of device `m`'s endpoints, read or notified.
    pub fn endpoint(&mut self, m: usize, value: &[u8]) {
        let (Some(p), Some((id, state, want))) = (&mut self.members[m], ascs::status(value)) else { return };
        let e = match p.endpoints.iter_mut().position(|e| e.id == id) {
            Some(i) => &mut p.endpoints[i],
            None => {
                if p.endpoints
                    .push(Endpoint { id, state, want: Preference::default(), fresh: true, release: Release::Done })
                    .is_err()
                {
                    return;
                }
                p.endpoints.last_mut().expect("just added")
            }
        };
        (e.state, e.fresh) = (state, true);
        e.release = match (e.release, state) {
            (Release::Asked, State::Releasing) => Release::Releasing,
            (Release::Releasing, State::CodecConfigured) | (_, State::Idle) => Release::Done,
            (r, _) => r,
        };
        if let Some(w) = want {
            e.want = w;
        }
    }

    /// Device `m`'s control point answered.
    pub fn answered(&mut self, _m: usize, value: &[u8]) {
        if let Some((operation, Some((endpoint, code, reason)))) = ascs::answer(value) {
            // Whatever is refused on the way back is over anyway.
            if !matches!(self.step, Step::Idle | Step::Stopping | Step::Removing) {
                self.refused(Fault::Refused { operation, endpoint, code, reason });
            }
        }
    }

    // What came of what was to be done.

    pub fn write_failed(&mut self, m: usize) {
        if self.present(m) && !matches!(self.step, Step::Idle | Step::Stopping | Step::Removing) {
            self.fail(Fault::Write);
        }
    }

    /// The group's streams have these handles; None: the controller refused.
    pub fn made(&mut self, handles: Option<&[u16]>) {
        // Refused, it may be there from before: it is removed all the same.
        self.exists = true;
        match handles {
            Some(h) if h.len() == self.streams.len() => {
                for (s, h) in self.streams.iter_mut().zip(h) {
                    s.handle = *h;
                }
                if self.step == Step::Make {
                    self.enter(Step::Qos);
                }
            }
            _ => {
                if self.step == Step::Make {
                    self.refused(Fault::Controller(Step::Make));
                }
            }
        }
    }

    /// The controller connects the streams, or refused to.
    pub fn connecting(&mut self, ok: bool) {
        if !ok {
            for s in &mut self.streams {
                s.link = Link::Down;
            }
            if self.step == Step::Connect {
                self.fail(Fault::Controller(Step::Connect));
            }
        }
    }

    /// Stream `handle` is connected, or couldn't be. Not one of the group's: false.
    pub fn connected(&mut self, handle: u16, ok: bool) -> bool {
        let Some(s) = self.stream(handle) else { return false };
        (s.link, s.leaving) = (if ok { Link::Up } else { Link::Down }, false);
        if !ok && self.step == Step::Connect {
            self.fail(Fault::Lost);
        }
        true
    }

    /// Stream `handle` ended. Not one of the group's: false.
    pub fn disconnected(&mut self, handle: u16) -> bool {
        let Some(s) = self.stream(handle) else { return false };
        s.link = Link::Down;
        if !matches!(self.step, Step::Idle | Step::Stopping | Step::Removing) {
            self.fail(Fault::Lost);
        }
        true
    }

    pub fn attached(&mut self, ok: bool) {
        if !ok && self.step == Step::Attach {
            self.fail(Fault::Controller(Step::Attach));
        }
    }

    /// The group is gone, or the controller doesn't know it.
    pub fn removed(&mut self) {
        self.exists = false;
    }

    // What they show.

    pub fn step(&self) -> Step {
        self.step
    }

    /// Why the streams stopped, once each.
    pub fn take_fault(&mut self) -> Option<Fault> {
        self.fault.take()
    }

    pub fn playing(&self) -> Option<Playing> {
        if self.step != Step::Streaming {
            return None;
        }
        let handle = |l: &Leg| self.streams[l.cis].handle;
        Some(Playing {
            setting: SETTINGS[self.setting].0,
            streams: self.legs.iter().filter(|l| l.plays).map(|l| (handle(l), l.channels)).collect(),
            microphone: self.legs.iter().find(|l| !l.plays).map(handle),
        })
    }

    // The steps.

    /// What is to be done now, one thing at a time. To be called again after each, after each thing it is told, and a
    /// few times a second. `now`: in ms, from any start.
    pub fn poll(&mut self, now: u64) -> Option<Do> {
        self.now = now;
        // Each turn goes on by at least a step: no more turns than there are steps.
        for _ in 0..12 {
            let before = self.step;
            let next = self.turn();
            if next.is_some() || self.step == before {
                return next;
            }
        }
        None
    }

    fn turn(&mut self) -> Option<Do> {
        let active = !matches!(self.step, Step::Idle | Step::Stopping | Step::Removing);
        if active && self.wanted() != self.shape {
            self.enter(Step::Stopping);
        } else if active && self.step != Step::Streaming && self.now >= self.deadline {
            self.fail(Fault::Late(self.step));
        } else if active && self.left() {
            self.fail(Fault::Lost);
        }
        match self.step {
            Step::Idle => self.start(),
            Step::Codec => {
                let setting = SETTINGS[self.setting].0;
                let low = self.shape.microphone;
                self.ask(State::CodecConfigured, Step::Make, |l| {
                    let s = if l.plays { setting } else { SETTINGS[SPEECH].0 };
                    Some(ascs::config_codec(l.id, s, l.location, low))
                })
            }
            Step::Make => (!core::mem::replace(&mut self.asked, true)).then(|| Do::Make(self.parameters())),
            Step::Qos => {
                let all: Vec<Qos, 4> = self.legs.iter().map(|l| self.qos(l)).collect();
                let mut all = all.into_iter();
                // `ask` asks the legs in their order, each once: those asked are past.
                for _ in self.legs.iter().filter(|l| l.asked) {
                    all.next();
                }
                self.ask(State::QosConfigured, Step::Enable, |l| all.next().map(|q| ascs::config_qos(l.id, &q)))
            }
            Step::Enable => {
                let contexts: Vec<u16, 4> = self
                    .legs
                    .iter()
                    .map(|l| {
                        let p = self.members[l.member].as_ref();
                        p.and_then(|p| p.member.context(l.plays, self.shape.microphone)).unwrap_or(context::UNSPECIFIED)
                    })
                    .collect();
                let mut contexts = contexts.into_iter().skip(self.legs.iter().filter(|l| l.asked).count());
                self.ask(State::Enabling, Step::Connect, |l| contexts.next().map(|c| ascs::enable(l.id, c)))
            }
            Step::Connect => {
                if !core::mem::replace(&mut self.asked, true) {
                    let mut pairs = Vec::new();
                    for s in &mut self.streams {
                        s.link = Link::Asked;
                        if let Some(p) = &self.members[s.member] {
                            let _ = pairs.push((s.handle, p.member.link));
                        }
                    }
                    return Some(Do::Connect(pairs));
                }
                if self.streams.iter().all(|s| s.link == Link::Up) {
                    self.enter(Step::Attach);
                }
                None
            }
            Step::Attach => {
                let Some(l) = self.legs.iter_mut().find(|l| !l.asked) else {
                    self.enter(Step::Start);
                    return None;
                };
                l.asked = true;
                Some(Do::Attach { handle: self.streams[l.cis].handle, out: l.plays })
            }
            // A device starts what it plays by itself; what it records waits for the KVM.
            Step::Start => {
                self.ask(State::Streaming, Step::Streaming, |l| (!l.plays).then(|| ascs::receiver_ready(l.id)))
            }
            Step::Streaming => {
                if self.now >= self.deadline {
                    self.failures = 0;
                }
                None
            }
            Step::Stopping => self.stop(),
            Step::Removing => {
                if self.exists && !core::mem::replace(&mut self.asked, true) {
                    return Some(Do::Remove);
                }
                self.legs.clear();
                self.streams.clear();
                self.step = Step::Idle;
                None
            }
        }
    }

    fn enter(&mut self, step: Step) {
        self.step = step;
        self.deadline = self.now + if step == Step::Streaming { HELD_MS } else { STEP_MS };
        self.asked = false;
        for l in &mut self.legs {
            l.asked = false;
        }
    }

    fn fail(&mut self, fault: Fault) {
        self.fault = Some(fault);
        self.wait = self.now + (BACKOFF_MS << self.failures.min(4)).min(BACKOFF_MAX_MS);
        self.failures = self.failures.saturating_add(1);
        self.enter(Step::Stopping);
    }

    /// As [`Group::fail`], and the next try is with a lesser setting, while there is one.
    fn refused(&mut self, fault: Fault) {
        self.fail(fault);
        self.skip = if self.setting + 1 < SETTINGS.len() { self.setting + 1 } else { 0 };
    }

    fn stream(&mut self, handle: u16) -> Option<&mut Cis> {
        self.streams.iter_mut().find(|s| s.handle == handle)
    }

    fn state(&self, l: &Leg) -> Option<&Endpoint> {
        self.members[l.member].as_ref()?.endpoints.iter().find(|e| e.id == l.id)
    }

    fn wanted(&self) -> Shape {
        let microphone = self.microphone && self.has_microphone();
        let mut members = 0;
        for (m, p) in self.members.iter().enumerate() {
            members |= (p.is_some() as u8) << m;
        }
        Shape { sound: self.sound || microphone, microphone, members }
    }

    /// An endpoint in use went a way of its own.
    fn left(&self) -> bool {
        self.legs.iter().any(|l| {
            self.state(l).is_none_or(|e| {
                e.fresh
                    && match e.state {
                        State::Idle | State::Disabling | State::Releasing => self.step != Step::Codec || l.asked,
                        _ => self.step == Step::Streaming && e.state != State::Streaming,
                    }
            })
        })
    }

    /// Asks each endpoint in use for this step, and goes on to `next` once all are in `state`.
    fn ask(&mut self, state: State, next: Step, mut message: impl FnMut(&Leg) -> Option<Message>) -> Option<Do> {
        for i in 0..self.legs.len() {
            let l = self.legs[i];
            if l.asked {
                continue;
            }
            self.legs[i].asked = true;
            if let Some(m) = message(&l) {
                let p = self.members[l.member].as_mut()?;
                if let Some(e) = p.endpoints.iter_mut().find(|e| e.id == l.id) {
                    e.fresh = false;
                }
                return Some(Do::Write(l.member, m));
            }
        }
        // An endpoint may already be a state further.
        let there =
            |e: &Endpoint| e.fresh && (e.state == state || state == State::Enabling && e.state == State::Streaming);
        if self.legs.iter().all(|l| self.state(l).is_some_and(there)) {
            self.enter(next);
        }
        None
    }

    /// Nothing is streaming: starts, if there is something for somebody.
    fn start(&mut self) -> Option<Do> {
        let shape = self.wanted();
        if !shape.sound || self.now < self.wait {
            return None;
        }
        // Endpoints still in use, from before the KVM restarted: they are let go first.
        for (m, p) in self.members.iter_mut().enumerate() {
            let Some(p) = p else { continue };
            for e in &mut p.endpoints {
                if e.release != Release::Done {
                    if self.now < self.deadline {
                        return None;
                    }
                    e.release = Release::Done;
                }
                if matches!(e.state, State::Enabling | State::Streaming | State::Disabling) {
                    e.release = Release::Asked;
                    self.deadline = self.now + STEP_MS;
                    return Some(Do::Write(m, ascs::release(e.id)));
                }
            }
        }
        // A lone earbud gives the other one a moment.
        let mut there = self.members.iter().flatten();
        if let (Some(one), None) = (there.next(), there.next())
            && one.member.set_size > 1
            && self.now < one.since + SETTLE_MS
        {
            return None;
        }
        let first = if shape.microphone { WITH_MICROPHONE } else { 0 };
        for setting in first.max(self.skip)..SETTINGS.len() {
            if self.plan(setting, shape.microphone) {
                (self.shape, self.setting) = (shape, setting);
                self.enter(Step::Codec);
                return None;
            }
        }
        self.legs.clear();
        self.streams.clear();
        // Nothing fits: everything is looked at again the next time.
        self.skip = 0;
        self.wait = self.now + BACKOFF_MS;
        None
    }

    /// Which endpoints play what with `SETTINGS[setting]`, and which records. False: it doesn't fit.
    fn plan(&mut self, setting: usize, microphone: bool) -> bool {
        self.legs.clear();
        self.streams.clear();
        let s = SETTINGS[setting].0;
        let lone = self.members.iter().flatten().count() == 1;
        // Two earbuds that say they are on the same side, or on none, both play everything.
        let sides =
            |f: fn(u32) -> u32| self.members.iter().flatten().filter(|p| f(p.member.plays.locations) != 0).count();
        let pair = !lone && sides(pacs::left) >= 1 && sides(pacs::right) >= 1;
        for (m, p) in self.members.iter().enumerate() {
            let Some(p) = p else { continue };
            let side = &p.member.plays;
            let known = |id: &u8| p.endpoints.iter().any(|e| e.id == *id);
            let mut free = side.endpoints.iter().copied().filter(known);
            let (Some(id), true) = (free.next(), p.member.context(true, microphone).is_some()) else { return false };
            let (left, right) = (pacs::left(side.locations), pacs::right(side.locations));
            let mono = pacs::lowest(side.locations);
            let mut add = |id, channels: Channels, location, new: bool| {
                if new && self.streams.push(Cis { member: m, handle: NONE, link: Link::Down, leaving: false }).is_err()
                {
                    return false;
                }
                let cis = self.streams.len() - 1;
                self.legs.push(Leg { member: m, id, plays: true, cis, channels, location, asked: false }).is_ok()
            };
            let fits = if left != 0 && right != 0 {
                if side.records.takes(s, 2) {
                    add(id, Channels::Stereo, left | right, true)
                } else if lone && let Some(other) = free.next() {
                    side.records.takes(s, 1)
                        && add(id, Channels::Left, left, true)
                        && add(other, Channels::Right, right, true)
                } else {
                    side.records.takes(s, 1) && add(id, Channels::Mono, mono, true)
                }
            } else {
                let channels = match (pair, left != 0, right != 0) {
                    (true, true, _) => Channels::Left,
                    (true, _, true) => Channels::Right,
                    _ => Channels::Mono,
                };
                side.records.takes(s, 1) && add(id, channels, mono, true)
            };
            if !fits {
                return false;
            }
        }
        if self.legs.is_empty() {
            return false;
        }
        if microphone {
            let with = |(m, p): (usize, &Option<Present>)| {
                let p = p.as_ref()?;
                let id = *p.member.records.endpoints.iter().find(|id| p.endpoints.iter().any(|e| e.id == **id))?;
                p.member.has_microphone().then_some((m, id, pacs::lowest(p.member.records.locations)))
            };
            let Some((member, id, location)) = self.members.iter().enumerate().find_map(with) else { return false };
            // It comes back on its device's stream.
            let Some(cis) = self.streams.iter().position(|s| s.member == member) else { return false };
            let leg = Leg { member, id, plays: false, cis, channels: Channels::Mono, location, asked: false };
            return self.legs.push(leg).is_ok();
        }
        true
    }

    /// The parameters both sides of `l`'s stream get, from what the endpoints want.
    fn qos(&self, l: &Leg) -> Qos {
        let wants = || self.legs.iter().filter(|o| o.plays == l.plays).filter_map(|o| self.state(o)).map(|e| e.want);
        let (setting, retransmissions, latency) = SETTINGS[if l.plays { self.setting } else { SPEECH }];
        // What they play comes out at the same time: a delay all of them can do.
        let least = wants().map(|w| w.delay.0).max().unwrap_or(0);
        let most = wants().map(|w| w.delay.1).filter(|d| *d != 0).min().unwrap_or(least).max(least);
        let liked = wants().map(|w| w.liked).max().unwrap_or(0);
        Qos {
            cig: GROUP,
            cis: l.cis as u8,
            framed: self.framed(),
            phy: self.phy(),
            sdu: setting.octets * l.channels.count() as u16,
            retransmissions,
            // 5 ms is the least HCI takes.
            latency: wants().map(|w| w.latency).filter(|l| *l >= 5).fold(latency, u16::min),
            delay: liked.clamp(least, most),
        }
    }

    fn framed(&self) -> bool {
        self.legs.iter().filter_map(|l| self.state(l)).any(|e| e.want.framed)
    }

    /// 2M if all of them take it: half the time on the air.
    fn phy(&self) -> u8 {
        let all =
            |bit| self.legs.iter().filter_map(|l| self.state(l)).all(|e| e.want.phy == 0 || e.want.phy & bit != 0);
        if all(2) { 2 } else { 1 }
    }

    fn parameters(&self) -> Parameters {
        let mut p = Parameters {
            framed: self.framed(),
            phy: self.phy(),
            latency_out: SETTINGS[self.setting].2,
            latency_in: SETTINGS[SPEECH].2,
            streams: Vec::new(),
        };
        for cis in 0..self.streams.len() {
            let mut s = Stream { cis: cis as u8, sdu_out: 0, sdu_in: 0, retransmissions_out: 0, retransmissions_in: 0 };
            for l in self.legs.iter().filter(|l| l.cis == cis) {
                let q = self.qos(l);
                if l.plays {
                    (s.sdu_out, s.retransmissions_out, p.latency_out) = (q.sdu, q.retransmissions, q.latency);
                } else {
                    (s.sdu_in, s.retransmissions_in, p.latency_in) = (q.sdu, q.retransmissions, q.latency);
                }
            }
            let _ = p.streams.push(s);
        }
        p
    }

    /// On the way back: the endpoints, the streams, then the group.
    fn stop(&mut self) -> Option<Do> {
        for i in 0..self.legs.len() {
            let l = self.legs[i];
            if l.asked {
                continue;
            }
            self.legs[i].asked = true;
            let Some(p) = self.members[l.member].as_mut() else { continue };
            if let Some(e) = p.endpoints.iter_mut().find(|e| e.id == l.id)
                && !matches!(e.state, State::Idle | State::Releasing)
            {
                e.release = Release::Asked;
                return Some(Do::Write(l.member, ascs::release(l.id)));
            }
        }
        if let Some(s) = self.streams.iter_mut().find(|s| s.link != Link::Down && !s.leaving) {
            s.leaving = true;
            return Some(Do::Disconnect(s.handle));
        }
        let let_go = |l: &Leg| self.state(l).is_none_or(|e| e.release == Release::Done && e.state != State::Releasing);
        let down = self.streams.iter().all(|s| s.link == Link::Down);
        if down && self.legs.iter().all(let_go) || self.now >= self.deadline {
            self.enter(Step::Removing);
        }
        None
    }
}
