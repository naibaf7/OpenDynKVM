//! RP2354B ↔ AT32F405 links over SPI (software.md §6), and the Bluetooth coprocessor link over UART ([`bt`]).
//!
//! Every SPI transaction exchanges one [`frame`] in each direction. [`arq::Arq`] turns that lockstep exchange into an
//! exactly-once, in-order message stream; [`msg`] defines the messages.

pub mod arq;
pub mod bt;
pub mod frame;
pub mod msg;

pub use arq::{Arq, Msg, Prio};
pub use bt::BtMsg;
pub use frame::{FRAME_LEN, Frame, FrameError, MAX_MSG};
pub use msg::LinkMsg;

/// Link protocol version carried in `Hello`. 2: the AT32F405's second USB device (OTGFS1, the middle rear port),
/// its modes and the LINK box pipe. 3: the PCs' sound (`frame::flags::AUDIO`, `LinkMsg::Audio` and `Volume`).
/// 4: `Volume` says whether the PC records. The RP2354B programs an AT32F405 that speaks another version, whatever its
/// firmware version says.
pub const PROTOCOL_VERSION: u8 = 4;
