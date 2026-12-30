//! SDP's server side (Core 5.4, Vol 3, Part B), as little as a pad needs. A pad that reconnects to its host opens SDP
//! (PSM 1) before anything else, and the 5 series hung up within 150 ms when the module refused it (2026-11-25): a host
//! is expected to answer. Two records, the SDP server's own and a Device ID record (PnP Information, the module's USB
//! vendor and product), and the three requests answered from them: service search, service attribute, service search
//! attribute. Without continuation: both records' attributes together are some 100 bytes, and a smaller byte count
//! asked for gets the attributes that fit. On the ESP32-S31 port two more ([`Server::audio`]): a phone looks for the
//! audio sink before it offers its sound, a headset for the source.

use heapless::Vec;

/// PDU IDs.
pub mod pdu {
    pub const ERROR: u8 = 0x01;
    pub const SEARCH_REQUEST: u8 = 0x02;
    pub const SEARCH_RESPONSE: u8 = 0x03;
    pub const ATTRIBUTE_REQUEST: u8 = 0x04;
    pub const ATTRIBUTE_RESPONSE: u8 = 0x05;
    pub const SEARCH_ATTRIBUTE_REQUEST: u8 = 0x06;
    pub const SEARCH_ATTRIBUTE_RESPONSE: u8 = 0x07;
}

/// Error codes.
mod error {
    pub const INVALID_HANDLE: u16 = 0x0002;
    pub const INVALID_SYNTAX: u16 = 0x0003;
}

/// UUIDs (16-bit, on Bluetooth's base UUID).
mod uuid {
    pub const SDP: u16 = 0x0001;
    pub const RFCOMM: u16 = 0x0003;
    pub const AVDTP: u16 = 0x0019;
    pub const L2CAP: u16 = 0x0100;
    pub const SDP_SERVER: u16 = 0x1000;
    pub const PUBLIC_BROWSE_ROOT: u16 = 0x1002;
    pub const AUDIO_SOURCE: u16 = 0x110A;
    pub const AUDIO_SINK: u16 = 0x110B;
    pub const ADVANCED_AUDIO: u16 = 0x110D;
    pub const HANDS_FREE: u16 = 0x111E;
    pub const HANDS_FREE_GATEWAY: u16 = 0x111F;
    pub const GENERIC_AUDIO: u16 = 0x1203;
    pub const PNP_INFORMATION: u16 = 0x1200;
}

/// Record handles.
const SERVER_HANDLE: u32 = 0x0000_0000;
const DEVICE_ID_HANDLE: u32 = 0x0001_0000;
const SINK_HANDLE: u32 = 0x0001_0001;
const SOURCE_HANDLE: u32 = 0x0001_0002;
const GATEWAY_HANDLE: u32 = 0x0001_0003;
/// How many records there are at most.
const RECORDS: usize = 5;
/// The RFCOMM channel of the KVM's audio gateway (`hfp`).
pub const GATEWAY_CHANNEL: u8 = 1;

/// The room a pad's answers need: both records whole, with the PDU header. And with the sound records: all five.
pub const MAX_RESPONSE: usize = 160;
pub const MAX_RESPONSE_AUDIO: usize = 400;

/// The server: the Device ID record's values, and whether the KVM has sound for Classic devices and takes theirs
/// (A2DP, the ESP32-S31 port only).
#[derive(Debug, Clone, Copy)]
pub struct Server {
    pub vendor: u16,
    pub product: u16,
    pub version: u16,
    pub audio: bool,
}

/// Where an answer is written: what doesn't fit makes it fail.
struct Out<'a> {
    buf: &'a mut [u8],
    n: usize,
}

impl Out<'_> {
    fn put(&mut self, b: &[u8]) -> Option<()> {
        self.buf.get_mut(self.n..self.n + b.len())?.copy_from_slice(b);
        self.n += b.len();
        Some(())
    }

    fn put16(&mut self, v: usize) -> Option<()> {
        self.put(&(v as u16).to_be_bytes())
    }

    /// The header of a sequence of `len` bytes.
    fn sequence(&mut self, len: usize) -> Option<()> {
        if len < 256 {
            self.put(&[0x35, len as u8])
        } else {
            self.put(&[0x36])?;
            self.put16(len)
        }
    }

    fn left(&self) -> usize {
        self.buf.len() - self.n
    }
}

