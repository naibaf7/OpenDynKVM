//! The master's side of a LINK chain, without I/O (link-protocol.md §3–§6, §12).
//!
//! One [`Master`] per chain. Its owner shuttles the 64-byte reports of the chain's first device both ways
//! ([`Master::report_in`], [`Master::report_out`]) and calls [`Master::report_out`] again by [`Master::deadline`].
//! The master walks the chain (`GET_INFO` hop by hop), reads each device's units, polls each device at least every
//! [`POLL_MAX_INTERVAL_MS`] and at once after a `NOTIFY`, acknowledges events, and runs the commands it is given
//! (select a video input, identify, set the indicator). What it learns comes out as [`MasterEvent`]s and in
//! [`Master::devices`].
//!
//! The same code runs on the RP2354B (a box on a middle rear port, through the AT32F405, or on a front port) and in the
//! KVM software (a box on the PC's own USB).

use heapless::{Deque, Vec};

use super::msg::{Event, Msg, Retrain, UnitInfo, VideoState, status_flags};
use super::usb::{self, Answer, Assembler, Notify, REPORT_LEN, Status, Transact, op};
use super::{MAX_HOPS, MAX_PAYLOAD, POLL_MAX_INTERVAL_MS, PROTOCOL_VERSION, Uid, reply_timeout_ms};

/// Devices one chain can hold (hops 0–[`MAX_HOPS`]).
pub const MAX_DEVICES: usize = MAX_HOPS as usize + 1;
/// Units of a device the master keeps (`GET_INFO` lists at most this many).
pub const MAX_UNITS: usize = 8;
/// Failed requests in a row after which a device counts as gone.
const GIVE_UP: u8 = 3;
/// A walk that got no answer tries again this much later.
const WALK_RETRY_MS: u32 = 500;

/// A device on the chain, as far as the master knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Known {
    pub hop: u8,
    pub uid: Uid,
    pub kind: u32,
    pub fw_version: u32,
    pub hw_rev: u8,
    /// `INFO.proto`: a device on another version is listed but never asked anything else.
    pub proto: u8,
    /// Its units as `GET_INFO` lists them (type codes), and what `GET_UNIT` said about each.
    pub unit_types: Vec<u8, MAX_UNITS>,
    pub units: [Option<UnitInfo>; MAX_UNITS],
    /// The first video unit's state, once read.
    pub video: Option<VideoState>,
    /// The number of the next event the master expects (the `POLL`'s `ack`).
    ack: u8,
    last_poll: u32,
    /// It sent a `NOTIFY`, or said `MORE` / `VIDEO_CHANGED`: poll / read it at once.
    poll_now: bool,
    video_stale: bool,
    fails: u8,
}

impl Known {
    pub fn compatible(&self) -> bool {
        self.proto == PROTOCOL_VERSION
    }

    /// All its units are known.
    pub fn ready(&self) -> bool {
        !self.compatible() || self.unit_types.iter().enumerate().all(|(i, _)| self.units[i].is_some())
    }

    /// Its first unit of type `t` (`msg::UnitType` code).
    pub fn unit_of(&self, t: u8) -> Option<u8> {
        self.unit_types.iter().position(|u| *u == t).map(|i| i as u8)
    }

    /// The first video unit and what it is: (unit, inputs, interface code, caps).
    pub fn video_unit(&self) -> Option<(u8, u8, u8, u8)> {
        self.units.iter().enumerate().find_map(|(i, u)| match u {
            Some(UnitInfo::Video { inputs, interface, caps, .. }) => Some((i as u8, *inputs, *interface as u8, *caps)),
            _ => None,
        })
    }

    pub fn indicator_unit(&self) -> Option<u8> {
        self.units.iter().position(|u| matches!(u, Some(UnitInfo::Indicator { .. }))).map(|i| i as u8)
    }
}

/// What the master learned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum MasterEvent {
    /// A device came, went or was read: [`Master::devices`] changed.
    Changed,
    /// A video unit's state changed (a select, or on its own).
    Video { hop: u8 },
    /// An input event of the device at `hop`.
    Input { hop: u8, uid: Uid, event: Event },
}

