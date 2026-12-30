//! The KVM's audio without its hardware, for every board: the RP2354B's firmware and the
//! ESP32-S31's. Nothing here waits or touches a register, and only `le` allocates.
//!
//! - [`uac1`]: what a USB sound card (DAC) offers, from its descriptors, and the requests that set it up.
//! - [`pace`]: how many samples the next USB frame carries, from the DAC's own clock.
//! - [`ring`]: samples from one core or interrupt to another.
//! - [`source`]: one PC's stream, matched to the DAC's clock.
//! - [`mix`]: volumes and the sum.
//! - [`mic`]: the microphone, matched to the clock of the PC that hears it.
//! - [`tone`]: a test tone.
//! - [`wireless`]: what the mix and Bluetooth share, on a board that has both (the ESP32-S31 port).
//! - `sbc` and `voice` (feature `bluetooth`): Bluetooth Classic's codecs, for music and for speech.
//! - `le` (feature `le-audio`): LE Audio's, for both.
//!
//! Everything runs at 48 kHz, 16 bit: a stereo frame is `[left, right]`.
//!
//! What runs for every sample ([`source`], [`mix`]) lies in RAM on the RP2354B, code and filter: from flash, through a
//! cache that both cores' other code keeps pushing it out of, one PC's sound took 0.7 ms of every 1 ms (2026-12-30).
#![cfg_attr(not(test), no_std)]
// Only for the places in RAM below.
#![deny(unsafe_code)]

#[cfg(feature = "le-audio")]
pub mod le;
pub mod mic;
pub mod mix;
pub mod pace;
pub mod ring;
#[cfg(feature = "bluetooth")]
pub mod sbc;
pub mod source;
pub mod tone;
pub mod uac1;
#[cfg(feature = "bluetooth")]
pub mod voice;
pub mod wireless;

pub const RATE: u32 = 48_000;
/// Samples per channel in one 1 ms USB frame, nominally.
pub const FRAMES_PER_MS: usize = 48;
/// The most one USB frame carries: a DAC whose clock runs fast takes one more now and then.
pub const MAX_FRAMES: usize = FRAMES_PER_MS + 1;
/// Bytes of a stereo frame.
pub const FRAME_BYTES: usize = 4;
/// The largest playback packet.
pub const MAX_PACKET: usize = MAX_FRAMES * FRAME_BYTES;

/// One stereo sample.
pub type Frame = [i16; 2];

/// `frames` as a USB packet (little endian, left first); returns its length.
pub fn to_bytes(frames: &[Frame], out: &mut [u8]) -> usize {
    let mut n = 0;
    for (f, o) in frames.iter().zip(out.as_chunks_mut::<FRAME_BYTES>().0) {
        o[..2].copy_from_slice(&f[0].to_le_bytes());
        o[2..].copy_from_slice(&f[1].to_le_bytes());
        n += FRAME_BYTES;
    }
    n
}