/// A sequence of `len` bytes with its header.
fn whole(len: usize) -> usize {
    len + if len < 256 { 2 } else { 3 }
}

/// A data element, as SDP encodes it.
enum El<'a> {
    U8(u8),
    U16(u16),
    U32(u32),
    Bool(bool),
    Uuid(u16),
    Seq(&'a [El<'a>]),
}

impl El<'_> {
    fn len(&self) -> usize {
        match self {
            El::U8(_) => 2,
            El::U16(_) | El::Uuid(_) => 3,
            El::U32(_) => 5,
            El::Bool(_) => 2,
            El::Seq(items) => whole(items.iter().map(El::len).sum()),
        }
    }

    fn write(&self, out: &mut Out) -> Option<()> {
        match self {
            El::U8(v) => out.put(&[0x08, *v]),
            El::U16(v) => {
                out.put(&[0x09])?;
                out.put(&v.to_be_bytes())
            }
            El::U32(v) => {
                out.put(&[0x0A])?;
                out.put(&v.to_be_bytes())
            }
            El::Bool(v) => out.put(&[0x28, *v as u8]),
            El::Uuid(v) => {
                out.put(&[0x19])?;
                out.put(&v.to_be_bytes())
            }
            El::Seq(items) => {
                out.sequence(items.iter().map(El::len).sum())?;
                items.iter().try_for_each(|i| i.write(out))
            }
        }
    }

    /// Whether `u` is one of this element's UUIDs (at any depth).
    fn has_uuid(&self, u: u16) -> bool {
        match self {
            El::Uuid(v) => *v == u,
            El::Seq(items) => items.iter().any(|i| i.has_uuid(u)),
            _ => false,
        }
    }
}

/// The protocol descriptor list of a record served over SDP itself: L2CAP on PSM 1, then SDP.
const SDP_PROTOCOLS: El<'static> =
    El::Seq(&[El::Seq(&[El::Uuid(uuid::L2CAP), El::U16(0x0001)]), El::Seq(&[El::Uuid(uuid::SDP)])]);
/// A stream's: L2CAP on AVDTP's PSM, then AVDTP 1.3.
const STREAM_PROTOCOLS: El<'static> = El::Seq(&[
    El::Seq(&[El::Uuid(uuid::L2CAP), El::U16(crate::l2cap::PSM_AVDTP)]),
    El::Seq(&[El::Uuid(uuid::AVDTP), El::U16(0x0103)]),
]);
/// The gateway's: L2CAP, then RFCOMM with the server channel.
const CALL_PROTOCOLS: El<'static> =
    El::Seq(&[El::Seq(&[El::Uuid(uuid::L2CAP)]), El::Seq(&[El::Uuid(uuid::RFCOMM), El::U8(GATEWAY_CHANNEL)])]);
const A2DP_1_3: El<'static> = El::Seq(&[El::Seq(&[El::Uuid(uuid::ADVANCED_AUDIO), El::U16(0x0103)])]);
const BROWSE: El<'static> = El::Seq(&[El::Uuid(uuid::PUBLIC_BROWSE_ROOT)]);

