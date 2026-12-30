//! What a device can play or record (PACS): its records of codec capabilities, its locations, and the contexts it is
//! available for.

use heapless::Vec;

use crate::ltv;

/// LC3's coding format; a vendor's own codec has 0xFF.
pub const LC3: u8 = 0x06;

/// Audio locations, a bit each: those on the left and those on the right.
const LEFT: u32 = 1 << 0 | 1 << 4 | 1 << 6 | 1 << 10 | 1 << 24 | 1 << 26;
const RIGHT: u32 = LEFT << 1;

/// The left one of `locations`, or none.
pub fn left(locations: u32) -> u32 {
    lowest(locations & LEFT)
}

pub fn right(locations: u32) -> u32 {
    lowest(locations & RIGHT)
}

pub(crate) fn lowest(locations: u32) -> u32 {
    locations & locations.wrapping_neg()
}

/// The contexts a stream can have, a bit each.
pub mod context {
    pub const UNSPECIFIED: u16 = 1 << 0;
    pub const CONVERSATIONAL: u16 = 1 << 1;
    pub const MEDIA: u16 = 1 << 2;
}

/// One record of LC3 capabilities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    /// Sample rates, a bit each (bit 0: 8 kHz).
    rates: u16,
    /// Bit 1: 10 ms.
    durations: u8,
    /// Bit 0: one channel in a stream, bit 1: two.
    channels: u8,
    octets: (u16, u16),
    /// Codec frames in one SDU.
    frames: u8,
}

/// A codec setting: sample rate and octets per frame and channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting {
    pub hz: u32,
    pub octets: u16,
}

impl Setting {
    /// The rate's bit in a record.
    fn bit(self) -> u16 {
        match self.hz {
            16_000 => 1 << 2,
            24_000 => 1 << 4,
            32_000 => 1 << 5,
            48_000 => 1 << 7,
            _ => 0,
        }
    }

    /// The rate with that number in a codec configuration; 0: none the KVM has.
    pub(crate) fn rate(code: u8) -> u32 {
        match code {
            3 => 16_000,
            5 => 24_000,
            6 => 32_000,
            8 => 48_000,
            _ => 0,
        }
    }

    /// The rate's number in a codec configuration.
    pub(crate) fn code(self) -> u8 {
        self.bit().trailing_zeros() as u8 + 1
    }
}

impl Record {
    fn parse(caps: &[u8]) -> Option<Record> {
        let mut r = Record { rates: 0, durations: 0, channels: 1, octets: (0, 0), frames: 1 };
        for (ty, v) in ltv(caps) {
            match (ty, v) {
                (1, &[a, b]) => r.rates = u16::from_le_bytes([a, b]),
                (2, &[d]) => r.durations = d,
                (3, &[c]) => r.channels = c,
                (4, &[a, b, c, d]) => r.octets = (u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])),
                (5, &[f]) => r.frames = f,
                _ => {}
            }
        }
        (r.rates != 0 && r.octets.1 != 0).then_some(r)
    }

    fn takes(&self, s: Setting, channels: u8) -> bool {
        self.rates & s.bit() != 0
            && self.durations & 2 != 0
            && (self.octets.0..=self.octets.1).contains(&s.octets)
            && self.channels & 1 << (channels - 1) != 0
            && self.frames >= channels
    }
}

/// A device's records for one direction.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Records(Vec<Record, 8>);

impl Records {
    /// Adds the LC3 records of a PAC characteristic's `value`: a device may have several of them. What is cut off or
    /// of another codec is left out.
    pub fn add(&mut self, value: &[u8]) {
        let Some((&count, mut rest)) = value.split_first() else { return };
        for _ in 0..count {
            let Some((codec, r)) = rest.split_first_chunk::<5>() else { return };
            let Some((caps, r)) = sized(r) else { return };
            if codec[0] == LC3
                && let Some(record) = Record::parse(caps)
            {
                let _ = self.0.push(record);
            }
            let Some((_metadata, r)) = sized(r) else { return };
            rest = r;
        }
    }

    pub fn takes(&self, s: Setting, channels: u8) -> bool {
        self.0.iter().any(|r| r.takes(s, channels))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// What one length byte covers, and the rest.
fn sized(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let (&len, rest) = data.split_first()?;
    rest.split_at_checked(len as usize)
}

/// The contexts a device is available for: (playing, recording).
pub fn contexts(value: &[u8]) -> Option<(u16, u16)> {
    let &[a, b, c, d] = value.first_chunk::<4>()?;
    Some((u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d])))
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A PAC value with one LC3 record.
    pub fn pac(rates: u16, channels: u8, octets: (u16, u16), frames: u8) -> std::vec::Vec<u8> {
        let ([a, b], [c, d], [e, f]) = (rates.to_le_bytes(), octets.0.to_le_bytes(), octets.1.to_le_bytes());
        let caps = [3, 1, a, b, 2, 2, 0x03, 2, 3, channels, 5, 4, c, d, e, f, 2, 5, frames];
        let mut v = vec![1, LC3, 0, 0, 0, 0, caps.len() as u8];
        v.extend(caps);
        v.extend([4, 3, 1, 0xFF, 0x0F]);
        v
    }

    const MUSIC: Setting = Setting { hz: 48_000, octets: 100 };
    const SPEECH: Setting = Setting { hz: 16_000, octets: 40 };

    #[test]
    fn reads_records() {
        let mut r = Records::default();
        r.add(&pac(1 << 2 | 1 << 7, 3, (40, 120), 2));
        assert!(r.takes(MUSIC, 1) && r.takes(MUSIC, 2) && r.takes(SPEECH, 1));
        assert!(!r.takes(Setting { hz: 32_000, octets: 80 }, 1));
        assert!(!r.takes(Setting { hz: 48_000, octets: 155 }, 1));
    }

    #[test]
    fn defaults_are_one_channel() {
        let mut r = Records::default();
        r.add(&[1, LC3, 0, 0, 0, 0, 13, 3, 1, 0x80, 0, 2, 2, 2, 5, 4, 100, 0, 100, 0, 0]);
        assert!(r.takes(MUSIC, 1) && !r.takes(MUSIC, 2));
    }

    #[test]
    fn leaves_out_other_codecs_and_what_is_cut_off() {
        let mut two = vec![2, 0xFF, 1, 2, 3, 4, 2, 9, 9, 0];
        two.extend(&pac(1 << 7, 1, (100, 100), 1)[1..]);
        let mut r = Records::default();
        r.add(&two);
        assert!(r.takes(MUSIC, 1));
        for n in 0..two.len() - 5 {
            let mut r = Records::default();
            r.add(&two[..n]);
            assert!(r.is_empty(), "{n}");
        }
    }

    #[test]
    fn sides() {
        assert_eq!((left(0b11), right(0b11)), (1, 2));
        assert_eq!((left(0x400), right(0x400)), (0x400, 0));
        assert_eq!((left(0), right(0b100)), (0, 0));
    }

    #[test]
    fn rate_numbers() {
        let code = |hz| Setting { hz, octets: 1 }.code();
        assert_eq!([16_000, 24_000, 32_000, 48_000].map(code), [3, 5, 6, 8]);
        assert_eq!([3, 5, 6, 8, 7].map(Setting::rate), [16_000, 24_000, 32_000, 48_000, 0]);
    }
}
