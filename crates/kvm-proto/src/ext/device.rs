//! A device's side of the bus, without I/O (link-protocol.md §3–§6).
//!
//! The firmware feeds every good frame to [`Device::handle`] and sends the reply it gets back after the given delay;
//! the requests for its units go to its [`App`]. `Device` keeps the address, answers discovery in a random slot,
//! caches its last reply so a retried request is answered again without being executed twice, and holds the input
//! events until the master acknowledges them.

use heapless::Deque;

use super::frame::{Frame, MAX_WIRE, ctl};
use super::msg::{AckStatus, Event, Events, Msg, UnitInfo, encode_events, status_flags, uid_matches};
use super::{ADDRESS_TIMEOUT_MS, DISCOVER_SLOTS, MAX_PAYLOAD, PROTOCOL_VERSION, SLOT_US, Uid, addr};

/// What the device is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Identity {
    pub uid: Uid,
    /// `vendor << 16 | product` ([`super::kind`]).
    pub kind: u32,
    pub fw_version: u32,
    pub hw_rev: u8,
}

/// What the firmware does once the reply has gone out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Action {
    None,
    Reset,
    /// Blink the indicator for this many seconds (0: stop).
    Identify(u8),
}

/// The device's units and their requests.
pub trait App {
    /// The units, in order (unit n is `units()[n]`).
    fn units(&self) -> &[UnitInfo];
    /// `STATUS.flags` besides [`status_flags::MORE`] (which `Device` sets).
    fn status_flags(&mut self) -> u8;
    /// A request for one of the units: writes the reply's payload into `out` and returns its type and length, or
    /// the status for an `ACK`.
    fn request(&mut self, req: &Msg<'_>, out: &mut [u8]) -> Result<(u8, usize), AckStatus>;
}

/// A reply to send: the bytes for the wire, after `delay_us` (non-zero only for `HELLO`).
#[derive(Debug, PartialEq, Eq)]
pub struct Reply<'a> {
    pub delay_us: u32,
    pub wire: &'a [u8],
}

pub struct Device<const EVENTS: usize> {
    id: Identity,
    addr: u8,
    last_heard_ms: u32,
    last_seq: Option<u8>,
    tx: [u8; MAX_WIRE],
    tx_len: usize,
    events: Deque<Event, EVENTS>,
    /// The sequence number of the oldest queued event.
    first: u8,
    rng: u32,
}

impl<const EVENTS: usize> Device<EVENTS> {
    /// `seed` should differ between boots (ADC noise, a timer); the UID is mixed in.
    pub fn new(id: Identity, seed: u32) -> Self {
        let mut rng = seed ^ 0x9E37_79B9;
        for chunk in id.uid.chunks(4) {
            let mut b = [0u8; 4];
            b[..chunk.len()].copy_from_slice(chunk);
            rng = rng.rotate_left(7) ^ u32::from_le_bytes(b);
        }
        Self {
            id,
            addr: addr::UNASSIGNED,
            last_heard_ms: 0,
            last_seq: None,
            tx: [0; MAX_WIRE],
            tx_len: 0,
            events: Deque::new(),
            first: 0,
            rng: rng.max(1),
        }
    }

    pub fn identity(&self) -> &Identity {
        &self.id
    }

    /// The address the master gave this device, if it has one.
    pub fn address(&self) -> Option<u8> {
        addr::is_device(self.addr).then_some(self.addr)
    }

    /// A master has this device and has talked to it lately: the device leaves decisions to it.
    pub fn master_present(&self) -> bool {
        self.address().is_some()
    }

    /// Drops the address when the master has been silent for [`ADDRESS_TIMEOUT_MS`]; call it now and then.
    pub fn tick(&mut self, now_ms: u32) {
        if self.address().is_some() && now_ms.wrapping_sub(self.last_heard_ms) >= ADDRESS_TIMEOUT_MS {
            self.release();
        }
    }

    /// Queues an input event for the master; with the queue full the oldest goes.
    pub fn push_event(&mut self, e: Event) {
        if self.events.is_full() {
            self.events.pop_front();
            self.first = self.first.wrapping_add(1);
        }
        let _ = self.events.push_back(e);
    }

    pub fn queued_events(&self) -> usize {
        self.events.len()
    }

    fn release(&mut self) {
        self.addr = addr::UNASSIGNED;
        self.last_seq = None;
    }

    fn next_random(&mut self) -> u32 {
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        x
    }