impl Server {
    /// The records' handles, and a record's attributes in ascending ID order (as SDP lists them).
    fn with_record<R>(&self, handle: u32, f: impl FnOnce(&[(u16, El<'_>)]) -> R) -> Option<R> {
        match handle {
            SERVER_HANDLE => Some(f(&[
                (0x0000, El::U32(SERVER_HANDLE)),
                (0x0001, El::Seq(&[El::Uuid(uuid::SDP_SERVER)])),
                (0x0004, SDP_PROTOCOLS),
                (0x0005, BROWSE),
            ])),
            DEVICE_ID_HANDLE => Some(f(&[
                (0x0000, El::U32(DEVICE_ID_HANDLE)),
                (0x0001, El::Seq(&[El::Uuid(uuid::PNP_INFORMATION)])),
                (0x0004, SDP_PROTOCOLS),
                (0x0005, BROWSE),
                (0x0009, El::Seq(&[El::Seq(&[El::Uuid(uuid::PNP_INFORMATION), El::U16(0x0103)])])),
                // Specification 1.3, vendor and product, version, the primary record, vendor IDs from USB-IF.
                (0x0200, El::U16(0x0103)),
                (0x0201, El::U16(self.vendor)),
                (0x0202, El::U16(self.product)),
                (0x0203, El::U16(self.version)),
                (0x0204, El::Bool(true)),
                (0x0205, El::U16(0x0002)),
            ])),
            SINK_HANDLE | SOURCE_HANDLE if self.audio => {
                // The features: a speaker; a player.
                let (class, features) =
                    if handle == SINK_HANDLE { (uuid::AUDIO_SINK, 0x0002) } else { (uuid::AUDIO_SOURCE, 0x0001) };
                Some(f(&[
                    (0x0000, El::U32(handle)),
                    (0x0001, El::Seq(&[El::Uuid(class)])),
                    (0x0004, STREAM_PROTOCOLS),
                    (0x0005, BROWSE),
                    (0x0009, A2DP_1_3),
                    (0x0311, El::U16(features)),
                ]))
            }
            GATEWAY_HANDLE if self.audio => Some(f(&[
                (0x0000, El::U32(handle)),
                (0x0001, El::Seq(&[El::Uuid(uuid::HANDS_FREE_GATEWAY), El::Uuid(uuid::GENERIC_AUDIO)])),
                (0x0004, CALL_PROTOCOLS),
                (0x0005, BROWSE),
                (0x0009, El::Seq(&[El::Seq(&[El::Uuid(uuid::HANDS_FREE), El::U16(0x0106)])])),
                // It can't reject a call (it has none); wideband speech.
                (0x0301, El::U8(0)),
                (0x0311, El::U16(0x0020)),
            ])),
            _ => None,
        }
    }

    const HANDLES: [u32; RECORDS] = [SERVER_HANDLE, DEVICE_ID_HANDLE, SINK_HANDLE, SOURCE_HANDLE, GATEWAY_HANDLE];

    /// Whether every UUID of `pattern` is in the record (SDP's search).
    fn matches(&self, handle: u32, pattern: &[u16]) -> bool {
        self.with_record(handle, |attrs| pattern.iter().all(|u| attrs.iter().any(|(_, v)| v.has_uuid(*u))))
            .unwrap_or(false)
    }

    /// Of the record's attributes in `ranges`, how many fit an attribute list (a sequence of ID, value) of at most
    /// `max` bytes, and how long they are without the list's header.
    fn fitting(&self, handle: u32, ranges: &[(u16, u16)], max: usize) -> (usize, usize) {
        let fit = self.with_record(handle, |attrs| {
            let (mut n, mut len) = (0, 0);
            for (id, value) in attrs.iter().filter(|(id, _)| within(*id, ranges)) {
                let one = El::U16(*id).len() + value.len();
                if whole(len + one) > max {
                    break;
                }
                (n, len) = (n + 1, len + one);
            }
            (n, len)
        });
        fit.unwrap_or_default()
    }

    /// Writes that list.
    fn attribute_list(&self, handle: u32, ranges: &[(u16, u16)], fit: (usize, usize), out: &mut Out) -> Option<()> {
        out.sequence(fit.1)?;
        self.with_record(handle, |attrs| {
            attrs.iter().filter(|(id, _)| within(*id, ranges)).take(fit.0).try_for_each(|(id, value)| {
                El::U16(*id).write(out)?;
                value.write(out)
            })
        })?
    }

    /// The answer to the request PDU `req`, written to `out`: its length (None if `req` isn't one to answer).
    pub fn respond(&self, req: &[u8], out: &mut [u8]) -> Option<usize> {
        let (&id, rest) = req.split_first()?;
        let tid = [*rest.first()?, *rest.get(1)?];
        let len = u16::from_be_bytes([*rest.get(2)?, *rest.get(3)?]) as usize;
        let params = rest.get(4..4 + len)?;
        let mut body = Out { buf: out.get_mut(5..)?, n: 0 };
        let code = match self.answer(id, params, &mut body) {
            Some(code) => code,
            None => {
                body.n = 0;
                body.put(&error::INVALID_SYNTAX.to_be_bytes())?;
                pdu::ERROR
            }
        };
        let n = body.n;
        out[0] = code;
        out[1..3].copy_from_slice(&tid);
        out[3..5].copy_from_slice(&(n as u16).to_be_bytes());
        Some(5 + n)
    }

    /// The response's code and parameters for request `id`; None for a request it can't read.
    fn answer(&self, id: u8, p: &[u8], body: &mut Out) -> Option<u8> {
        match id {
            pdu::SEARCH_REQUEST => {
                let (pattern, rest) = uuids(p)?;
                let max = u16::from_be_bytes([*rest.first()?, *rest.get(1)?]) as usize;
                let found: Vec<u32, RECORDS> =
                    Self::HANDLES.iter().copied().filter(|h| self.matches(*h, &pattern)).take(max).collect();
                body.put16(found.len())?;
                body.put16(found.len())?;
                for h in found {
                    body.put(&h.to_be_bytes())?;
                }
                body.put(&[0])?;
                Some(pdu::SEARCH_RESPONSE)
            }
            pdu::ATTRIBUTE_REQUEST => {
                let handle = u32::from_be_bytes(p.get(..4)?.try_into().ok()?);
                let max = u16::from_be_bytes([*p.get(4)?, *p.get(5)?]) as usize;
                let (ranges, _) = ranges(p.get(6..)?)?;
                if self.with_record(handle, |_| ()).is_none() {
                    body.put(&error::INVALID_HANDLE.to_be_bytes())?;
                    return Some(pdu::ERROR);
                }
                // The byte count before the list, the continuation after it.
                let fit = self.fitting(handle, &ranges, max.min(body.left().checked_sub(3)?));
                body.put16(whole(fit.1))?;
                self.attribute_list(handle, &ranges, fit, body)?;
                body.put(&[0])?;
                Some(pdu::ATTRIBUTE_RESPONSE)
            }
            pdu::SEARCH_ATTRIBUTE_REQUEST => {
                let (pattern, rest) = uuids(p)?;
                let max = u16::from_be_bytes([*rest.first()?, *rest.get(1)?]) as usize;
                let (ranges, _) = ranges(rest.get(2..)?)?;
                // As above, and the header of the sequence of lists.
                let max = max.min(body.left().checked_sub(3)?).saturating_sub(3);
                let mut lists: Vec<(u32, (usize, usize)), RECORDS> = Vec::new();
                let mut len = 0;
                for h in Self::HANDLES.iter().copied().filter(|h| self.matches(*h, &pattern)) {
                    let fit = self.fitting(h, &ranges, max.saturating_sub(len));
                    if len + whole(fit.1) > max {
                        break;
                    }
                    len += whole(fit.1);
                    let _ = lists.push((h, fit));
                }
                body.put16(whole(len))?;
                body.sequence(len)?;
                for (h, fit) in lists {
                    self.attribute_list(h, &ranges, fit, body)?;
                }
                body.put(&[0])?;
                Some(pdu::SEARCH_ATTRIBUTE_RESPONSE)
            }
            _ => None,
        }
    }
}

fn within(id: u16, ranges: &[(u16, u16)]) -> bool {
    ranges.iter().any(|&(a, b)| a <= id && id <= b)
}

/// A data element sequence's contents and what follows it.
fn sequence(p: &[u8]) -> Option<(&[u8], &[u8])> {
    let (&h, rest) = p.split_first()?;
    if h >> 3 != 6 {
        return None;
    }
    let (len, rest) = match h & 7 {
        5 => (*rest.first()? as usize, rest.get(1..)?),
        6 => (u16::from_be_bytes([*rest.first()?, *rest.get(1)?]) as usize, rest.get(2..)?),
        7 => (u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize, rest.get(4..)?),
        _ => return None,
    };
    Some((rest.get(..len)?, rest.get(len..)?))
}

/// A service search pattern (a sequence of UUIDs) as 16-bit UUIDs (one of 32 or 128 bits off Bluetooth's base: one
/// no record has), and what follows it.
fn uuids(p: &[u8]) -> Option<(Vec<u16, 12>, &[u8])> {
    let (mut s, rest) = sequence(p)?;
    let mut out = Vec::new();
    while let Some((&h, r)) = s.split_first() {
        let (n, value) = match h {
            0x19 => (2, u16::from_be_bytes([*r.first()?, *r.get(1)?]) as u32),
            0x1A => (4, u32::from_be_bytes(r.get(..4)?.try_into().ok()?)),
            0x1C => {
                const BASE: [u8; 12] = [0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0x80, 0x5F, 0x9B, 0x34, 0xFB];
                let b = r.get(..16)?;
                let v = u32::from_be_bytes(b[..4].try_into().ok()?);
                (16, if b[4..] == BASE { v } else { u32::MAX })
            }
            _ => return None,
        };
        let _ = out.push(u16::try_from(value).unwrap_or(0xFFFF));
        s = r.get(n..)?;
    }
    Some((out, rest))
}

/// An attribute ID list (IDs and ranges) as inclusive ranges, and what follows it.
fn ranges(p: &[u8]) -> Option<(Vec<(u16, u16), 12>, &[u8])> {
    let (mut s, rest) = sequence(p)?;
    let mut out = Vec::new();
    while let Some((&h, r)) = s.split_first() {
        match h {
            0x09 => {
                let id = u16::from_be_bytes([*r.first()?, *r.get(1)?]);
                let _ = out.push((id, id));
                s = r.get(2..)?;
            }
            0x0A => {
                let a = u16::from_be_bytes([*r.first()?, *r.get(1)?]);
                let b = u16::from_be_bytes([*r.get(2)?, *r.get(3)?]);
                let _ = out.push((a, b));
                s = r.get(4..)?;
            }
            _ => return None,
        }
    }
    Some((out, rest))
}

/// Asks a headset for the RFCOMM channel of its calls (a Service Search Attribute request for its hands-free record's
/// protocols), with [`calls_channel`] for the answer.
///
/// Transaction 1, 13 bytes; pattern {hands-free}; at most 128 bytes; attribute 0x0004; no continuation.
pub const ASK_CALLS: [u8; 18] = [
    pdu::SEARCH_ATTRIBUTE_REQUEST,
    0x00,
    0x01,
    0x00,
    0x0D,
    0x35,
    0x03,
    0x19,
    0x11,
    0x1E,
    0x00,
    0x80,
    0x35,
    0x03,
    0x09,
    0x00,
    0x04,
    0x00,
];

/// The server channel in the answer to [`ASK_CALLS`].
pub fn calls_channel(answer: &[u8]) -> Option<u8> {
    if *answer.first()? != pdu::SEARCH_ATTRIBUTE_RESPONSE {
        return None;
    }
    // RFCOMM's UUID (16 bits), then the channel (an 8-bit number).
    let at = answer.windows(4).position(|w| w == [0x19, 0x00, uuid::RFCOMM as u8, 0x08])?;
    answer.get(at + 4).copied().filter(|c| (1..=30).contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVER: Server = Server { vendor: 0x1209, product: 0x0001, version: 0x0100, audio: false };

    fn ask(req: &[u8]) -> std::vec::Vec<u8> {
        let mut out = [0u8; MAX_RESPONSE];
        let n = SERVER.respond(req, &mut out).unwrap();
        out[..n].to_vec()
    }

    fn request(id: u8, params: &[u8]) -> std::vec::Vec<u8> {
        let mut v = std::vec![id, 0x00, 0x07];
        v.extend_from_slice(&(params.len() as u16).to_be_bytes());
        v.extend_from_slice(params);
        v
    }

    #[test]
    fn a_search_for_pnp_information_finds_the_device_id_record() {
        // Pattern {0x1200}, at most 16 records, no continuation.
        let r = ask(&request(pdu::SEARCH_REQUEST, &[0x35, 0x03, 0x19, 0x12, 0x00, 0x00, 0x10, 0x00]));
        assert_eq!(r, [pdu::SEARCH_RESPONSE, 0x00, 0x07, 0x00, 0x09, 0, 1, 0, 1, 0, 1, 0, 0, 0]);
        // L2CAP is in both records.
        let r = ask(&request(pdu::SEARCH_REQUEST, &[0x35, 0x03, 0x19, 0x01, 0x00, 0x00, 0x10, 0x00]));
        assert_eq!(&r[5..9], &[0, 2, 0, 2]);
    }

    #[test]
    fn the_device_id_records_vendor_and_product_are_read() {
        // Pattern {0x1200}, 0xFFFF bytes, attributes 0x0201–0x0202.
        let r = ask(&request(
            pdu::SEARCH_ATTRIBUTE_REQUEST,
            &[0x35, 0x03, 0x19, 0x12, 0x00, 0xFF, 0xFF, 0x35, 0x05, 0x0A, 0x02, 0x01, 0x02, 0x02, 0x00],
        ));
        assert_eq!(r[0], pdu::SEARCH_ATTRIBUTE_RESPONSE);
        let lists = &r[7..r.len() - 1];
        assert_eq!(
            lists,
            [0x35, 0x0E, 0x35, 0x0C, 0x09, 0x02, 0x01, 0x09, 0x12, 0x09, 0x09, 0x02, 0x02, 0x09, 0x00, 0x01]
        );
        assert_eq!(u16::from_be_bytes([r[5], r[6]]) as usize, lists.len());
        assert_eq!(*r.last().unwrap(), 0, "no continuation");
    }

    #[test]
    fn all_attributes_of_both_records_fit_one_response() {
        // Pattern {L2CAP}, every attribute (0x0000–0xFFFF).
        let r = ask(&request(
            pdu::SEARCH_ATTRIBUTE_REQUEST,
            &[0x35, 0x03, 0x19, 0x01, 0x00, 0x02, 0xA0, 0x35, 0x05, 0x0A, 0x00, 0x00, 0xFF, 0xFF, 0x00],
        ));
        assert_eq!(r[0], pdu::SEARCH_ATTRIBUTE_RESPONSE);
        assert!(r.len() < MAX_RESPONSE);
        let (lists, rest) = sequence(&r[7..]).unwrap();
        assert_eq!(rest, [0]);
        let (first, more) = sequence(lists).unwrap();
        let (second, none) = sequence(more).unwrap();
        assert!(none.is_empty() && !first.is_empty() && !second.is_empty());
    }

    #[test]
    fn a_phone_finds_the_audio_sink() {
        let sound = Server { audio: true, ..SERVER };
        let ask = |req: &[u8]| {
            let mut out = [0u8; MAX_RESPONSE_AUDIO];
            let n = sound.respond(req, &mut out).unwrap();
            out[..n].to_vec()
        };
        // Pattern {Audio Sink}: its protocols (PSM 0x0019, AVDTP 1.3).
        let request_sink = [0x35, 0x03, 0x19, 0x11, 0x0B, 0x04, 0x00, 0x35, 0x03, 0x09, 0x00, 0x04, 0x00];
        let r = ask(&request(pdu::SEARCH_ATTRIBUTE_REQUEST, &request_sink));
        let protocols = [0x35, 0x10, 0x35, 0x06, 0x19, 1, 0, 0x09, 0, 0x19, 0x35, 0x06, 0x19, 0, 0x19, 0x09, 1, 3];
        assert_eq!(&r[7..14], &[0x35, 0x17, 0x35, 0x15, 0x09, 0x00, 0x04]);
        assert_eq!(&r[14..32], &protocols);
        // Without sound there is none.
        let none = super::tests::ask(&request(pdu::SEARCH_ATTRIBUTE_REQUEST, &request_sink));
        assert_eq!(&none[5..], &[0, 2, 0x35, 0, 0]);
        // Everything about every record (over 255 bytes) fits, each list whole.
        let r = ask(&request(
            pdu::SEARCH_ATTRIBUTE_REQUEST,
            &[0x35, 0x03, 0x19, 0x01, 0x00, 0x04, 0x00, 0x35, 0x05, 0x0A, 0x00, 0x00, 0xFF, 0xFF, 0x00],
        ));
        assert_eq!(u16::from_be_bytes([r[5], r[6]]) as usize, r.len() - 8);
        let (mut lists, rest) = sequence(&r[7..]).unwrap();
        assert_eq!((rest, lists.len() > 255), (&[0][..], true));
        for handle in Server::HANDLES {
            let (one, more) = sequence(lists).unwrap();
            assert_eq!(one[4..8], handle.to_be_bytes());
            lists = more;
        }
        assert!(lists.is_empty());
        std::println!("all records: {} bytes", r.len());
        // A headset looks for the gateway's channel as the KVM looks for the headset's.
        let mut asks = ASK_CALLS;
        asks[9] = 0x1F;
        assert_eq!(calls_channel(&ask(&asks)), Some(GATEWAY_CHANNEL));
        assert_eq!(calls_channel(&super::tests::ask(&asks)), None);
        assert_eq!(calls_channel(&[pdu::SEARCH_ATTRIBUTE_RESPONSE, 0, 1, 0x19, 0, 3, 8]), None);
    }

    #[test]
    fn a_record_by_handle_and_what_isnt_there() {
        // The Device ID record's handle, attribute 0x0001: {0x1200}.
        let r = ask(&request(
            pdu::ATTRIBUTE_REQUEST,
            &[0x00, 0x01, 0x00, 0x00, 0x00, 0x40, 0x35, 0x03, 0x09, 0x00, 0x01, 0x00],
        ));
        assert_eq!(&r[5..], &[0x00, 0x0A, 0x35, 0x08, 0x09, 0x00, 0x01, 0x35, 0x03, 0x19, 0x12, 0x00, 0x00]);
        // No such handle; a request it can't read.
        let r = ask(&request(pdu::ATTRIBUTE_REQUEST, &[0, 0, 0, 9, 0, 0x40, 0x35, 0x03, 0x09, 0, 1, 0]));
        assert_eq!(&r[..], &[pdu::ERROR, 0x00, 0x07, 0x00, 0x02, 0x00, 0x02]);
        let r = ask(&request(0x42, &[]));
        assert_eq!(r[0], pdu::ERROR);
        // A search for a UUID no record has: none.
        let r = ask(&request(pdu::SEARCH_REQUEST, &[0x35, 0x03, 0x19, 0x11, 0x24, 0x00, 0x10, 0x00]));
        assert_eq!(&r[5..9], &[0, 0, 0, 0]);
    }

    #[test]
    fn a_small_byte_count_gets_the_attributes_that_fit() {
        // Every attribute of the Device ID record, at most 12 bytes.
        let r = ask(&request(
            pdu::ATTRIBUTE_REQUEST,
            &[0x00, 0x01, 0x00, 0x00, 0x00, 0x0C, 0x35, 0x05, 0x0A, 0x00, 0x00, 0xFF, 0xFF, 0x00],
        ));
        let n = u16::from_be_bytes([r[5], r[6]]) as usize;
        assert!(n <= 12, "{n} bytes");
        // The record handle (8 bytes with its ID) fits; the class list after it doesn't.
        assert_eq!(&r[7..7 + n], &[0x35, 0x08, 0x09, 0x00, 0x00, 0x0A, 0x00, 0x01, 0x00, 0x00]);
    }
}
