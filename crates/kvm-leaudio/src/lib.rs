//! LE Audio's unicast profiles for the ESP32-S31 port, without the radio, so that they are tested here. As client the
//! KVM plays to a headset or a pair of earbuds and hears their microphone; as server (§6.2) the hosts it is a keyboard
//! and mouse of play to it and hear its microphone. Written from the Bluetooth SIG's specifications (BAP, ASCS, PACS,
//! CSIS, VCS), checked against the open implementation in Zephyr.
//!
//! - [`ad`]: which advertisements are an LE Audio device's.
//! - [`pacs`]: what a device can play and record.
//! - [`ascs`]: the messages of its stream endpoints (ASEs).
//! - [`csis`]: which earbuds belong together.
//! - [`group`]: from there to running streams, step by step, and back.
//! - [`server`]: the other way round, for the hosts.
//!
//! The codec is `kvm_audio::le`. Every frame is 10 ms: LC3's other length, 7.5 ms, isn't used.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]

pub mod ad;
pub mod ascs;
pub mod csis;
pub mod group;
pub mod pacs;
pub mod server;

/// Services and characteristics (Bluetooth SIG, Assigned Numbers).
pub mod uuid {
    pub const VOLUME_CONTROL: u16 = 0x1844;
    pub const COORDINATED_SET: u16 = 0x1846;
    pub const STREAM_CONTROL: u16 = 0x184E;
    pub const CAPABILITIES: u16 = 0x1850;
    pub const COMMON_AUDIO: u16 = 0x1853;
    pub const TELEPHONY_AND_MEDIA: u16 = 0x1855;

    pub const TMAP_ROLE: u16 = 0x2B51;
    pub const VOLUME_STATE: u16 = 0x2B7D;
    pub const VOLUME_POINT: u16 = 0x2B7E;
    pub const VOLUME_FLAGS: u16 = 0x2B7F;
    pub const SET_KEY: u16 = 0x2B84;
    pub const SET_SIZE: u16 = 0x2B85;
    pub const SINK_ASE: u16 = 0x2BC4;
    pub const SOURCE_ASE: u16 = 0x2BC5;
    pub const CONTROL_POINT: u16 = 0x2BC6;
    pub const SINK_PAC: u16 = 0x2BC9;
    pub const SINK_LOCATIONS: u16 = 0x2BCA;
    pub const SOURCE_PAC: u16 = 0x2BCB;
    pub const SOURCE_LOCATIONS: u16 = 0x2BCC;
    pub const AVAILABLE_CONTEXTS: u16 = 0x2BCD;
    pub const SUPPORTED_CONTEXTS: u16 = 0x2BCE;
}

/// `data` as length-type-value structures: (type, value). Ends at the first that doesn't fit.
pub(crate) fn ltv(mut data: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    core::iter::from_fn(move || {
        loop {
            let (&len, rest) = data.split_first()?;
            if len == 0 {
                data = rest;
                continue;
            }
            let (item, after) = rest.split_at_checked(len as usize)?;
            data = after;
            let (&ty, v) = item.split_first()?;
            return Some((ty, v));
        }
    })
}
