//! A device's own side of the chain, without I/O (link-protocol.md §6).
//!
//! The firmware hands every request addressed to this device (hop 0) to [`Device::handle`] and sends the reply it
//! writes back; the requests for its units go to its [`App`]. `Device` answers `GET_INFO`, `GET_UNIT` and `POLL`
//! itself, keeps the input events until the master acknowledges them, and knows whether a master is present.
//!
//! USB delivers each request exactly once on each hop (CRC, retries and data toggles in hardware), so there is no
//! reply cache. A master that gives up on a request and repeats it gets it
//! executed twice: every request is harmless to repeat (`VIDEO_SELECT` selects the same input again, `POLL`
//! acknowledges by event number).

use heapless::Deque;

use super::msg::{AckStatus, Event, EventKind, Events, Msg, UnitInfo, encode_events, status_flags};
use super::{MASTER_TIMEOUT_MS, MAX_PAYLOAD, PROTOCOL_VERSION, Uid};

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

pub struct Device<const EVENTS: usize> {
    id: Identity,
    /// When a master last sent this device a request; `None`: none within [`MASTER_TIMEOUT_MS`].
    heard_ms: Option<u32>,
    events: Deque<Event, EVENTS>,
    /// The number of the oldest queued event.
    first: u8,
}

impl<const EVENTS: usize> Device<EVENTS> {
    pub const fn new(id: Identity) -> Self {
        Self { id, heard_ms: None, events: Deque::new(), first: 0 }
    }

    pub fn identity(&self) -> &Identity {
        &self.id
    }

    /// A master has talked to this device within [`MASTER_TIMEOUT_MS`]: the device leaves decisions to it.
    pub fn master_present(&self) -> bool {
        self.heard_ms.is_some()
    }