    /// Builds a reply frame into `tx`.
    fn reply(&mut self, src: u8, seq: u8, ty: u8, payload: &[u8]) -> usize {
        let f = Frame { dst: addr::MASTER, src, ctl: ctl::reply(seq), ty, payload };
        self.tx_len = f.encode(&mut self.tx).unwrap_or(0);
        self.tx_len
    }

    fn reply_msg(&mut self, src: u8, seq: u8, m: &Msg<'_>) -> usize {
        let mut p = [0u8; MAX_PAYLOAD];
        let n = m.encode(&mut p).unwrap_or(0);
        self.reply(src, seq, m.ty(), &p[..n])
    }

    /// Handles a frame; returns the reply to send (if any) and what to do after it.
    pub fn handle(&mut self, f: &Frame<'_>, now_ms: u32, app: &mut impl App) -> (Option<Reply<'_>>, Action) {
        if f.is_reply() || f.src != addr::MASTER {
            return (None, Action::None);
        }
        let seq = f.seq();
        match f.dst {
            addr::BROADCAST => match Msg::decode(f.ty, f.payload) {
                Ok(Msg::Discover { prefix_len, prefix }) if self.address().is_none() => {
                    if !uid_matches(&self.id.uid, &prefix, prefix_len) {
                        return (None, Action::None);
                    }
                    let slot = self.next_random() % DISCOVER_SLOTS;
                    let hello = Msg::Hello {
                        uid: self.id.uid,
                        kind: self.id.kind,
                        fw_version: self.id.fw_version,
                        proto: PROTOCOL_VERSION,
                    };
                    let n = self.reply_msg(addr::UNASSIGNED, seq, &hello);
                    (Some(Reply { delay_us: slot * SLOT_US, wire: &self.tx[..n] }), Action::None)
                }
                Ok(Msg::Release) => {
                    self.release();
                    (None, Action::None)
                }
                _ => (None, Action::None),
            },
            addr::UNASSIGNED => match Msg::decode(f.ty, f.payload) {
                Ok(Msg::Assign { uid, addr: a }) if self.address().is_none() && uid == self.id.uid => {
                    if !addr::is_device(a) {
                        return (None, Action::None);
                    }
                    self.addr = a;
                    self.last_heard_ms = now_ms;
                    self.last_seq = Some(seq);
                    let n = self.reply_msg(a, seq, &Msg::Ack(AckStatus::Ok));
                    (Some(Reply { delay_us: 0, wire: &self.tx[..n] }), Action::None)
                }
                _ => (None, Action::None),
            },
            a if a == self.addr && self.address().is_some() => {
                self.last_heard_ms = now_ms;
                if self.last_seq == Some(seq) && self.tx_len > 0 {
                    // A retry: the master missed our reply. Same answer, nothing done twice.
                    return (Some(Reply { delay_us: 0, wire: &self.tx[..self.tx_len] }), Action::None);
                }
                let (n, action) = self.answer(a, seq, f, app);
                self.last_seq = Some(seq);
                if matches!(Msg::decode(f.ty, f.payload), Ok(Msg::Release)) {
                    self.release();
                }
                (Some(Reply { delay_us: 0, wire: &self.tx[..n] }), action)
            }
            _ => (None, Action::None),
        }
    }