/// What a request was for, so its answer can be put in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Walk,
    Unit(u8),
    Poll,
    Video,
    Command,
}

#[derive(Debug, Clone, Copy)]
struct Pending {
    id: u8,
    hop: u8,
    purpose: Purpose,
    deadline: u32,
}

/// A request ready to be encoded.
enum Req {
    Msg(Msg<'static>),
    /// `LED_SET` for the first LED: its colour is kept here, as `Msg` only borrows it.
    Led { unit: u8, rgb: [u8; 3] },
}

/// A request the owner asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    Select { hop: u8, unit: u8, input: u8, retrain: Retrain, hpd_low: u8 },
    Identify { hop: u8, seconds: u8 },
    Led { hop: u8, unit: u8, rgb: [u8; 3] },
}

impl Command {
    fn hop(&self) -> u8 {
        match *self {
            Command::Select { hop, .. } | Command::Identify { hop, .. } | Command::Led { hop, .. } => hop,
        }
    }
}

pub struct Master {
    devices: Vec<Known, MAX_DEVICES>,
    /// The next hop to ask `GET_INFO`, and not before when.
    walk: Option<(u8, u32)>,
    pending: Option<Pending>,
    next_id: u8,
    commands: Deque<Command, 8>,
    events: Deque<MasterEvent, 24>,
    out: Deque<[u8; REPORT_LEN], 4>,
    asm: Assembler,
    attached: bool,
}

impl Default for Master {
    fn default() -> Self {
        Self::new()
    }
}

fn after(now: u32, t: u32) -> bool {
    now.wrapping_sub(t) < u32::MAX / 2
}

impl Master {
    pub const fn new() -> Self {
        Self {
            devices: Vec::new(),
            walk: None,
            pending: None,
            next_id: 1,
            commands: Deque::new(),
            events: Deque::new(),
            out: Deque::new(),
            asm: Assembler::new(),
            attached: false,
        }
    }

    /// The chain's first device is there (it enumerated): walk it from hop 0.
    pub fn attach(&mut self, now: u32) {
        self.detach();
        self.attached = true;
        self.walk = Some((0, now));
    }

    /// The first device is gone: forget the chain.
    pub fn detach(&mut self) {
        let had = !self.devices.is_empty();
        self.devices.clear();
        self.walk = None;
        self.pending = None;
        self.commands.clear();
        self.out.clear();
        self.asm = Assembler::new();
        self.attached = false;
        if had {
            self.push_event(MasterEvent::Changed);
        }
    }

    pub fn is_attached(&self) -> bool {
        self.attached
    }

    /// The devices, by hop.
    pub fn devices(&self) -> &[Known] {
        &self.devices
    }

    pub fn event(&mut self) -> Option<MasterEvent> {
        self.events.pop_front()
    }

    /// Selects `input` (`msg::NO_INPUT`: none) on the first video unit of the device at `hop`: `retrain` lets the box
    /// pulse the input's HPD where it needs to (`Retrain::Auto`), otherwise only where it must (`Retrain::Never`), with
    /// its default pulse. False when there is no such device or unit.
    pub fn select(&mut self, hop: u8, input: u8, retrain: bool) -> bool {
        self.select_with(hop, input, if retrain { Retrain::Auto } else { Retrain::Never }, 0)
    }

    /// [`Master::select`] with the policy and the HPD pulse (`hpd_low` in `msg::HPD_LOW_UNIT_MS`, 0: the box's
    /// default) given. A unit that can't pulse gets `Retrain::Never`.
    pub fn select_with(&mut self, hop: u8, input: u8, retrain: Retrain, hpd_low: u8) -> bool {
        let Some((unit, inputs, _, caps)) = self.device(hop).and_then(Known::video_unit) else { return false };
        if input != super::msg::NO_INPUT && input >= inputs {
            return false;
        }
        let retrain = if caps & super::msg::video_caps::RETRAIN != 0 { retrain } else { Retrain::Never };
        // A newer select for the same unit replaces one not sent yet.
        let mut kept: Deque<Command, 8> = Deque::new();
        while let Some(c) = self.commands.pop_front() {
            if !matches!(c, Command::Select { hop: h, unit: u, .. } if h == hop && u == unit) {
                let _ = kept.push_back(c);
            }
        }
        self.commands = kept;
        self.commands.push_back(Command::Select { hop, unit, input, retrain, hpd_low }).is_ok()
    }

