//! The USB interface of every device on the LINK chain (link-protocol.md §3–§5).
//!
//! One vendor HID interface (usage page [`USAGE_PAGE`], usage [`USAGE`]), 64-byte reports both ways:
//! `op u8 | id u8 | seg u8 | len u8 | data[60]`. A message longer than 60 bytes spans several reports with the same
//! `op` and `id`: `seg` counts them from 0, and bit 7 marks the last. A reply has `op | 0x80` and the request's `id`.
//! A device sends every message whole: the reports of two messages never interleave.
//!
//! | `op` | master → device | device → master |
//! |---|---|---|
//! | `INFO` | — | the device's own [`Info`] |
//! | `TRANSACT` | a request for the device at `hop` ([`Transact`]) | its [`Answer`] |
//! | `DFU` | `magic` | `status`, then the ROM's USB DFU (only the device a PC is plugged into) |
//! | `NOTIFY` | never | unsolicited: the device at `hop` wants a `POLL` ([`Notify`]) |

use super::{MAX_HOPS, MAX_PAYLOAD, Uid};
use crate::wire::{Reader, WireError, Writer, wire_enum};

/// pid.codes test VID:PID until a PID is allocated, next to the KVM's own 0x0001 (software.md §12).
pub const VID: u16 = 0x1209;
pub const PID: u16 = 0x0002;
pub const USAGE_PAGE: u16 = crate::ctrl::USAGE_PAGE;
/// The KVM's control interface is usage 1 on the same page.
pub const USAGE: u16 = 0x0002;
/// `iInterface` (matched by the Linux udev rule, like the KVM's control interface).
pub const INTERFACE_STRING: &str = "OpenDynKVM Box";
pub const MANUFACTURER: &str = "OpenDynKVM";

pub const REPORT_LEN: usize = 64;
const HEADER: usize = 4;

/// The interface's HID report descriptor: one 64-byte input and one 64-byte output report, no report ID.
pub const REPORT_DESCRIPTOR: [u8; 25] = [
    0x06, (USAGE_PAGE & 0xFF) as u8, (USAGE_PAGE >> 8) as u8, // Usage Page (vendor 0xFF4B)
    0x09, USAGE as u8, // Usage (2)
    0xA1, 0x01, // Collection (Application)
    0x09, 0x01, //   Usage (1)
    0x15, 0x00, //   Logical Minimum (0)
    0x26, 0xFF, 0x00, //   Logical Maximum (255)
    0x75, 0x08, //   Report Size (8)
    0x95, REPORT_LEN as u8, //   Report Count (64)
    0x81, 0x02, //   Input (Data, Variable, Absolute)
    0x09, 0x01, //   Usage (1)
    0x91, 0x02, //   Output (Data, Variable, Absolute), same size and count
    0xC0, // End Collection
];
pub const CHUNK: usize = REPORT_LEN - HEADER;
/// The longest message either way: a `TRANSACT` or its `RESULT` with a full payload.
pub const MAX_MESSAGE: usize = 2 + MAX_PAYLOAD;
const LAST: u8 = 0x80;

/// `DFU.magic`: "LOAD".
pub const DFU_MAGIC: u32 = 0x4C4F_4144;

/// The product string per `INFO.kind`.
pub fn product_string(kind: u32) -> &'static str {
    match kind {
        super::kind::TYPE_A_BOX => "OpenDynKVM Box (Type A)",
        super::kind::TYPE_B_BOX => "OpenDynKVM Box (Type B)",
        _ => "OpenDynKVM Box",
    }
}

pub mod op {
    /// → `INFO` reply: the device itself, whatever is behind it.
    pub const INFO: u8 = 0x01;
    /// A request for the device at `hop`: `hop u8 | type u8 | payload`. → `RESULT`.
    pub const TRANSACT: u8 = 0x02;
    /// `magic u32` = [`super::DFU_MAGIC`]: the device acknowledges, leaves USB, and starts its ROM's USB DFU on its
    /// upstream port (the only way its firmware is updated). Never forwarded.
    pub const DFU: u8 = 0x03;
    /// Device → master only, unsolicited, `id` 0: `hop u8 | flags u8`.
    pub const NOTIFY: u8 = 0x04;
    pub const REPLY: u8 = 0x80;
}

wire_enum! {
    /// `RESULT.status`.
    pub enum Status {
        /// The reply follows.
        Ok = 0,
        /// A device on the way, or the one addressed, didn't answer within its time ([`super::reply_timeout_ms`]).
        NoReply = 1,
        /// The chain ends before `hop`: nothing on the last device's downstream port, or something that isn't a
        /// LINK device.
        NoDevice = 2,
        /// Malformed, or `hop` beyond [`MAX_HOPS`].
        BadRequest = 3,
        /// The device is busy with another request (a second master).
        Busy = 4,
    }
}

/// `INFO` reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Info {
    /// `ext::PROTOCOL_VERSION` of the device.
    pub proto: u8,
    pub kind: u32,
    pub fw_version: u32,
    pub hw_rev: u8,
    pub uid: Uid,
}