    fn answer(&mut self, me: u8, seq: u8, f: &Frame<'_>, app: &mut impl App) -> (usize, Action) {
        let ack = |s| Msg::Ack(s);
        let msg = match Msg::decode(f.ty, f.payload) {
            Ok(m) => m,
            Err(_) => return (self.reply_msg(me, seq, &ack(AckStatus::Malformed)), Action::None),
        };
        match msg {
            Msg::Release => (self.reply_msg(me, seq, &ack(AckStatus::Ok)), Action::None),
            Msg::GetInfo => {
                let mut types = [0u8; 8];
                let units = app.units();
                let n = units.len().min(types.len());
                for (t, u) in types.iter_mut().zip(units) {
                    *t = u.type_code();
                }
                let info = Msg::Info {
                    proto: PROTOCOL_VERSION,
                    kind: self.id.kind,
                    fw_version: self.id.fw_version,
                    hw_rev: self.id.hw_rev,
                    uid: self.id.uid,
                    units: &types[..n],
                };
                (self.reply_msg(me, seq, &info), Action::None)
            }
            Msg::GetUnit { unit } => {
                let m = match app.units().get(unit as usize) {
                    Some(&info) => Msg::UnitInfo { unit, info },
                    None => ack(AckStatus::NoUnit),
                };
                (self.reply_msg(me, seq, &m), Action::None)
            }
            Msg::Poll { ack: acked } => {
                // drop what the master has: `acked` is the number of the next event it expects
                let have = acked.wrapping_sub(self.first) as usize;
                if have <= self.events.len() {
                    for _ in 0..have {
                        self.events.pop_front();
                    }
                    self.first = acked;
                }
                let mut list = [Event { unit: 0, kind: super::msg::EventKind::ButtonUp, index: 0, value: 0 };
                    Event::MAX_PER_STATUS];
                let mut k = 0;
                for e in self.events.iter().take(Event::MAX_PER_STATUS) {
                    list[k] = *e;
                    k += 1;
                }
                let mut raw = [0u8; Event::LEN * Event::MAX_PER_STATUS];
                let n = encode_events(&list[..k], &mut raw).unwrap_or(0);
                let mut flags = app.status_flags() & !status_flags::MORE;
                if self.events.len() > k {
                    flags |= status_flags::MORE;
                }
                let first = self.first;
                let status = Msg::Status { flags, first, events: Events::from_raw(&raw[..n]) };
                (self.reply_msg(me, seq, &status), Action::None)
            }
            Msg::Identify { seconds } => (self.reply_msg(me, seq, &ack(AckStatus::Ok)), Action::Identify(seconds)),
            Msg::Reset => (self.reply_msg(me, seq, &ack(AckStatus::Ok)), Action::Reset),
            // master-only, broadcast-only or reply types addressed to a device
            Msg::Discover { .. }
            | Msg::Assign { .. }
            | Msg::Ack(_)
            | Msg::Hello { .. }
            | Msg::Info { .. }
            | Msg::UnitInfo { .. }
            | Msg::Status { .. }
            | Msg::VideoState(_)
            | Msg::EdidData { .. } => (self.reply_msg(me, seq, &ack(AckStatus::Unsupported)), Action::None),
            _ => {
                let mut p = [0u8; MAX_PAYLOAD];
                match app.request(&msg, &mut p) {
                    Ok((ty, n)) => (self.reply(me, seq, ty, &p[..n.min(MAX_PAYLOAD)]), Action::None),
                    Err(s) => (self.reply_msg(me, seq, &ack(s)), Action::None),
                }
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::frame::{Receiver, RxEvent};
    use super::super::msg::{EventKind, Interface, VideoState, ty, video_caps};
    use super::*;

    pub(crate) struct Box3 {
        pub units: [UnitInfo; 3],
        pub input: u8,
        pub selects: u32,
    }

    impl Box3 {
        pub fn new() -> Self {
            Self {
                units: [
                    UnitInfo::Video { inputs: 3, outputs: 1, interface: Interface::TypeB, caps: video_caps::RETRAIN },
                    UnitInfo::Input { buttons: 1, encoders: 0, axes: 0 },
                    UnitInfo::Indicator { leds: 1 },
                ],
                input: 0,
                selects: 0,
            }
        }
    }

    impl App for Box3 {
        fn units(&self) -> &[UnitInfo] {
            &self.units
        }

        fn status_flags(&mut self) -> u8 {
            0
        }

        fn request(&mut self, req: &Msg<'_>, out: &mut [u8]) -> Result<(u8, usize), AckStatus> {
            match *req {
                Msg::VideoSelect { unit: 0, input, .. } if input < 3 => {
                    self.input = input;
                    self.selects += 1;
                    let s = Msg::VideoState(VideoState { unit: 0, input, monitor: true, edid: false, inputs_hpd: 0 });
                    Ok((ty::VIDEO_STATE, s.encode(out).map_err(|_| AckStatus::Malformed)?))
                }
                Msg::VideoSelect { unit: 0, .. } => Err(AckStatus::Range),
                _ => Err(AckStatus::Unsupported),
            }
        }
    }

    pub(crate) fn id(n: u8) -> Identity {
        Identity { uid: [n; 12], kind: super::super::kind::TYPE_B_BOX, fw_version: 1, hw_rev: 1 }
    }

    /// Encodes a master request and returns what the device does with it.
    fn send<const E: usize>(
        dev: &mut Device<E>,
        app: &mut Box3,
        dst: u8,
        seq: u8,
        m: Msg<'_>,
        now: u32,
    ) -> (Option<(u32, std::vec::Vec<u8>)>, Action) {
        let mut p = [0u8; MAX_PAYLOAD];
        let n = m.encode(&mut p).unwrap();
        let f = Frame { dst, src: addr::MASTER, ctl: ctl::request(seq), ty: m.ty(), payload: &p[..n] };
        let mut wire = [0u8; MAX_WIRE];
        let len = f.encode(&mut wire).unwrap();
        let mut rx = Receiver::new();
        let mut ev = RxEvent::None;
        for &b in &wire[..len] {
            ev = rx.push(b);
        }
        assert_eq!(ev, RxEvent::Frame);
        let frame = rx.frame().unwrap();
        let (r, a) = dev.handle(&frame, now, app);
        (r.map(|r| (r.delay_us, r.wire.to_vec())), a)
    }

    /// The message of a reply's wire bytes.
    fn parse(wire: &[u8]) -> (u8, u8, std::vec::Vec<u8>) {
        let mut rx = Receiver::new();
        let mut ev = RxEvent::None;
        for &b in wire {
            ev = rx.push(b);
        }
        assert_eq!(ev, RxEvent::Frame);
        let f = rx.frame().unwrap();
        assert!(f.is_reply());
        (f.src, f.ty, f.payload.to_vec())
    }

    fn assign(dev: &mut Device<8>, app: &mut Box3, a: u8) {
        let uid = dev.identity().uid;
        let (r, _) = send(dev, app, addr::UNASSIGNED, 1, Msg::Assign { uid, addr: a }, 0);
        let (src, t, p) = parse(&r.unwrap().1);
        assert_eq!((src, t), (a, ty::ACK));
        assert_eq!(Msg::decode(t, &p).unwrap(), Msg::Ack(AckStatus::Ok));
    }

    #[test]
    fn discovery_and_assignment() {
        let mut app = Box3::new();
        let mut dev: Device<8> = Device::new(id(0xA5), 7);
        // a prefix that doesn't match: silence
        let mut other = [0u8; 12];
        other[0] = 0x00;
        let (r, _) = send(&mut dev, &mut app, addr::BROADCAST, 0, Msg::Discover { prefix_len: 1, prefix: other }, 0);
        assert!(r.is_none());
        // the empty prefix: HELLO in one of the slots
        let (r, _) = send(&mut dev, &mut app, addr::BROADCAST, 0, Msg::Discover { prefix_len: 0, prefix: other }, 0);
        let (delay, wire) = r.unwrap();
        assert!(delay < DISCOVER_SLOTS * SLOT_US && delay % SLOT_US == 0);
        let (src, t, p) = parse(&wire);
        assert_eq!(src, addr::UNASSIGNED);
        let Msg::Hello { uid, proto, .. } = Msg::decode(t, &p).unwrap() else { panic!() };
        assert_eq!((uid, proto), ([0xA5; 12], PROTOCOL_VERSION));
        // an ASSIGN for another UID is ignored, ours is taken
        let (r, _) = send(&mut dev, &mut app, addr::UNASSIGNED, 1, Msg::Assign { uid: [1; 12], addr: 9 }, 0);
        assert!(r.is_none());
        assign(&mut dev, &mut app, 9);
        assert_eq!(dev.address(), Some(9));
        // an assigned device stays quiet in discovery
        let (r, _) = send(&mut dev, &mut app, addr::BROADCAST, 0, Msg::Discover { prefix_len: 0, prefix: other }, 0);
        assert!(r.is_none());
    }

    #[test]
    fn retries_are_answered_without_executing_twice() {
        let mut app = Box3::new();
        let mut dev: Device<8> = Device::new(id(1), 1);
        assign(&mut dev, &mut app, 3);
        let sel = Msg::VideoSelect { unit: 0, input: 2, flags: 0 };
        let (a, _) = send(&mut dev, &mut app, 3, 5, sel, 10);
        let (b, _) = send(&mut dev, &mut app, 3, 5, sel, 11);
        assert_eq!(a, b);
        assert_eq!(app.selects, 1);
        let (_, _) = send(&mut dev, &mut app, 3, 6, sel, 12);
        assert_eq!(app.selects, 2);
        let (r, _) = send(&mut dev, &mut app, 3, 7, Msg::VideoSelect { unit: 0, input: 5, flags: 0 }, 13);
        let (_, t, p) = parse(&r.unwrap().1);
        assert_eq!(Msg::decode(t, &p).unwrap(), Msg::Ack(AckStatus::Range));
        // and an action is not repeated by a retry
        let (_, act) = send(&mut dev, &mut app, 3, 8, Msg::Reset, 14);
        assert_eq!(act, Action::Reset);
        let (_, act) = send(&mut dev, &mut app, 3, 8, Msg::Reset, 15);
        assert_eq!(act, Action::None);
    }

    #[test]
    fn events_survive_a_lost_status() {
        let mut app = Box3::new();
        let mut dev: Device<8> = Device::new(id(2), 2);
        assign(&mut dev, &mut app, 4); // with sequence number 1: the polls go on from 2
        dev.push_event(Event { unit: 1, kind: EventKind::ButtonDown, index: 0, value: 0 });
        dev.push_event(Event { unit: 1, kind: EventKind::ButtonUp, index: 0, value: 0 });
        let status = |r: Option<(u32, std::vec::Vec<u8>)>| {
            let (_, t, p) = parse(&r.unwrap().1);
            let Msg::Status { first, events, flags } = Msg::decode(t, &p).unwrap() else { panic!() };
            (first, events.iter().map(|e| e.unwrap().kind).collect::<std::vec::Vec<_>>(), flags)
        };
        let (first, kinds, _) = status(send(&mut dev, &mut app, 4, 2, Msg::Poll { ack: 0 }, 0).0);
        assert_eq!((first, kinds.as_slice()), (0, &[EventKind::ButtonDown, EventKind::ButtonUp][..]));
        // the reply was lost: the next poll still acknowledges nothing, and the events come again
        let (first, kinds, _) = status(send(&mut dev, &mut app, 4, 3, Msg::Poll { ack: 0 }, 1).0);
        assert_eq!((first, kinds.len()), (0, 2));
        // acknowledged: gone
        dev.push_event(Event { unit: 1, kind: EventKind::ButtonDown, index: 0, value: 0 });
        let (first, kinds, _) = status(send(&mut dev, &mut app, 4, 4, Msg::Poll { ack: 2 }, 2).0);
        assert_eq!((first, kinds.as_slice()), (2, &[EventKind::ButtonDown][..]));
        // a full queue drops the oldest and says MORE when one STATUS can't carry them all
        let mut big: Device<32> = Device::new(id(3), 3);
        let uid = big.identity().uid;
        let _ = send(&mut big, &mut app, addr::UNASSIGNED, 1, Msg::Assign { uid, addr: 5 }, 0);
        for _ in 0..20 {
            big.push_event(Event { unit: 1, kind: EventKind::ButtonDown, index: 0, value: 0 });
        }
        let (r, _) = send(&mut big, &mut app, 5, 2, Msg::Poll { ack: 0 }, 0);
        let (_, t, p) = parse(&r.unwrap().1);
        let Msg::Status { flags, events, .. } = Msg::decode(t, &p).unwrap() else { panic!() };
        assert_eq!((events.len(), flags & status_flags::MORE), (Event::MAX_PER_STATUS, status_flags::MORE));
    }

    #[test]
    fn info_units_release_and_timeout() {
        let mut app = Box3::new();
        let mut dev: Device<8> = Device::new(id(4), 4);
        assign(&mut dev, &mut app, 6);
        let (r, _) = send(&mut dev, &mut app, 6, 2, Msg::GetInfo, 100);
        let (_, t, p) = parse(&r.unwrap().1);
        assert!(matches!(Msg::decode(t, &p).unwrap(), Msg::Info { units: &[1, 2, 3], .. }));
        let (r, _) = send(&mut dev, &mut app, 6, 3, Msg::GetUnit { unit: 3 }, 100);
        let (_, t, p) = parse(&r.unwrap().1);
        assert_eq!(Msg::decode(t, &p).unwrap(), Msg::Ack(AckStatus::NoUnit));
        // silence drops the address
        dev.tick(100 + ADDRESS_TIMEOUT_MS - 1);
        assert_eq!(dev.address(), Some(6));
        dev.tick(100 + ADDRESS_TIMEOUT_MS);
        assert_eq!(dev.address(), None);
        // RELEASE is acknowledged from the old address
        assign(&mut dev, &mut app, 7);
        let (r, _) = send(&mut dev, &mut app, 7, 4, Msg::Release, 200);
        assert_eq!(parse(&r.unwrap().1).0, 7);
        assert_eq!(dev.address(), None);
    }
}