    /// The device at `hop` blinks its indicator for `seconds` (0: stops).
    pub fn identify(&mut self, hop: u8, seconds: u8) -> bool {
        self.device(hop).is_some() && self.commands.push_back(Command::Identify { hop, seconds }).is_ok()
    }

    /// Sets the first LED of the device's indicator, if it has one.
    pub fn set_led(&mut self, hop: u8, rgb: [u8; 3]) -> bool {
        let Some(unit) = self.device(hop).and_then(Known::indicator_unit) else { return false };
        self.commands.push_back(Command::Led { hop, unit, rgb }).is_ok()
    }

    fn device(&self, hop: u8) -> Option<&Known> {
        self.devices.iter().find(|d| d.hop == hop)
    }

    fn device_mut(&mut self, hop: u8) -> Option<&mut Known> {
        self.devices.iter_mut().find(|d| d.hop == hop)
    }

    fn push_event(&mut self, e: MasterEvent) {
        if self.events.is_full() {
            self.events.pop_front();
        }
        let _ = self.events.push_back(e);
    }

    /// Forgets the devices from `hop` on and walks the chain again from there.
    fn rewalk(&mut self, hop: u8, now: u32) {
        let before = self.devices.len();
        self.devices.retain(|d| d.hop < hop);
        self.commands = {
            let mut kept: Deque<Command, 8> = Deque::new();
            while let Some(c) = self.commands.pop_front() {
                if c.hop() < hop {
                    let _ = kept.push_back(c);
                }
            }
            kept
        };
        if self.devices.len() != before {
            self.push_event(MasterEvent::Changed);
        }
        if hop <= MAX_HOPS {
            self.walk = Some((hop, now));
        }
    }

    /// When [`Master::report_out`] has something to do next (a reply's time limit, a poll, a walk), if anything.
    pub fn deadline(&self) -> Option<u32> {
        if !self.attached {
            return None;
        }
        if !self.out.is_empty() {
            return Some(0);
        }
        if let Some(p) = self.pending {
            return Some(p.deadline);
        }
        if !self.commands.is_empty()
            || self.devices.iter().any(|d| d.compatible() && (d.poll_now || !d.ready() || d.video_stale && d.video_unit().is_some()))
        {
            return Some(0);
        }
        let poll = self.devices.iter().filter(|d| d.compatible()).map(|d| d.last_poll.wrapping_add(POLL_MAX_INTERVAL_MS));
        let walk = self.walk.map(|(_, t)| t);
        poll.chain(walk).min()
    }

    /// The next report for the chain, if there is one to send now.
    pub fn report_out(&mut self, now: u32) -> Option<[u8; REPORT_LEN]> {
        if let Some(r) = self.out.pop_front() {
            return Some(r);
        }
        if !self.attached {
            return None;
        }
        if let Some(p) = self.pending {
            if !after(now, p.deadline) {
                return None;
            }
            self.pending = None;
            self.failed(p, Status::NoReply, now);
        }
        let (hop, purpose, req) = self.next_request(now)?;
        let mut payload = [0u8; MAX_PAYLOAD];
        let (t, n) = match req {
            Req::Msg(m) => (m.ty(), m.encode(&mut payload).ok()?),
            Req::Led { unit, rgb } => {
                let m = Msg::LedSet { unit, first: 0, rgb: &rgb };
                (m.ty(), m.encode(&mut payload).ok()?)
            }
        };
        let mut buf = [0u8; usb::MAX_MESSAGE];
        let len = Transact { hop, ty: t, payload: &payload[..n] }.encode(&mut buf).ok()?;
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        self.pending = Some(Pending { id, hop, purpose, deadline: now.wrapping_add(reply_timeout_ms(hop)) });
        for r in usb::reports(op::TRANSACT, id, &buf[..len]) {
            let _ = self.out.push_back(r);
        }
        self.out.pop_front()
    }

