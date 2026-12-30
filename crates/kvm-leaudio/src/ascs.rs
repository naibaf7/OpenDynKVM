//! The messages of a device's stream endpoints (ASCS 1.0): what each endpoint notifies of its state, and what goes to
//! their control point. One endpoint per message, which fits the smallest MTU an LE Audio device may have (64).

use heapless::Vec;

use crate::pacs::{LC3, Setting};

/// What goes to the control point.
pub type Message = Vec<u8, 40>;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Idle,
    CodecConfigured,
    QosConfigured,
    Enabling,
    Streaming,
    Disabling,
    Releasing,
}

/// What an endpoint wants of its stream, with its codec configured.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Preference {
    /// It doesn't take unframed data.
    pub framed: bool,
    /// Bit 0: 1M, bit 1: 2M; 0: no preference.
    pub phy: u8,
    /// The most it takes, in ms.
    pub latency: u16,
    /// Presentation delay, in µs: its range, and the least it likes (0: no preference).
    pub delay: (u32, u32),
    pub liked: u32,
}

/// An endpoint's value: its number, its state, and with a codec configured what it wants.
pub fn status(value: &[u8]) -> Option<(u8, State, Option<Preference>)> {
    let (&[id, state], params) = value.split_first_chunk::<2>()?;
    let state = match state {
        0 => State::Idle,
        1 => State::CodecConfigured,
        2 => State::QosConfigured,
        3 => State::Enabling,
        4 => State::Streaming,
        5 => State::Disabling,
        6 => State::Releasing,
        _ => return None,
    };
    let u24 = |i: usize| u32::from_le_bytes([params[i], params[i + 1], params[i + 2], 0]);
    let preference = (state == State::CodecConfigured && params.len() >= 17).then(|| Preference {
        framed: params[0] != 0,
        phy: params[1],
        latency: u16::from_le_bytes([params[3], params[4]]),
        delay: (u24(5), u24(8)),
        liked: u24(11),
    });
    Some((id, state, preference))
}

/// Endpoint, code, reason.
type Refusal = (u8, u8, u8);

/// The control point's answer: what it answers, and the first refusal in it.
pub fn answer(value: &[u8]) -> Option<(u8, Option<Refusal>)> {
    let (&[op, _count], each) = value.split_first_chunk::<2>()?;
    Some((op, each.as_chunks::<3>().0.iter().find(|r| r[1] != 0).map(|&[id, code, reason]| (id, code, reason))))
}

pub const CONFIG_CODEC: u8 = 1;
pub(crate) const CONFIG_QOS: u8 = 2;
pub(crate) const ENABLE: u8 = 3;
pub(crate) const RECEIVER_READY: u8 = 4;
pub(crate) const RELEASE: u8 = 8;

fn message(parts: &[&[u8]]) -> Message {
    let mut m = Message::new();
    for p in parts {
        // The parts are all of fixed lengths, 27 octets at most.
        let _ = m.extend_from_slice(p);
    }
    m
}

/// `location`: that of the channel, or of both; 0: one channel, for wherever the device is.
pub fn config_codec(id: u8, s: Setting, location: u32, low_latency: bool) -> Message {
    let octets = s.octets.to_le_bytes();
    let place = location.to_le_bytes();
    let place = [5, 3, place[0], place[1], place[2], place[3]];
    let place = if location == 0 { &[][..] } else { &place };
    message(&[
        &[CONFIG_CODEC, 1, id, if low_latency { 1 } else { 2 }, 2, LC3, 0, 0, 0, 0, 10 + place.len() as u8],
        // The rate; 10 ms.
        &[2, 1, s.code(), 2, 2, 1],
        place,
        &[3, 4, octets[0], octets[1]],
    ])
}

/// The stream's parameters, as the controller has them too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Qos {
    pub cig: u8,
    pub cis: u8,
    pub framed: bool,
    pub phy: u8,
    pub sdu: u16,
    pub retransmissions: u8,
    pub latency: u16,
    pub delay: u32,
}

/// 10 ms, the time between two SDUs, in µs.
pub const INTERVAL: u32 = 10_000;

pub fn config_qos(id: u8, q: &Qos) -> Message {
    let (i, sdu, latency, delay) =
        (INTERVAL.to_le_bytes(), q.sdu.to_le_bytes(), q.latency.to_le_bytes(), q.delay.to_le_bytes());
    message(&[
        &[CONFIG_QOS, 1, id, q.cig, q.cis, i[0], i[1], i[2], q.framed as u8, q.phy, sdu[0], sdu[1]],
        &[q.retransmissions, latency[0], latency[1], delay[0], delay[1], delay[2]],
    ])
}

/// `context`: what the stream is for.
pub fn enable(id: u8, context: u16) -> Message {
    let c = context.to_le_bytes();
    message(&[&[ENABLE, 1, id, 4, 3, 2, c[0], c[1]]])
}

/// The KVM is ready for a microphone's data.
pub fn receiver_ready(id: u8) -> Message {
    message(&[&[RECEIVER_READY, 1, id]])
}

pub fn release(id: u8) -> Message {
    message(&[&[RELEASE, 1, id]])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages() {
        let s = Setting { hz: 48_000, octets: 100 };
        assert_eq!(
            config_codec(3, s, 1, false)[..],
            [1, 1, 3, 2, 2, 6, 0, 0, 0, 0, 16, 2, 1, 8, 2, 2, 1, 5, 3, 1, 0, 0, 0, 3, 4, 100, 0]
        );
        assert_eq!(config_codec(3, s, 0, true)[..], [1, 1, 3, 1, 2, 6, 0, 0, 0, 0, 10, 2, 1, 8, 2, 2, 1, 3, 4, 100, 0]);
        let q = Qos { cig: 1, cis: 0, framed: false, phy: 2, sdu: 200, retransmissions: 5, latency: 20, delay: 40_000 };
        assert_eq!(config_qos(3, &q)[..], [2, 1, 3, 1, 0, 0x10, 0x27, 0, 0, 2, 200, 0, 5, 20, 0, 0x40, 0x9C, 0]);
        assert_eq!(enable(3, 4)[..], [3, 1, 3, 4, 3, 2, 4, 0]);
        assert_eq!(receiver_ready(9)[..], [4, 1, 9]);
        assert_eq!(release(9)[..], [8, 1, 9]);
    }

    #[test]
    fn statuses() {
        assert_eq!(status(&[2, 0]), Some((2, State::Idle, None)));
        let v = [2, 1, 1, 3, 5, 20, 0, 0x10, 0x27, 0, 0x40, 0x9C, 0, 0x20, 0x4E, 0, 0, 0, 0, 6, 0, 0, 0, 0, 0];
        let want = Preference { framed: true, phy: 3, latency: 20, delay: (10_000, 40_000), liked: 20_000 };
        assert_eq!(status(&v), Some((2, State::CodecConfigured, Some(want))));
        assert_eq!(status(&v[..12]), Some((2, State::CodecConfigured, None)));
        assert_eq!(status(&[2, 9]), None);
        assert_eq!(status(&[2]), None);
    }

    #[test]
    fn answers() {
        assert_eq!(answer(&[1, 1, 3, 0, 0]), Some((1, None)));
        assert_eq!(answer(&[1, 2, 3, 0, 0, 4, 8, 2]), Some((1, Some((4, 8, 2)))));
        assert_eq!(answer(&[9, 0xFF, 0, 1, 0]), Some((9, Some((0, 1, 0)))));
        assert_eq!(answer(&[1]), None);
    }
}
