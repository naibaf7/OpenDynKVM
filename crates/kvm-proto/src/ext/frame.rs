//! Frames on the bus (link-protocol.md §2): `COBS(dst | src | ctl | type | payload | crc16) 0x00`.

use super::MAX_PAYLOAD;
use super::cobs::{self, max_encoded_len};
use crate::crc::crc16;

pub const HEADER: usize = 4;
pub const CRC_LEN: usize = 2;
/// Largest frame before COBS.
pub const MAX_RAW: usize = HEADER + MAX_PAYLOAD + CRC_LEN;
/// Largest frame on the wire, delimiter included.
pub const MAX_WIRE: usize = max_encoded_len(MAX_RAW) + 1;

/// `ctl` bits.
pub mod ctl {
    /// The request's sequence number, echoed by its reply.
    pub const SEQ: u8 = 0x0F;
    /// The frame is a reply.
    pub const REPLY: u8 = 0x80;

    pub const fn request(seq: u8) -> u8 {
        seq & SEQ
    }

    pub const fn reply(seq: u8) -> u8 {
        (seq & SEQ) | REPLY
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum FrameError {
    /// Not valid COBS (line noise, two senders at once).
    Cobs,
    /// Shorter than a header and a CRC.
    Short,
    Crc,
    /// Longer than [`MAX_WIRE`] before a delimiter, or the payload doesn't fit.
    Overflow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Frame<'a> {
    pub dst: u8,
    pub src: u8,
    pub ctl: u8,
    pub ty: u8,
    pub payload: &'a [u8],
}

impl<'a> Frame<'a> {
    pub fn seq(&self) -> u8 {
        self.ctl & ctl::SEQ
    }

    pub fn is_reply(&self) -> bool {
        self.ctl & ctl::REPLY != 0
    }

    /// Writes the frame as it goes on the wire, delimiter included; returns its length.
    pub fn encode(&self, out: &mut [u8]) -> Result<usize, FrameError> {
        if self.payload.len() > MAX_PAYLOAD {
            return Err(FrameError::Overflow);
        }
        let mut raw = [0u8; MAX_RAW];
        raw[..HEADER].copy_from_slice(&[self.dst, self.src, self.ctl, self.ty]);
        let end = HEADER + self.payload.len();
        raw[HEADER..end].copy_from_slice(self.payload);
        let crc = crc16(&raw[..end]);
        raw[end..end + CRC_LEN].copy_from_slice(&crc.to_le_bytes());
        let n = cobs::encode(&raw[..end + CRC_LEN], out).map_err(|_| FrameError::Overflow)?;
        *out.get_mut(n).ok_or(FrameError::Overflow)? = 0;
        Ok(n + 1)
    }

    /// A frame from its COBS-decoded bytes (CRC included).
    pub fn parse(raw: &'a [u8]) -> Result<Self, FrameError> {
        if raw.len() < HEADER + CRC_LEN {
            return Err(FrameError::Short);
        }
        let end = raw.len() - CRC_LEN;
        if crc16(&raw[..end]) != u16::from_le_bytes([raw[end], raw[end + 1]]) {
            return Err(FrameError::Crc);
        }
        Ok(Self { dst: raw[0], src: raw[1], ctl: raw[2], ty: raw[3], payload: &raw[HEADER..end] })
    }
}

/// What a byte did to the [`Receiver`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum RxEvent {
    /// Inside a frame (or idle).
    None,
    /// A good frame ended: [`Receiver::frame`] has it until the next byte.
    Frame,
    /// Something ended that isn't a good frame. On the master during discovery: a collision.
    Error(FrameError),
}

/// Collects bytes up to each `0x00` and checks what came.
pub struct Receiver {
    wire: [u8; MAX_WIRE],
    len: usize,
    overflow: bool,
    raw: [u8; MAX_RAW],
    raw_len: usize,
}

impl Receiver {
    pub const fn new() -> Self {
        Self { wire: [0; MAX_WIRE], len: 0, overflow: false, raw: [0; MAX_RAW], raw_len: 0 }
    }

    /// Bytes have arrived since the last delimiter (a frame is under way, or noise).
    pub fn busy(&self) -> bool {
        self.len > 0 || self.overflow
    }

    /// Drops a partial frame (after a timeout, or when the line was the device's own).
    pub fn reset(&mut self) {
        self.len = 0;
        self.overflow = false;
    }

    pub fn push(&mut self, b: u8) -> RxEvent {
        if b != 0 {
            if self.len < self.wire.len() {
                self.wire[self.len] = b;
                self.len += 1;
            } else {
                self.overflow = true;
            }
            return RxEvent::None;
        }
        let (len, overflow) = (self.len, self.overflow);
        self.reset();
        if overflow {
            return RxEvent::Error(FrameError::Overflow);
        }
        if len == 0 {
            return RxEvent::None; // back-to-back delimiters: idle
        }
        match cobs::decode(&self.wire[..len], &mut self.raw) {
            Ok(n) => {
                self.raw_len = n;
                match Frame::parse(&self.raw[..n]) {
                    Ok(_) => RxEvent::Frame,
                    Err(e) => RxEvent::Error(e),
                }
            }
            Err(_) => RxEvent::Error(FrameError::Cobs),
        }
    }

    /// The frame the last [`RxEvent::Frame`] reported.
    pub fn frame(&self) -> Option<Frame<'_>> {
        Frame::parse(&self.raw[..self.raw_len]).ok()
    }
}

impl Default for Receiver {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_through_the_receiver() {
        let payload: std::vec::Vec<u8> = (0..MAX_PAYLOAD as u32).map(|i| (i % 5) as u8).collect();
        let f = Frame { dst: 0x12, src: 0, ctl: ctl::request(9), ty: 0x10, payload: &payload };
        let mut wire = [0u8; MAX_WIRE];
        let n = f.encode(&mut wire).unwrap();
        assert!(n <= MAX_WIRE);
        assert_eq!(wire[n - 1], 0);
        assert!(!wire[..n - 1].contains(&0));
        let mut rx = Receiver::new();
        // noise and a stray delimiter first: the receiver resynchronises
        for &b in &[0x55u8, 0xAA, 0x00] {
            rx.push(b);
        }
        let mut last = RxEvent::None;
        for &b in &wire[..n] {
            last = rx.push(b);
        }
        assert_eq!(last, RxEvent::Frame);
        assert_eq!(rx.frame(), Some(f));
        assert_eq!(rx.frame().unwrap().seq(), 9);
    }

    #[test]
    fn corruption_is_caught() {
        let f = Frame { dst: 1, src: 0, ctl: 3, ty: 6, payload: &[7, 0, 8] };
        let mut wire = [0u8; MAX_WIRE];
        let n = f.encode(&mut wire).unwrap();
        for i in 0..n - 1 {
            for bit in 0..8 {
                let mut bad = wire;
                bad[i] ^= 1 << bit;
                if bad[i] == 0 {
                    continue; // a new delimiter: two short frames, both rejected below anyway
                }
                let mut rx = Receiver::new();
                let mut got = RxEvent::None;
                for &b in &bad[..n] {
                    got = rx.push(b);
                }
                assert_ne!(got, RxEvent::Frame, "flip of bit {bit} in byte {i} went through");
            }
        }
    }

    #[test]
    fn oversized_input_is_an_error() {
        let mut rx = Receiver::new();
        for _ in 0..MAX_WIRE + 10 {
            rx.push(0x42);
        }
        assert_eq!(rx.push(0), RxEvent::Error(FrameError::Overflow));
        assert!(!rx.busy());
    }
}
