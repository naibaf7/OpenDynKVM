//! The LINK bus to the extension devices: switch boxes, input devices, displays (link-protocol.md).
//!
//! One RS-485 segment at [`BAUD`] with one master: the KVM, or a switch box that a PC drives over USB ([`usb`]).
//! Frames are COBS-encoded with a CRC ([`frame`]); the messages are in [`msg`]. [`device::Device`] is a device's side
//! without I/O (addressing, discovery, the reply cache that makes retries harmless, the acknowledged event queue),
//! [`search::Search`] the master's prefix search for devices without an address.

pub mod cobs;
pub mod device;
pub mod frame;
pub mod msg;
pub mod search;
pub mod usb;

pub use device::{Action, App, Device, Identity};
pub use frame::{Frame, FrameError, Receiver, RxEvent};
pub use msg::Msg;

/// Carried in `HELLO` and `INFO`; the master uses only devices that report this version (link-protocol.md §12).
pub const PROTOCOL_VERSION: u8 = 1;

/// UART speed, 8N1. The THVD1406 goes to 500 kbit/s; 250 000 divides the AT32F405's 72 MHz APB1 exactly (288).
pub const BAUD: u32 = 250_000;

/// Largest payload of one frame.
pub const MAX_PAYLOAD: usize = 128;

/// A device's unique ID (the AT32F405's 96-bit UID; shorter IDs are zero-padded).
pub const UID_LEN: usize = 12;
pub type Uid = [u8; UID_LEN];

/// Bus addresses (link-protocol.md §3).
pub mod addr {
    /// The KVM.
    pub const MASTER: u8 = 0x00;
    pub const FIRST: u8 = 0x01;
    pub const LAST: u8 = 0x7D;
    /// Every device without an address.
    pub const UNASSIGNED: u8 = 0x7E;
    pub const BROADCAST: u8 = 0xFF;

    /// An address the master may hand out.
    pub const fn is_device(a: u8) -> bool {
        a >= FIRST && a <= LAST
    }
}

/// `DISCOVER` reply slots (link-protocol.md §5).
pub const DISCOVER_SLOTS: u32 = 8;
pub const SLOT_US: u32 = 1_500;
/// How long the master listens after a `DISCOVER`.
pub const DISCOVER_LISTEN_US: u32 = DISCOVER_SLOTS * SLOT_US + 1_000;
/// A device starts its reply within this time after the request's delimiter.
pub const REPLY_DEADLINE_US: u32 = 2_000;
/// The master waits this long for a whole reply, then retries.
pub const REPLY_TIMEOUT_US: u32 = 8_000;
pub const RETRIES: u8 = 2;
/// A device that hears nothing addressed to it for this long drops its address (and works on its own).
pub const ADDRESS_TIMEOUT_MS: u32 = 3_000;
/// The master polls every device at least this often.
pub const POLL_MAX_INTERVAL_MS: u32 = 1_000;
/// The master polls devices that have an input unit this often.
pub const POLL_INPUT_INTERVAL_MS: u32 = 10;

/// `HELLO.kind` / `INFO.kind`: `vendor << 16 | product`.
pub mod kind {
    pub const VENDOR_OPENDYNKVM: u32 = 1;
    pub const TYPE_B_BOX: u32 = VENDOR_OPENDYNKVM << 16 | 1;
    pub const TYPE_A_BOX: u32 = VENDOR_OPENDYNKVM << 16 | 2;
}