    /// The most urgent request: the owner's commands, then devices that asked, then the walk, then units not read,
    /// then the regular polls.
    fn next_request(&mut self, now: u32) -> Option<(u8, Purpose, Req)> {
        if let Some(c) = self.commands.pop_front() {
            return Some(match c {
                Command::Select { hop, unit, input, retrain, hpd_low } => {
                    (hop, Purpose::Video, Req::Msg(Msg::VideoSelect { unit, input, retrain, hpd_low }))
                }
                Command::Identify { hop, seconds } => (hop, Purpose::Command, Req::Msg(Msg::Identify { seconds })),
                Command::Led { hop, unit, rgb } => (hop, Purpose::Command, Req::Led { unit, rgb }),
            });
        }
        if let Some(d) = self.devices.iter().find(|d| d.compatible() && d.poll_now) {
            return Some((d.hop, Purpose::Poll, Req::Msg(Msg::Poll { ack: d.ack })));
        }
        let stale = |d: &Known| d.compatible() && d.ready() && d.video_stale;
        if let Some((hop, unit)) =
            self.devices.iter().filter(|d| stale(d)).find_map(|d| d.video_unit().map(|(unit, ..)| (d.hop, unit)))
        {
            return Some((hop, Purpose::Video, Req::Msg(Msg::VideoGet { unit })));
        }
        if let Some((hop, at)) = self.walk
            && after(now, at)
        {
            return Some((hop, Purpose::Walk, Req::Msg(Msg::GetInfo)));
        }
        for d in self.devices.iter().filter(|d| d.compatible()) {
            if let Some(u) = (0..d.unit_types.len()).find(|&u| d.units[u].is_none()) {
                return Some((d.hop, Purpose::Unit(u as u8), Req::Msg(Msg::GetUnit { unit: u as u8 })));
            }
        }
        let d = self
            .devices
            .iter()
            .filter(|d| d.compatible() && after(now, d.last_poll.wrapping_add(POLL_MAX_INTERVAL_MS)))
            .min_by_key(|d| d.last_poll)?;
        Some((d.hop, Purpose::Poll, Req::Msg(Msg::Poll { ack: d.ack })))
    }

    /// One report from the chain.
    pub fn report_in(&mut self, now: u32, report: &[u8]) {
        let Ok(Some((o, id, data))) = self.asm.push(report) else { return };
        let mut copy = [0u8; usb::MAX_MESSAGE];
        let data = {
            copy[..data.len()].copy_from_slice(data);
            &copy[..data.len()]
        };
        match o {
            op::NOTIFY => {
                if let Ok(n) = Notify::decode(data) {
                    self.notified(n, now);
                }
            }
            x if x == op::TRANSACT | op::REPLY => {
                let Some(p) = self.pending.filter(|p| p.id == id) else { return };
                self.pending = None;
                match Answer::decode(data) {
                    Ok(a) if a.status == Status::Ok => self.answered(p, a.ty, a.payload, now),
                    Ok(a) => self.failed(p, a.status, now),
                    Err(_) => self.failed(p, Status::NoReply, now),
                }
            }
            _ => {}
        }
    }

    fn notified(&mut self, n: Notify, now: u32) {
        let walking = self.walk.is_some();
        match self.device_mut(n.hop) {
            Some(d) => {
                d.poll_now = true;
                if n.flags & status_flags::VIDEO_CHANGED != 0 {
                    d.video_stale = true;
                }
                if n.flags & status_flags::CHAIN != 0 {
                    self.rewalk(n.hop + 1, now);
                }
            }
            None if !walking => self.rewalk(n.hop, now),
            None => {}
        }
    }

