//! LINK messages (link-protocol.md §7). The frame's `type` byte says which; replies have bit 7 set.

use super::{MAX_PAYLOAD, UID_LEN, Uid};
use crate::wire::{Reader, WireError, Writer, wire_enum};

pub mod ty {
    pub const DISCOVER: u8 = 0x01;
    pub const ASSIGN: u8 = 0x02;
    pub const RELEASE: u8 = 0x03;
    pub const GET_INFO: u8 = 0x04;
    pub const GET_UNIT: u8 = 0x05;
    pub const POLL: u8 = 0x06;
    pub const IDENTIFY: u8 = 0x07;
    pub const RESET: u8 = 0x08;
    pub const VIDEO_SELECT: u8 = 0x10;
    pub const VIDEO_GET: u8 = 0x11;
    pub const EDID_READ: u8 = 0x12;
    pub const EDID_WRITE: u8 = 0x13;
    pub const EDID_LEARN: u8 = 0x14;
    pub const LED_SET: u8 = 0x20;
    pub const LED_BRIGHTNESS: u8 = 0x21;
    pub const TEXT: u8 = 0x22;
    pub const PIXELS: u8 = 0x23;
    pub const CLEAR: u8 = 0x24;
    pub const ACK: u8 = 0x81;
    pub const HELLO: u8 = 0x82;
    pub const INFO: u8 = 0x84;
    pub const UNIT_INFO: u8 = 0x85;
    pub const STATUS: u8 = 0x86;
    pub const VIDEO_STATE: u8 = 0x90;
    pub const EDID_DATA: u8 = 0x92;

    pub const fn is_reply(t: u8) -> bool {
        t & 0x80 != 0
    }
}

wire_enum! {
    pub enum AckStatus { Ok = 0, Malformed = 1, NoUnit = 2, Unsupported = 3, Busy = 4, Range = 5 }
}

wire_enum! {
    /// `UNIT_INFO.type` (vendor types, 0x80 and up, have their own [`UnitInfo::Vendor`]).
    pub enum UnitType { Video = 1, Input = 2, Indicator = 3, Display = 4 }
}

wire_enum! {
    pub enum EventKind { ButtonDown = 1, ButtonUp = 2, Encoder = 3, Axis = 4 }
}

wire_enum! {
    /// The video interface a switch unit carries.
    pub enum Interface { TypeA = 1, TypeB = 2 }
}

/// `VideoState.input` / `VIDEO_SELECT.input`: no input.
pub const NO_INPUT: u8 = 0xFF;

/// `UnitInfo::Video.caps` bits.
pub mod video_caps {
    /// The box serves an EDID to the inputs that don't have the monitor (`EDID_*` work).
    pub const EDID_EMULATION: u8 = 1 << 0;
    /// `VIDEO_SELECT` can pulse the newly selected input's HPD.
    pub const RETRAIN: u8 = 1 << 1;
}

/// `VIDEO_SELECT.flags` bits.
pub mod select_flags {
    pub const RETRAIN: u8 = 1 << 0;
}

/// `STATUS.flags` bits.
pub mod status_flags {
    /// More events are queued than this reply carries.
    pub const MORE: u8 = 1 << 0;
    /// A video unit changed state by itself (its button, a monitor plugged in or out): ask with `VIDEO_GET`.
    pub const VIDEO_CHANGED: u8 = 1 << 1;
    /// A USB-C port's power switch tripped.
    pub const FAULT: u8 = 1 << 2;
    pub const IDENTIFY: u8 = 1 << 3;
}

/// One input event, 5 bytes on the wire.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Event {
    pub unit: u8,
    pub kind: EventKind,
    pub index: u8,
    pub value: i16,
}

impl Event {
    pub const LEN: usize = 5;
    /// The most a `STATUS` carries.
    pub const MAX_PER_STATUS: usize = 16;

