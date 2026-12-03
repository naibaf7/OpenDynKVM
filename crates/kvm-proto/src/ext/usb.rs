//! A switch box's own USB interface (link-protocol.md §11): with a PC on its port A the box is a USB device and the
//! master of the LINK bus behind its port B, and the KVM software drives that chain through it with the same
//! messages the KVM would send.
//!
//! One vendor HID interface (usage page [`USAGE_PAGE`], usage [`USAGE`]), 64-byte reports both ways:
//! `op u8 | id u8 | seg u8 | len u8 | data[60]`. A message longer than 60 bytes spans several reports with the same
//! `op` and `id`: `seg` counts them from 0, and bit 7 marks the last. A reply has `op | 0x80` and the request's `id`.

use super::{MAX_PAYLOAD, UID_LEN, Uid};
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
/// The longest message either way (a `RESULT` with every `HELLO` of a discovery round).
pub const MAX_MESSAGE: usize = 512;
const LAST: u8 = 0x80;

/// The bridge's own version, in `INFO`; raised with every change of this module.
pub const BRIDGE_VERSION: u8 = 1;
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
    /// → `INFO` reply.
    pub const INFO: u8 = 0x01;
    /// A LINK request to send as master: `dst u8 | type u8 | payload`. → `RESULT`.
    pub const TRANSACT: u8 = 0x02;
    /// `magic u32` = [`super::DFU_MAGIC`]: the box acknowledges, leaves the bus and USB, and starts its ROM's USB DFU
    /// on port A (the only way its firmware is updated).
    pub const DFU: u8 = 0x03;
    pub const REPLY: u8 = 0x80;
}

wire_enum! {
    /// `RESULT.status`.
    pub enum Status {
        /// The replies follow (none for a broadcast other than `DISCOVER`).
        Ok = 0,
        /// No reply after the retries.
        NoReply = 1,
        /// `DISCOVER`: line activity without a clean frame (two devices in one slot). Clean `HELLO`s may follow.
        Collision = 2,
        BadRequest = 3,
        Busy = 4,
    }
}

/// The box itself as the target of a `TRANSACT`: its own units, answered as a device on the bus would.
pub const LOCAL: u8 = super::addr::MASTER;

/// `INFO` reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Info {
    /// `ext::PROTOCOL_VERSION` of the box.
    pub proto: u8,
    pub bridge: u8,
    pub kind: u32,
    pub fw_version: u32,
    pub hw_rev: u8,
    pub uid: Uid,
}

impl Info {
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        let mut w = Writer::new(out);
        w.u8(self.proto)?;
        w.u8(self.bridge)?;
        w.u32(self.kind)?;
        w.u32(self.fw_version)?;
        w.u8(self.hw_rev)?;
        w.bytes(&self.uid)?;
        Ok(w.len())
    }

    pub fn decode(b: &[u8]) -> Result<Self, WireError> {
        let mut r = Reader::new(b);
        Ok(Self { proto: r.u8()?, bridge: r.u8()?, kind: r.u32()?, fw_version: r.u32()?, hw_rev: r.u8()?, uid: r.array()? })
    }
}

/// `TRANSACT` request: one LINK frame without what the box fills in (`src`, `ctl`, the CRC).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Transact<'a> {
    pub dst: u8,
    pub ty: u8,
    pub payload: &'a [u8],
}

impl<'a> Transact<'a> {
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, WireError> {
        if self.payload.len() > MAX_PAYLOAD {
            return Err(WireError::Overflow);
        }
        let mut w = Writer::new(out);
        w.u8(self.dst)?;
        w.u8(self.ty)?;
        w.bytes(self.payload)?;
        Ok(w.len())
    }

    pub fn decode(b: &'a [u8]) -> Result<Self, WireError> {
        let mut r = Reader::new(b);
        let (dst, ty) = (r.u8()?, r.u8()?);
        let payload = r.rest();
        if payload.len() > MAX_PAYLOAD {
            return Err(WireError::Overflow);
        }
        Ok(Self { dst, ty, payload })
    }
}

/// One reply frame in a `RESULT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Reply<'a> {
    pub src: u8,
    pub ty: u8,
    pub payload: &'a [u8],
}