    fn failed(&mut self, p: Pending, status: Status, now: u32) {
        match (p.purpose, status) {
            // the chain ends before this hop
            (Purpose::Walk, Status::NoDevice) => {
                self.walk = None;
                self.rewalk_end(p.hop);
            }
            (Purpose::Walk, _) => self.walk = Some((p.hop, now.wrapping_add(WALK_RETRY_MS))),
            (_, Status::NoDevice) => self.rewalk(p.hop, now),
            _ => {
                let give_up = match self.device_mut(p.hop) {
                    Some(d) => {
                        d.fails += 1;
                        d.fails >= GIVE_UP
                    }
                    None => false,
                };
                if give_up {
                    self.rewalk(p.hop, now);
                } else if let Some(d) = self.device_mut(p.hop) {
                    // try a poll again within the second
                    if p.purpose == Purpose::Poll {
                        d.last_poll = now;
                    }
                    if p.purpose == Purpose::Video {
                        d.video_stale = true;
                    }
                }
            }
        }
    }

    /// The walk found the end of the chain at `hop`: anything known from there on is gone.
    fn rewalk_end(&mut self, hop: u8) {
        let before = self.devices.len();
        self.devices.retain(|d| d.hop < hop);
        if self.devices.len() != before {
            self.push_event(MasterEvent::Changed);
        }
    }