impl Info {
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        let mut w = Writer::new(out);
        w.u8(self.proto)?;
        w.u32(self.kind)?;
        w.u32(self.fw_version)?;
        w.u8(self.hw_rev)?;
        w.bytes(&self.uid)?;
        Ok(w.len())
    }

    pub fn decode(b: &[u8]) -> Result<Self, WireError> {
        let mut r = Reader::new(b);
        Ok(Self { proto: r.u8()?, kind: r.u32()?, fw_version: r.u32()?, hw_rev: r.u8()?, uid: r.array()? })
    }
}

/// `TRANSACT`: a request for the device `hop` steps down the chain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Transact<'a> {
    pub hop: u8,
    pub ty: u8,
    pub payload: &'a [u8],
}

impl<'a> Transact<'a> {
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        if self.payload.len() > MAX_PAYLOAD {
            return Err(WireError::Overflow);
        }
        let mut w = Writer::new(out);
        w.u8(self.hop)?;
        w.u8(self.ty)?;
        w.bytes(self.payload)?;
        Ok(w.len())
    }

    pub fn decode(b: &'a [u8]) -> Result<Self, WireError> {
        let mut r = Reader::new(b);
        let (hop, ty) = (r.u8()?, r.u8()?);
        let payload = r.rest();
        if payload.len() > MAX_PAYLOAD || hop > MAX_HOPS {
            return Err(WireError::Invalid);
        }
        Ok(Self { hop, ty, payload })
    }

    /// The request as this device passes it to the one behind it; `None` when it is for this device.
    pub fn forwarded(&self) -> Option<Self> {
        (self.hop > 0).then(|| Self { hop: self.hop - 1, ..*self })
    }
}

/// `RESULT`: `status u8 | type u8 | payload`; with a status other than `Ok`, type 0 and no payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Answer<'a> {
    pub status: Status,
    pub ty: u8,
    pub payload: &'a [u8],
}

impl<'a> Answer<'a> {
    pub const fn failed(status: Status) -> Self {
        Self { status, ty: 0, payload: &[] }
    }

    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        if self.payload.len() > MAX_PAYLOAD {
            return Err(WireError::Overflow);
        }
        let mut w = Writer::new(out);
        w.u8(self.status as u8)?;
        w.u8(self.ty)?;
        w.bytes(self.payload)?;
        Ok(w.len())
    }

    pub fn decode(b: &'a [u8]) -> Result<Self, WireError> {
        let mut r = Reader::new(b);
        let (status, ty) = (Status::try_from(r.u8()?)?, r.u8()?);
        let payload = r.rest();
        if payload.len() > MAX_PAYLOAD {
            return Err(WireError::Invalid);
        }
        Ok(Self { status, ty, payload })
    }
}

/// `NOTIFY`: the device at `hop` has something for the master (`STATUS.flags` bits, plus queued events as
/// [`super::msg::status_flags::MORE`]). The master answers with a `POLL` to that hop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Notify {
    pub hop: u8,
    pub flags: u8,
}

impl Notify {
    pub const LEN: usize = 2;

    pub fn encode(&self) -> [u8; Self::LEN] {
        [self.hop, self.flags]
    }

    pub fn decode(b: &[u8]) -> Result<Self, WireError> {
        match *b {
            [hop, flags] if hop <= MAX_HOPS => Ok(Self { hop, flags }),
            [_, _] => Err(WireError::Invalid),
            _ => Err(WireError::Truncated),
        }
    }

    /// The notification as the device before this one passes it on; `None` past [`MAX_HOPS`].
    pub fn forwarded(&self) -> Option<Self> {
        (self.hop < MAX_HOPS).then_some(Self { hop: self.hop + 1, flags: self.flags })
    }
}

/// The reports that carry a message.
pub fn reports(op: u8, id: u8, msg: &[u8]) -> impl Iterator<Item = [u8; REPORT_LEN]> + '_ {
    let n = msg.len().div_ceil(CHUNK).max(1);
    (0..n).map(move |k| {
        let part = &msg[(k * CHUNK).min(msg.len())..((k + 1) * CHUNK).min(msg.len())];
        let mut r = [0u8; REPORT_LEN];
        r[0] = op;
        r[1] = id;
        r[2] = k as u8 | if k + 1 == n { LAST } else { 0 };
        r[3] = part.len() as u8;
        r[HEADER..HEADER + part.len()].copy_from_slice(part);
        r
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum AssembleError {
    /// A report out of order, or a new message's first report: the old one is dropped.
    Sequence,
    TooLong,
    Malformed,
}

/// A whole message: `(op, id, bytes)`.
pub type Message<'a> = (u8, u8, &'a [u8]);

/// Puts a message back together from its reports.
pub struct Assembler {
    buf: [u8; MAX_MESSAGE],
    len: usize,
    op: u8,
    id: u8,
    next: u8,
}

impl Assembler {
    pub const fn new() -> Self {
        Self { buf: [0; MAX_MESSAGE], len: 0, op: 0, id: 0, next: 0 }
    }

    /// Adds a report; returns `(op, id, message)` with the last one.
    pub fn push(&mut self, report: &[u8]) -> Result<Option<Message<'_>>, AssembleError> {
        if report.len() < HEADER || report[3] as usize > CHUNK || HEADER + report[3] as usize > report.len() {
            return Err(AssembleError::Malformed);
        }
        let (op, id, seg, n) = (report[0], report[1], report[2], report[3] as usize);
        let index = seg & !LAST;
        if index == 0 {
            self.op = op;
            self.id = id;
            self.len = 0;
            self.next = 0;
        } else if index != self.next || op != self.op || id != self.id {
            self.next = 0;
            return Err(AssembleError::Sequence);
        }
        if self.len + n > MAX_MESSAGE {
            self.next = 0;
            return Err(AssembleError::TooLong);
        }
        self.buf[self.len..self.len + n].copy_from_slice(&report[HEADER..HEADER + n]);
        self.len += n;
        self.next = index + 1;
        if seg & LAST != 0 {
            self.next = 0;
            return Ok(Some((self.op, self.id, &self.buf[..self.len])));
        }
        Ok(None)
    }
}

