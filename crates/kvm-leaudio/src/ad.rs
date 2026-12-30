//! Advertising data of LE Audio devices.

use crate::ltv;
use crate::uuid::STREAM_CONTROL;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ad {
    /// It has stream endpoints: a headset, earbuds, a speaker or a hearing aid.
    pub audio: bool,
    /// Its set's identifier, which only who has the set's key resolves ([`crate::csis::resolves`]).
    pub set: Option<[u8; 6]>,
}

pub fn parse(data: &[u8]) -> Ad {
    let mut ad = Ad::default();
    for (ty, v) in ltv(data) {
        match ty {
            // Lists of 16-bit services.
            0x02 | 0x03 => {
                ad.audio |= v.as_chunks::<2>().0.iter().any(|u| u16::from_le_bytes(*u) == STREAM_CONTROL);
            }
            // Service data: the announcement that it takes a connection for its streams (BAP 3.5.3).
            0x16 if v.starts_with(&STREAM_CONTROL.to_le_bytes()) => ad.audio = true,
            // Resolvable Set Identifier.
            0x2E => ad.set = v.try_into().ok().or(ad.set),
            _ => {}
        }
    }
    ad
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_announcement_and_the_set() {
        let ad = parse(&[
            2, 0x01, 0x04, // flags
            9, 0x16, 0x4E, 0x18, 0x01, 0xFF, 0x0F, 0x00, 0x00, 0x00, // targeted, contexts, no metadata
            7, 0x2E, 1, 2, 3, 4, 5, 6,
        ]);
        assert_eq!(ad, Ad { audio: true, set: Some([1, 2, 3, 4, 5, 6]) });
        assert!(parse(&[5, 0x03, 0x12, 0x18, 0x4E, 0x18]).audio);
    }

    #[test]
    fn others_are_not_audio() {
        assert_eq!(parse(&[3, 0x03, 0x12, 0x18]), Ad::default());
        assert_eq!(parse(&[5, 0x16, 0x0F, 0x18, 0x4E, 0x18]), Ad::default());
        // Cut off, padded with zeros, empty.
        assert_eq!(parse(&[9, 0x16, 0x4E]), Ad::default());
        assert_eq!(parse(&[0, 0, 0]), Ad::default());
        assert_eq!(parse(&[]), Ad::default());
    }
}