    fn answered(&mut self, p: Pending, t: u8, payload: &[u8], now: u32) {
        if let Some(d) = self.device_mut(p.hop) {
            d.fails = 0;
        }
        let Ok(msg) = Msg::decode(t, payload) else { return };
        match (p.purpose, msg) {
            (Purpose::Walk, Msg::Info { proto, kind, fw_version, hw_rev, uid, units }) => {
                let same = self.device(p.hop).is_some_and(|d| d.uid == uid);
                if !same {
                    // a different device at this hop: everything from here on is new
                    self.devices.retain(|d| d.hop < p.hop);
                    let mut unit_types = Vec::new();
                    for u in units.iter().take(MAX_UNITS) {
                        let _ = unit_types.push(*u);
                    }
                    let d = Known {
                        hop: p.hop,
                        uid,
                        kind,
                        fw_version,
                        hw_rev,
                        proto,
                        unit_types,
                        units: [None; MAX_UNITS],
                        video: None,
                        ack: 0,
                        last_poll: now,
                        // the first poll picks up the event numbering
                        poll_now: proto == PROTOCOL_VERSION,
                        video_stale: proto == PROTOCOL_VERSION,
                        fails: 0,
                    };
                    let _ = self.devices.push(d);
                    self.push_event(MasterEvent::Changed);
                }
                // on to the next hop: only a device that can forward has one, but asking costs one "no device"
                self.walk = if p.hop < MAX_HOPS && proto == PROTOCOL_VERSION { Some((p.hop + 1, now)) } else { None };
            }
            (Purpose::Unit(u), Msg::UnitInfo { info, .. }) => {
                let ready = match self.device_mut(p.hop) {
                    Some(d) if (u as usize) < MAX_UNITS => {
                        d.units[u as usize] = Some(info);
                        d.ready()
                    }
                    _ => false,
                };
                if ready {
                    self.push_event(MasterEvent::Changed);
                }
            }
            (Purpose::Unit(u), Msg::Ack(_)) => {
                // a unit it won't describe: count it as a vendor unit, so the list completes
                if let Some(d) = self.device_mut(p.hop)
                    && (u as usize) < MAX_UNITS
                {
                    d.units[u as usize] = Some(UnitInfo::Vendor { ty: d.unit_types[u as usize] });
                }
            }
            (_, Msg::Status { flags, first, events }) => {
                let Some(d) = self.device_mut(p.hop) else { return };
                let uid = d.uid;
                let expected = d.ack;
                d.last_poll = now;
                // events numbered from `first`; those before `expected` came already
                // (more than it listed: the device restarted its numbering, so everything it has is new)
                let n = events.len();
                let skip = match expected.wrapping_sub(first) as usize {
                    s if s > n => 0,
                    s => s,
                };
                d.ack = first.wrapping_add(n as u8);
                d.poll_now = flags & status_flags::MORE != 0;
                if flags & status_flags::VIDEO_CHANGED != 0 {
                    d.video_stale = true;
                }
                let chain = flags & status_flags::CHAIN != 0;
                let hop = p.hop;
                for e in events.iter().skip(skip).flatten() {
                    self.push_event(MasterEvent::Input { hop, uid, event: e });
                }
                if chain {
                    self.rewalk(hop + 1, now);
                }
            }
            (_, Msg::VideoState(v)) => {
                if let Some(d) = self.device_mut(p.hop) {
                    d.video_stale = false;
                    if d.video != Some(v) {
                        d.video = Some(v);
                        self.push_event(MasterEvent::Video { hop: p.hop });
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::msg::{EventKind, NO_INPUT};
    use super::super::sim::Chain;
    use super::*;

    /// Runs master and chain until both are quiet, or `ms` milliseconds passed; returns the time.
    fn run(m: &mut Master, c: &mut Chain<4>, mut now: u32, ms: u32) -> u32 {
        let end = now + ms;
        while now < end {
            c.tick(now);
            while let Some(r) = m.report_out(now) {
                c.report_in(now, &r);
            }
            while let Some(r) = c.report_out() {
                m.report_in(now, &r);
            }
            now += 1;
        }
        now
    }

    #[test]
    fn walks_reads_and_selects() {
        let mut c: Chain<4> = Chain::new(&[[1; 12], [2; 12], [3; 12]]);
        let mut m = Master::new();
        m.attach(0);
        let now = run(&mut m, &mut c, 0, 300);
        let d = m.devices();
        assert_eq!(d.len(), 3);
        assert_eq!(d.iter().map(|d| d.uid[0]).collect::<std::vec::Vec<_>>(), [1, 2, 3]);
        assert!(d.iter().all(|d| d.ready() && d.video.is_some()));
        assert_eq!(d[1].video_unit(), Some((0, 3, 2, super::super::msg::video_caps::RETRAIN)));
        assert!(m.select(2, 1, true));
        assert!(!m.select(2, 3, true), "no fourth input");
        assert!(!m.select(5, 0, true), "no such hop");
        let now = run(&mut m, &mut c, now, 100);
        assert_eq!(c.input(2), 1);
        assert_eq!(m.devices()[2].video.unwrap().input, 1);
        assert!(m.select(0, NO_INPUT, false));
        run(&mut m, &mut c, now, 100);
        assert_eq!(c.input(0), NO_INPUT);
    }

    #[test]
    fn button_events_arrive_once_and_the_chain_follows_changes() {
        let mut c: Chain<4> = Chain::new(&[[1; 12], [2; 12]]);
        let mut m = Master::new();
        m.attach(0);
        let mut now = run(&mut m, &mut c, 0, 300);
        while m.event().is_some() {}
        c.press(1, 0);
        now = run(&mut m, &mut c, now, 50);
        let mut got = std::vec::Vec::new();
        while let Some(e) = m.event() {
            if let MasterEvent::Input { hop, event, .. } = e {
                got.push((hop, event.kind));
            }
        }
        assert_eq!(got, [(1, EventKind::ButtonDown), (1, EventKind::ButtonUp)]);
        // a third box plugged in behind the second
        c.push([9; 12]);
        now = run(&mut m, &mut c, now, 200);
        assert_eq!(m.devices().len(), 3);
        // the second box unplugged: the third goes with it
        c.truncate(1);
        run(&mut m, &mut c, now, 2_500);
        assert_eq!(m.devices().len(), 1);
    }

    #[test]
    fn a_silent_chain_is_dropped_after_three_tries() {
        let mut c: Chain<4> = Chain::new(&[[1; 12]]);
        let mut m = Master::new();
        m.attach(0);
        let now = run(&mut m, &mut c, 0, 100);
        assert_eq!(m.devices().len(), 1);
        c.mute(true);
        run(&mut m, &mut c, now, 5_000);
        assert!(m.devices().is_empty());
    }

}