    /// Forgets the master once it has been silent for [`MASTER_TIMEOUT_MS`]; call it now and then.
    pub fn tick(&mut self, now_ms: u32) {
        if self.heard_ms.is_some_and(|t| now_ms.wrapping_sub(t) >= MASTER_TIMEOUT_MS) {
            self.heard_ms = None;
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

    /// Events the master hasn't acknowledged yet.
    pub fn queued_events(&self) -> usize {
        self.events.len()
    }

    /// Handles a request of type `ty`. Writes the reply's payload into `out` (up to [`MAX_PAYLOAD`] bytes) and
    /// returns the reply's type, its length and what to do once it has gone out.
    pub fn handle(
        &mut self,
        ty: u8,
        payload: &[u8],
        now_ms: u32,
        app: &mut impl App,
        out: &mut [u8],
    ) -> (u8, usize, Action) {
        self.heard_ms = Some(now_ms);
        let limit = out.len().min(MAX_PAYLOAD);
        let out = &mut out[..limit];
        let Ok(msg) = Msg::decode(ty, payload) else {
            return Self::reply(&Msg::Ack(AckStatus::Malformed), out, Action::None);
        };
        match msg {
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
                Self::reply(&info, out, Action::None)
            }
            Msg::GetUnit { unit } => {
                let m = match app.units().get(unit as usize) {
                    Some(&info) => Msg::UnitInfo { unit, info },
                    None => Msg::Ack(AckStatus::NoUnit),
                };
                Self::reply(&m, out, Action::None)
            }
            Msg::Poll { ack } => self.poll(ack, app, out),
            Msg::Identify { seconds } => Self::reply(&Msg::Ack(AckStatus::Ok), out, Action::Identify(seconds)),
            Msg::Reset => Self::reply(&Msg::Ack(AckStatus::Ok), out, Action::Reset),
            // reply types sent as requests
            Msg::Ack(_)
            | Msg::Info { .. }
            | Msg::UnitInfo { .. }
            | Msg::Status { .. }
            | Msg::VideoState(_)
            | Msg::EdidData { .. } => Self::reply(&Msg::Ack(AckStatus::Unsupported), out, Action::None),
            _ => match app.request(&msg, out) {
                Ok((ty, n)) => (ty, n.min(limit), Action::None),
                Err(s) => Self::reply(&Msg::Ack(s), out, Action::None),
            },
        }
    }

    /// `STATUS`: drops what the master has (`ack` is the number of the next event it expects) and lists the rest.
    fn poll(&mut self, ack: u8, app: &mut impl App, out: &mut [u8]) -> (u8, usize, Action) {
        let have = ack.wrapping_sub(self.first) as usize;
        if have <= self.events.len() {
            for _ in 0..have {
                self.events.pop_front();
            }
            self.first = ack;
        }
        let mut list = [Event { unit: 0, kind: EventKind::ButtonUp, index: 0, value: 0 }; Event::MAX_PER_STATUS];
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
        Self::reply(&Msg::Status { flags, first: self.first, events: Events::from_raw(&raw[..n]) }, out, Action::None)
    }

    fn reply(m: &Msg<'_>, out: &mut [u8], action: Action) -> (u8, usize, Action) {
        (m.ty(), m.encode(out).unwrap_or(0), action)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::msg::{Interface, Retrain, VideoState, ty, video_caps};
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
                    let s = Msg::VideoState(VideoState::plain(0, input, true, 0));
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

    /// Sends a request and returns the decoded reply's type and payload, and the action.
    fn ask<const E: usize>(dev: &mut Device<E>, app: &mut Box3, m: Msg<'_>, now: u32) -> (u8, std::vec::Vec<u8>, Action) {
        let mut p = [0u8; MAX_PAYLOAD];
        let n = m.encode(&mut p).unwrap();
        let mut out = [0u8; MAX_PAYLOAD];
        let (t, len, a) = dev.handle(m.ty(), &p[..n], now, app, &mut out);
        (t, out[..len].to_vec(), a)
    }

    #[test]
    fn units_and_their_requests() {
        let mut app = Box3::new();
        let mut dev: Device<8> = Device::new(id(1));
        let (t, p, _) = ask(&mut dev, &mut app, Msg::GetInfo, 0);
        let Msg::Info { proto, units, uid, .. } = Msg::decode(t, &p).unwrap() else { panic!() };
        assert_eq!((proto, units, uid), (PROTOCOL_VERSION, &[1u8, 2, 3][..], [1; 12]));
        let (t, p, _) = ask(&mut dev, &mut app, Msg::GetUnit { unit: 3 }, 0);
        assert_eq!(Msg::decode(t, &p).unwrap(), Msg::Ack(AckStatus::NoUnit));
        let (t, p, _) = ask(&mut dev, &mut app, Msg::VideoSelect { unit: 0, input: 2, retrain: Retrain::Never, hpd_low: 0 }, 0);
        assert!(matches!(Msg::decode(t, &p).unwrap(), Msg::VideoState(VideoState { input: 2, .. })));
        assert_eq!(app.selects, 1);
        let (t, p, _) = ask(&mut dev, &mut app, Msg::VideoSelect { unit: 0, input: 5, retrain: Retrain::Never, hpd_low: 0 }, 0);
        assert_eq!(Msg::decode(t, &p).unwrap(), Msg::Ack(AckStatus::Range));
        let (_, _, a) = ask(&mut dev, &mut app, Msg::Reset, 0);
        assert_eq!(a, Action::Reset);
        let (_, _, a) = ask(&mut dev, &mut app, Msg::Identify { seconds: 4 }, 0);
        assert_eq!(a, Action::Identify(4));
        // a reply type as a request, and garbage
        let (t, p, _) = ask(&mut dev, &mut app, Msg::Ack(AckStatus::Ok), 0);
        assert_eq!(Msg::decode(t, &p).unwrap(), Msg::Ack(AckStatus::Unsupported));
        let mut out = [0u8; MAX_PAYLOAD];
        let (t, n, _) = dev.handle(ty::POLL, &[], 0, &mut app, &mut out);
        assert_eq!(Msg::decode(t, &out[..n]).unwrap(), Msg::Ack(AckStatus::Malformed));
    }

    #[test]
    fn events_survive_a_lost_status() {
        let mut app = Box3::new();
        let mut dev: Device<8> = Device::new(id(2));
        dev.push_event(Event { unit: 1, kind: EventKind::ButtonDown, index: 0, value: 0 });
        dev.push_event(Event { unit: 1, kind: EventKind::ButtonUp, index: 0, value: 0 });
        let status = |(t, p, _): (u8, std::vec::Vec<u8>, Action)| {
            let Msg::Status { first, events, flags } = Msg::decode(t, &p).unwrap() else { panic!() };
            (first, events.iter().map(|e| e.unwrap().kind).collect::<std::vec::Vec<_>>(), flags)
        };
        let (first, kinds, _) = status(ask(&mut dev, &mut app, Msg::Poll { ack: 0 }, 0));
        assert_eq!((first, kinds.as_slice()), (0, &[EventKind::ButtonDown, EventKind::ButtonUp][..]));
        // the reply was lost: the next poll still acknowledges nothing, and the events come again
        let (first, kinds, _) = status(ask(&mut dev, &mut app, Msg::Poll { ack: 0 }, 1));
        assert_eq!((first, kinds.len()), (0, 2));
        // acknowledged: gone
        dev.push_event(Event { unit: 1, kind: EventKind::ButtonDown, index: 0, value: 0 });
        let (first, kinds, _) = status(ask(&mut dev, &mut app, Msg::Poll { ack: 2 }, 2));
        assert_eq!((first, kinds.as_slice()), (2, &[EventKind::ButtonDown][..]));
        // a full queue drops the oldest and says MORE when one STATUS can't carry them all
        let mut big: Device<32> = Device::new(id(3));
        for _ in 0..20 {
            big.push_event(Event { unit: 1, kind: EventKind::ButtonDown, index: 0, value: 0 });
        }
        let (_, kinds, flags) = status(ask(&mut big, &mut app, Msg::Poll { ack: 0 }, 0));
        assert_eq!((kinds.len(), flags & status_flags::MORE), (Event::MAX_PER_STATUS, status_flags::MORE));
    }

    #[test]
    fn a_silent_master_is_forgotten() {
        let mut app = Box3::new();
        let mut dev: Device<8> = Device::new(id(4));
        assert!(!dev.master_present());
        ask(&mut dev, &mut app, Msg::Poll { ack: 0 }, 100);
        assert!(dev.master_present());
        dev.tick(100 + MASTER_TIMEOUT_MS - 1);
        assert!(dev.master_present());
        dev.tick(100 + MASTER_TIMEOUT_MS);
        assert!(!dev.master_present());
        // the millisecond counter wraps
        ask(&mut dev, &mut app, Msg::GetInfo, u32::MAX - 10);
        dev.tick(5);
        assert!(dev.master_present());
    }
}
