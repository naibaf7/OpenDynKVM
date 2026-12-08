//! The LINK chain to the extension devices: switch boxes, input devices, displays (link-protocol.md).
//!
//! Every device on the chain is a USB device with one vendor HID interface ([`usb`]) on its
//! upstream port (a switch box's Port A). A device with a downstream port of its own (a switch box's Port B, a USB
//! host) forwards whatever isn't for itself to the device behind it. The chain is point to point, so a device is
//! addressed by its **hop**: 0 is the device the master is plugged into, 1 the one behind it, and so on.
//!
//! The master is whatever the first device is plugged into: the KVM (a middle rear port through its AT32F405, or a
//! front port through the RP2354B's own USB host), or a PC running the KVM software. [`device::Device`] is a
//! device's own side without I/O (its units, the acknowledged event queue, the master timeout); the messages are in
//! [`msg`].

pub mod device;
pub mod edid;
pub mod master;
pub mod msg;
pub mod sim;
pub mod usb;

pub use device::{Action, App, Device, Identity};
pub use msg::Msg;

/// Carried in `INFO` (the USB one and `GET_INFO`'s); the master uses only devices that report this version
/// (link-protocol.md §13). 2: `VIDEO_SELECT`'s retrain policy and HPD pulse, `VIDEO_STATE`'s EDID blocks, link and
/// input modes, EDIDs of up to four blocks.
pub const PROTOCOL_VERSION: u8 = 2;

/// Largest payload of one request or reply.
pub const MAX_PAYLOAD: usize = 128;

/// A device's unique ID (the AT32F405's 96-bit UID; shorter IDs are zero-padded).
pub const UID_LEN: usize = 12;
pub type Uid = [u8; UID_LEN];

/// The longest chain: a request for a hop beyond this is refused, so a loop can't forward one for ever.
pub const MAX_HOPS: u8 = 8;

/// How long the master waits for the answer of the device at `hop`, and how long a device that forwards a request
/// to the device behind it waits for that one (asked with `hop - 1`). Each hop's budget is below the one before it,
/// so a device on the way always answers in time, if need be with `NO_REPLY`.
pub const fn reply_timeout_ms(hop: u8) -> u32 {
    REPLY_TIMEOUT_BASE_MS + REPLY_TIMEOUT_PER_HOP_MS * hop as u32
}
/// The device the request is for: its own units answer within a few ms.
pub const REPLY_TIMEOUT_BASE_MS: u32 = 25;
/// Each hop adds one OUT and one IN interrupt transfer (1 ms each at full speed) and the forwarding device's own wait.
pub const REPLY_TIMEOUT_PER_HOP_MS: u32 = 15;

/// A device that hears nothing from a master for this long works on its own again (its button picks the input).
pub const MASTER_TIMEOUT_MS: u32 = 3_000;
/// The master talks to every device at least this often.
pub const POLL_MAX_INTERVAL_MS: u32 = 1_000;
/// A device repeats a `NOTIFY` the master hasn't answered with a `POLL` after this long.
pub const NOTIFY_REPEAT_MS: u32 = 100;

/// `INFO.kind`: `vendor << 16 | product`.
pub mod kind {
    pub const VENDOR_OPENDYNKVM: u32 = 1;
    pub const TYPE_B_BOX: u32 = VENDOR_OPENDYNKVM << 16 | 1;
    pub const TYPE_A_BOX: u32 = VENDOR_OPENDYNKVM << 16 | 2;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hop_answers_before_the_one_before_it_gives_up() {
        for hop in 1..=MAX_HOPS {
            // the forwarding device waits for hop - 1, plus two transfers (2 ms) to pass the answer on
            assert!(reply_timeout_ms(hop - 1) + 4 < reply_timeout_ms(hop));
        }
    }
}