/// Builds a `RESULT`: `status u8 | count u8 | count x (len u8 | src u8 | type u8 | payload[len])`.
pub struct ResultWriter<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> ResultWriter<'a> {
    pub fn new(buf: &'a mut [u8], status: Status) -> Self {
        buf[0] = status as u8;
        buf[1] = 0;
        Self { buf, len: 2 }
    }

    pub fn set_status(&mut self, status: Status) {
        self.buf[0] = status as u8;
    }

    /// Adds a reply; false when it doesn't fit (the caller then reports what it has).
    pub fn push(&mut self, r: &Reply<'_>) -> bool {
        let need = 3 + r.payload.len();
        if self.len + need > self.buf.len() || r.payload.len() > MAX_PAYLOAD || self.buf[1] == u8::MAX {
            return false;
        }
        let b = &mut self.buf[self.len..self.len + need];
        b[0] = r.payload.len() as u8;
        b[1] = r.src;
        b[2] = r.ty;
        b[3..].copy_from_slice(r.payload);
        self.len += need;
        self.buf[1] += 1;
        true
    }

    pub fn finish(self) -> usize {
        self.len
    }
}

/// Reads a `RESULT`.
pub fn read_result(b: &[u8]) -> Result<(Status, impl Iterator<Item = Result<Reply<'_>, WireError>>), WireError> {
    let mut r = Reader::new(b);
    let status = Status::try_from(r.u8()?)?;
    let count = r.u8()?;
    let mut rest = Reader::new(r.rest());
    Ok((
        status,
        (0..count).map(move |_| {
            let n = rest.u8()? as usize;
            let (src, ty) = (rest.u8()?, rest.u8()?);
            Ok(Reply { src, ty, payload: rest.bytes(n)? })
        }),
    ))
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

const _: () = assert!(UID_LEN == 12);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_survive_their_reports() {
        for len in [0usize, 1, 59, 60, 61, 120, 121, 300, MAX_MESSAGE] {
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
    }

    #[test]
    fn a_lost_report_is_noticed() {
        let msg = [7u8; 150];
        let r: std::vec::Vec<_> = reports(op::TRANSACT, 1, &msg).collect();
        let mut asm = Assembler::new();
        asm.push(&r[0]).unwrap();
        assert_eq!(asm.push(&r[2]), Err(AssembleError::Sequence));
        // a fresh message after that goes through
        let m2: std::vec::Vec<_> = reports(op::INFO, 2, &[]).collect();
        assert_eq!(asm.push(&m2[0]).unwrap(), Some((op::INFO, 2, &[][..])));
    }

    #[test]
    fn results_and_requests() {
        let mut buf = [0u8; MAX_MESSAGE];
        let mut w = ResultWriter::new(&mut buf, Status::Ok);
        assert!(w.push(&Reply { src: 0x7E, ty: 0x82, payload: &[1; 21] }));
        assert!(w.push(&Reply { src: 0x7E, ty: 0x82, payload: &[2; 21] }));
        w.set_status(Status::Collision);
        let n = w.finish();
        let (status, replies) = read_result(&buf[..n]).unwrap();
        assert_eq!(status, Status::Collision);
        let replies: std::vec::Vec<_> = replies.map(|r| r.unwrap()).collect();
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[1].payload, &[2; 21]);

        let t = Transact { dst: 5, ty: 0x10, payload: &[0, 2, 1] };
        let mut b = [0u8; 16];
        let n = t.encode(&mut b).unwrap();
        assert_eq!(Transact::decode(&b[..n]).unwrap(), t);

        let info = Info { proto: 1, bridge: BRIDGE_VERSION, kind: super::super::kind::TYPE_A_BOX, fw_version: 3, hw_rev: 1, uid: [4; 12] };
        assert!(info.encode(&mut b).is_err(), "16 bytes are too few for INFO");
        let mut big = [0u8; 32];
        let n = info.encode(&mut big).unwrap();
        assert_eq!(Info::decode(&big[..n]).unwrap(), info);
        assert_eq!(product_string(info.kind), "OpenDynKVM Box (Type A)");
    }
}