impl Default for Assembler {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_their_reports() {
        for len in [0usize, 1, 59, 60, 61, 120, 121, MAX_MESSAGE] {
            let msg: std::vec::Vec<u8> = (0..len).map(|i| (i * 31 % 251) as u8).collect();
            let mut asm = Assembler::new();
            let mut out = None;
            let reports: std::vec::Vec<_> = reports(op::TRANSACT, 9, &msg).collect();
            assert_eq!(reports.len(), len.div_ceil(CHUNK).max(1));
            for (k, r) in reports.iter().enumerate() {
                let got = asm.push(r).unwrap();
                assert_eq!(got.is_some(), k + 1 == reports.len());
                if let Some((o, i, m)) = got {
                    out = Some((o, i, m.to_vec()));
                }
            }
            assert_eq!(out, Some((op::TRANSACT, 9, msg)));
        }
        assert!(MAX_MESSAGE <= 3 * CHUNK, "a full message fits in three reports");
    }

    #[test]
    fn a_lost_report_is_noticed() {
        let msg = [7u8; 130];
        let r: std::vec::Vec<_> = reports(op::TRANSACT, 1, &msg).collect();
        let mut asm = Assembler::new();
        asm.push(&r[0]).unwrap();
        assert_eq!(asm.push(&r[2]), Err(AssembleError::Sequence));
        // a fresh message after that goes through
        let m2: std::vec::Vec<_> = reports(op::INFO, 2, &[]).collect();
        assert_eq!(asm.push(&m2[0]).unwrap(), Some((op::INFO, 2, &[][..])));
    }

    #[test]
    fn requests_answers_and_notifications() {
        let mut b = [0u8; MAX_MESSAGE];
        let t = Transact { hop: 2, ty: 0x10, payload: &[0, 2, 1] };
        let n = t.encode(&mut b).unwrap();
        assert_eq!(Transact::decode(&b[..n]).unwrap(), t);
        // one hop per device on the way
        let t1 = t.forwarded().unwrap();
        assert_eq!((t1.hop, t1.ty, t1.payload), (1, 0x10, &[0u8, 2, 1][..]));
        assert_eq!(t1.forwarded().unwrap().forwarded(), None);
        // a hop beyond the longest chain, and a payload too long, are refused
        assert_eq!(Transact::decode(&[MAX_HOPS + 1, 0x04]), Err(WireError::Invalid));
        assert!(Transact { hop: 0, ty: 4, payload: &[0; MAX_PAYLOAD + 1] }.encode(&mut b).is_err());

        let a = Answer { status: Status::Ok, ty: 0x90, payload: &[0, 1, 1, 0, 1] };
        let n = a.encode(&mut b).unwrap();
        assert_eq!(Answer::decode(&b[..n]).unwrap(), a);
        let n = Answer::failed(Status::NoDevice).encode(&mut b).unwrap();
        assert_eq!(&b[..n], &[Status::NoDevice as u8, 0]);
        assert_eq!(Answer::decode(&[9, 0]), Err(WireError::Invalid));

        let note = Notify { hop: 0, flags: 1 };
        assert_eq!(Notify::decode(&note.encode()).unwrap(), note);
        assert_eq!(note.forwarded(), Some(Notify { hop: 1, flags: 1 }));
        assert_eq!(Notify { hop: MAX_HOPS, flags: 0 }.forwarded(), None);
        assert_eq!(Notify::decode(&[1]), Err(WireError::Truncated));

        let info = Info { proto: super::super::PROTOCOL_VERSION, kind: super::super::kind::TYPE_A_BOX, fw_version: 3, hw_rev: 2, uid: [4; 12] };
        let n = info.encode(&mut b).unwrap();
        assert_eq!(Info::decode(&b[..n]).unwrap(), info);
        assert_eq!(product_string(info.kind), "OpenDynKVM Box (Type A)");
    }
}