    pub fn write(&self, w: &mut Writer<'_>) -> Result<(), WireError> {
        w.u8(self.unit)?;
        w.u8(self.kind as u8)?;
        w.u8(self.index)?;
        w.u16(self.value as u16)
    }

    pub fn read(r: &mut Reader<'_>) -> Result<Self, WireError> {
        Ok(Self { unit: r.u8()?, kind: EventKind::try_from(r.u8()?)?, index: r.u8()?, value: r.u16()? as i16 })
    }
}

/// The events of a `STATUS`, as they came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Events<'a>(&'a [u8]);

impl<'a> Events<'a> {
    /// Events already in their wire form ([`encode_events`]); a partial record is ignored by [`Self::iter`].
    pub fn from_raw(raw: &'a [u8]) -> Self {
        Self(raw)
    }

    pub fn len(&self) -> usize {
        self.0.len() / Event::LEN
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn raw(&self) -> &'a [u8] {
        self.0
    }

    pub fn iter(&self) -> impl Iterator<Item = Result<Event, WireError>> + 'a {
        self.0.chunks(Event::LEN).map(|c| Event::read(&mut Reader::new(c)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum UnitInfo {
    Video { inputs: u8, outputs: u8, interface: Interface, caps: u8 },
    Input { buttons: u8, encoders: u8, axes: u8 },
    Indicator { leds: u8 },
    Display { cols: u8, rows: u8, width: u16, height: u16, bpp: u8 },
    /// Types 0x80 and up.
    Vendor { ty: u8 },
}

impl UnitInfo {
    pub fn type_code(&self) -> u8 {
        match self {
            UnitInfo::Video { .. } => UnitType::Video as u8,
            UnitInfo::Input { .. } => UnitType::Input as u8,
            UnitInfo::Indicator { .. } => UnitType::Indicator as u8,
            UnitInfo::Display { .. } => UnitType::Display as u8,
            UnitInfo::Vendor { ty } => *ty,
        }
    }

    fn write(&self, w: &mut Writer<'_>) -> Result<(), WireError> {
        w.u8(self.type_code())?;
        match *self {
            UnitInfo::Video { inputs, outputs, interface, caps } => {
                w.u8(inputs)?;
                w.u8(outputs)?;
                w.u8(interface as u8)?;
                w.u8(caps)
            }
            UnitInfo::Input { buttons, encoders, axes } => {
                w.u8(buttons)?;
                w.u8(encoders)?;
                w.u8(axes)
            }
            UnitInfo::Indicator { leds } => w.u8(leds),
            UnitInfo::Display { cols, rows, width, height, bpp } => {
                w.u8(cols)?;
                w.u8(rows)?;
                w.u16(width)?;
                w.u16(height)?;
                w.u8(bpp)
            }
            UnitInfo::Vendor { .. } => Ok(()),
        }
    }

    fn read(r: &mut Reader<'_>) -> Result<Self, WireError> {
        let t = r.u8()?;
        if t >= 0x80 {
            return Ok(UnitInfo::Vendor { ty: t });
        }
        Ok(match UnitType::try_from(t)? {
            UnitType::Video => UnitInfo::Video {
                inputs: r.u8()?,
                outputs: r.u8()?,
                interface: Interface::try_from(r.u8()?)?,
                caps: r.u8()?,
            },
            UnitType::Input => UnitInfo::Input { buttons: r.u8()?, encoders: r.u8()?, axes: r.u8()? },
            UnitType::Indicator => UnitInfo::Indicator { leds: r.u8()? },
            UnitType::Display => {
                UnitInfo::Display { cols: r.u8()?, rows: r.u8()?, width: r.u16()?, height: r.u16()?, bpp: r.u8()? }
            }
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct VideoState {
    pub unit: u8,
    /// [`NO_INPUT`] when none.
    pub input: u8,
    /// The monitor's HPD is high.
    pub monitor: bool,
    /// An EDID is cached (Type A).
    pub edid: bool,
    /// Bit n: input n sees HPD high.
    pub inputs_hpd: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Msg<'a> {
    Discover { prefix_len: u8, prefix: Uid },
    Assign { uid: Uid, addr: u8 },
    Release,
    GetInfo,
    GetUnit { unit: u8 },
    Poll { ack: u8 },
    Identify { seconds: u8 },
    Reset,
    VideoSelect { unit: u8, input: u8, flags: u8 },
    VideoGet { unit: u8 },
    EdidRead { unit: u8, offset: u16, len: u8 },
    EdidWrite { unit: u8, offset: u16, data: &'a [u8] },
    EdidLearn { unit: u8 },
    LedSet { unit: u8, first: u8, rgb: &'a [u8] },
    LedBrightness { unit: u8, level: u8 },
    Text { unit: u8, col: u8, row: u8, text: &'a [u8] },
    Pixels { unit: u8, x: u16, y: u16, w: u16, data: &'a [u8] },
    Clear { unit: u8 },
    Ack(AckStatus),
    Hello { uid: Uid, kind: u32, fw_version: u32, proto: u8 },
    Info { proto: u8, kind: u32, fw_version: u32, hw_rev: u8, uid: Uid, units: &'a [u8] },
    UnitInfo { unit: u8, info: UnitInfo },
    Status { flags: u8, first: u8, events: Events<'a> },
    VideoState(VideoState),
    EdidData { unit: u8, offset: u16, data: &'a [u8] },
}

impl<'a> Msg<'a> {
    pub fn ty(&self) -> u8 {
        match self {
            Msg::Discover { .. } => ty::DISCOVER,
            Msg::Assign { .. } => ty::ASSIGN,
            Msg::Release => ty::RELEASE,
            Msg::GetInfo => ty::GET_INFO,
            Msg::GetUnit { .. } => ty::GET_UNIT,
            Msg::Poll { .. } => ty::POLL,
            Msg::Identify { .. } => ty::IDENTIFY,
            Msg::Reset => ty::RESET,
            Msg::VideoSelect { .. } => ty::VIDEO_SELECT,
            Msg::VideoGet { .. } => ty::VIDEO_GET,
            Msg::EdidRead { .. } => ty::EDID_READ,
            Msg::EdidWrite { .. } => ty::EDID_WRITE,
            Msg::EdidLearn { .. } => ty::EDID_LEARN,
            Msg::LedSet { .. } => ty::LED_SET,
            Msg::LedBrightness { .. } => ty::LED_BRIGHTNESS,
            Msg::Text { .. } => ty::TEXT,
            Msg::Pixels { .. } => ty::PIXELS,
            Msg::Clear { .. } => ty::CLEAR,
            Msg::Ack(_) => ty::ACK,
            Msg::Hello { .. } => ty::HELLO,
            Msg::Info { .. } => ty::INFO,
            Msg::UnitInfo { .. } => ty::UNIT_INFO,
            Msg::Status { .. } => ty::STATUS,
            Msg::VideoState(_) => ty::VIDEO_STATE,
            Msg::EdidData { .. } => ty::EDID_DATA,
        }
    }

    /// Writes the payload (not the type); returns its length.
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        let limit = out.len().min(MAX_PAYLOAD);
        let mut w = Writer::new(&mut out[..limit]);
        match *self {
            Msg::Discover { prefix_len, prefix } => {
                w.u8(prefix_len)?;
                w.bytes(&prefix)?;
            }
            Msg::Assign { uid, addr } => {
                w.bytes(&uid)?;
                w.u8(addr)?;
            }
            Msg::Release | Msg::GetInfo | Msg::Reset => {}
            Msg::GetUnit { unit } | Msg::VideoGet { unit } | Msg::EdidLearn { unit } | Msg::Clear { unit } => {
                w.u8(unit)?
            }
            Msg::Poll { ack } => w.u8(ack)?,
            Msg::Identify { seconds } => w.u8(seconds)?,
            Msg::VideoSelect { unit, input, flags } => {
                w.u8(unit)?;
                w.u8(input)?;
                w.u8(flags)?;
            }
            Msg::EdidRead { unit, offset, len } => {
                w.u8(unit)?;
                w.u16(offset)?;
                w.u8(len)?;
            }
            Msg::EdidWrite { unit, offset, data } | Msg::EdidData { unit, offset, data } => {
                w.u8(unit)?;
                w.u16(offset)?;
                w.bytes(data)?;
            }
            Msg::LedSet { unit, first, rgb } => {
                w.u8(unit)?;
                w.u8(first)?;
                w.bytes(rgb)?;
            }
            Msg::LedBrightness { unit, level } => {
                w.u8(unit)?;
                w.u8(level)?;
            }
            Msg::Text { unit, col, row, text } => {
                w.u8(unit)?;
                w.u8(col)?;
                w.u8(row)?;
                w.bytes(text)?;
            }
            Msg::Pixels { unit, x, y, w: width, data } => {
                w.u8(unit)?;
                w.u16(x)?;
                w.u16(y)?;
                w.u16(width)?;
                w.bytes(data)?;
            }
            Msg::Ack(status) => w.u8(status as u8)?,
            Msg::Hello { uid, kind, fw_version, proto } => {
                w.bytes(&uid)?;
                w.u32(kind)?;
                w.u32(fw_version)?;
                w.u8(proto)?;
            }
            Msg::Info { proto, kind, fw_version, hw_rev, uid, units } => {
                w.u8(proto)?;
                w.u32(kind)?;
                w.u32(fw_version)?;
                w.u8(hw_rev)?;
                w.bytes(&uid)?;
                w.u8(u8::try_from(units.len()).map_err(|_| WireError::Overflow)?)?;
                w.bytes(units)?;
            }
            Msg::UnitInfo { unit, info } => {
                w.u8(unit)?;
                info.write(&mut w)?;
            }
            Msg::Status { flags, first, events } => {
                w.u8(flags)?;
                w.u8(first)?;
                w.bytes(events.raw())?;
            }
            Msg::VideoState(s) => {
                w.u8(s.unit)?;
                w.u8(s.input)?;
                w.bool(s.monitor)?;
                w.bool(s.edid)?;
                w.u8(s.inputs_hpd)?;
            }
        }
        Ok(w.len())
    }

    pub fn decode(t: u8, payload: &'a [u8]) -> Result<Self, WireError> {
        let mut r = Reader::new(payload);
        let m = match t {
            ty::DISCOVER => Msg::Discover { prefix_len: r.u8()?, prefix: r.array()? },
            ty::ASSIGN => Msg::Assign { uid: r.array()?, addr: r.u8()? },
            ty::RELEASE => Msg::Release,
            ty::GET_INFO => Msg::GetInfo,
            ty::GET_UNIT => Msg::GetUnit { unit: r.u8()? },
            ty::POLL => Msg::Poll { ack: r.u8()? },
            ty::IDENTIFY => Msg::Identify { seconds: r.u8()? },
            ty::RESET => Msg::Reset,
            ty::VIDEO_SELECT => Msg::VideoSelect { unit: r.u8()?, input: r.u8()?, flags: r.u8()? },
            ty::VIDEO_GET => Msg::VideoGet { unit: r.u8()? },
            ty::EDID_READ => Msg::EdidRead { unit: r.u8()?, offset: r.u16()?, len: r.u8()? },
            ty::EDID_WRITE => Msg::EdidWrite { unit: r.u8()?, offset: r.u16()?, data: r.rest() },
            ty::EDID_LEARN => Msg::EdidLearn { unit: r.u8()? },
            ty::LED_SET => Msg::LedSet { unit: r.u8()?, first: r.u8()?, rgb: r.rest() },
            ty::LED_BRIGHTNESS => Msg::LedBrightness { unit: r.u8()?, level: r.u8()? },
            ty::TEXT => Msg::Text { unit: r.u8()?, col: r.u8()?, row: r.u8()?, text: r.rest() },
            ty::PIXELS => Msg::Pixels { unit: r.u8()?, x: r.u16()?, y: r.u16()?, w: r.u16()?, data: r.rest() },
            ty::CLEAR => Msg::Clear { unit: r.u8()? },
            ty::ACK => Msg::Ack(AckStatus::try_from(r.u8()?)?),
            ty::HELLO => Msg::Hello { uid: r.array()?, kind: r.u32()?, fw_version: r.u32()?, proto: r.u8()? },
            ty::INFO => {
                let (proto, kind, fw_version, hw_rev, uid) = (r.u8()?, r.u32()?, r.u32()?, r.u8()?, r.array()?);
                let n = r.u8()? as usize;
                Msg::Info { proto, kind, fw_version, hw_rev, uid, units: r.bytes(n)? }
            }
            ty::UNIT_INFO => Msg::UnitInfo { unit: r.u8()?, info: UnitInfo::read(&mut r)? },
            ty::STATUS => {
                let (flags, first) = (r.u8()?, r.u8()?);
                let events = r.rest();
                if !events.len().is_multiple_of(Event::LEN) {
                    return Err(WireError::Truncated);
                }
                Msg::Status { flags, first, events: Events(events) }
            }
            ty::VIDEO_STATE => Msg::VideoState(VideoState {
                unit: r.u8()?,
                input: r.u8()?,
                monitor: r.bool()?,
                edid: r.bool()?,
                inputs_hpd: r.u8()?,
            }),
            ty::EDID_DATA => Msg::EdidData { unit: r.u8()?, offset: r.u16()?, data: r.rest() },
            _ => return Err(WireError::Invalid),
        };
        if r.remaining() != 0 {
            return Err(WireError::Invalid);
        }
        Ok(m)
    }
}

/// `STATUS` events from a list (the device side builds them this way).
pub fn encode_events(events: &[Event], out: &mut [u8]) -> Result<usize, WireError> {
    let mut w = Writer::new(out);
    for e in events {
        e.write(&mut w)?;
    }
    Ok(w.len())
}

/// `uid` starts with the first `prefix_len` bits of `prefix` (most significant bit of byte 0 first).
pub fn uid_matches(uid: &Uid, prefix: &Uid, prefix_len: u8) -> bool {
    let bits = (prefix_len as usize).min(UID_LEN * 8);
    let (bytes, rest) = (bits / 8, bits % 8);
    if uid[..bytes] != prefix[..bytes] {
        return false;
    }
    if rest == 0 {
        return true;
    }
    let mask = 0xFFu8 << (8 - rest);
    uid[bytes] & mask == prefix[bytes] & mask
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(m: Msg<'_>) {
        let mut buf = [0u8; MAX_PAYLOAD];
        let n = m.encode(&mut buf).unwrap();
        assert_eq!(Msg::decode(m.ty(), &buf[..n]).unwrap(), m, "{m:?}");
        assert_eq!(ty::is_reply(m.ty()), matches!(m.ty(), 0x80..=0xFF));
    }

    #[test]
    fn every_message_roundtrips() {
        let uid = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
        let mut ev = [0u8; 10];
        let n = encode_events(
            &[
                Event { unit: 1, kind: EventKind::ButtonDown, index: 0, value: 0 },
                Event { unit: 1, kind: EventKind::Encoder, index: 2, value: -3 },
            ],
            &mut ev,
        )
        .unwrap();
        for m in [
            Msg::Discover { prefix_len: 9, prefix: uid },
            Msg::Assign { uid, addr: 5 },
            Msg::Release,
            Msg::GetInfo,
            Msg::GetUnit { unit: 2 },
            Msg::Poll { ack: 200 },
            Msg::Identify { seconds: 5 },
            Msg::Reset,
            Msg::VideoSelect { unit: 0, input: 2, flags: select_flags::RETRAIN },
            Msg::VideoGet { unit: 0 },
            Msg::EdidRead { unit: 0, offset: 128, len: 64 },
            Msg::EdidWrite { unit: 0, offset: 0, data: &[0, 0xFF, 0xFF] },
            Msg::EdidLearn { unit: 0 },
            Msg::LedSet { unit: 2, first: 0, rgb: &[1, 2, 3] },
            Msg::LedBrightness { unit: 2, level: 40 },
            Msg::Text { unit: 3, col: 1, row: 0, text: "PC 1".as_bytes() },
            Msg::Pixels { unit: 3, x: 1, y: 2, w: 8, data: &[0xAA] },
            Msg::Clear { unit: 3 },
            Msg::Ack(AckStatus::NoUnit),
            Msg::Hello { uid, kind: super::super::kind::TYPE_B_BOX, fw_version: 0x000143, proto: 1 },
            Msg::Info { proto: 1, kind: 3, fw_version: 4, hw_rev: 1, uid, units: &[1, 2, 3] },
            Msg::UnitInfo {
                unit: 0,
                info: UnitInfo::Video { inputs: 3, outputs: 1, interface: Interface::TypeB, caps: video_caps::RETRAIN },
            },
            Msg::UnitInfo { unit: 1, info: UnitInfo::Input { buttons: 1, encoders: 0, axes: 0 } },
            Msg::UnitInfo { unit: 2, info: UnitInfo::Indicator { leds: 1 } },
            Msg::UnitInfo { unit: 3, info: UnitInfo::Display { cols: 16, rows: 2, width: 0, height: 0, bpp: 0 } },
            Msg::UnitInfo { unit: 4, info: UnitInfo::Vendor { ty: 0x90 } },
            Msg::Status { flags: status_flags::MORE, first: 7, events: Events(&ev[..n]) },
            Msg::VideoState(VideoState { unit: 0, input: NO_INPUT, monitor: true, edid: false, inputs_hpd: 5 }),
            Msg::EdidData { unit: 0, offset: 64, data: &[1, 2] },
        ] {
            roundtrip(m);
        }
    }

    #[test]
    fn status_events_decode() {
        let list = [
            Event { unit: 1, kind: EventKind::ButtonUp, index: 3, value: 0 },
            Event { unit: 1, kind: EventKind::Axis, index: 0, value: -32000 },
        ];
        let mut payload = [0u8; 12];
        let n = encode_events(&list, &mut payload[2..]).unwrap();
        let Msg::Status { events, .. } = Msg::decode(ty::STATUS, &payload[..2 + n]).unwrap() else { panic!() };
        let got: std::vec::Vec<Event> = events.iter().map(|e| e.unwrap()).collect();
        assert_eq!(got, list);
    }

    #[test]
    fn trailing_bytes_and_unknown_types_are_rejected() {
        assert_eq!(Msg::decode(ty::GET_INFO, &[0]), Err(WireError::Invalid));
        assert_eq!(Msg::decode(0x7F, &[]), Err(WireError::Invalid));
        assert_eq!(Msg::decode(ty::STATUS, &[0, 0, 1, 2]), Err(WireError::Truncated));
    }

    #[test]
    fn prefixes() {
        let uid = [0b1011_0000, 0xFF, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let mut p = [0u8; UID_LEN];
        assert!(uid_matches(&uid, &p, 0));
        p[0] = 0b1000_0000;
        assert!(uid_matches(&uid, &p, 1));
        assert!(uid_matches(&uid, &p, 2)); // "10" and "10"
        assert!(!uid_matches(&uid, &p, 3)); // "101" and "100"
        p[0] = 0b1011_0000;
        p[1] = 0xFF;
        assert!(uid_matches(&uid, &p, 16));
        assert!(uid_matches(&uid, &uid, 96));
    }
}
