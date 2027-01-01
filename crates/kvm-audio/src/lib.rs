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
//! Everything runs at 48 kHz; a stereo frame is `[left, right]`. The PCs and Bluetooth have 16 bits ([`Frame`]). The mix
//! has 24 ([`Wide`]), for a card that takes them: what its volumes and the resampling leave below the 16th bit is kept.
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
/// The largest packet to or from a card: stereo, 4 bytes a sample.
pub const MAX_PACKET: usize = MAX_FRAMES * 2 * 4;

/// One stereo sample of 16 bits.
pub type Frame = [i16; 2];
/// One of 24 bits.
pub type Wide = [i32; 2];

/// The largest 24-bit sample.
pub(crate) const WIDE_MAX: i32 = (1 << 23) - 1;

/// A 24-bit sample as a 16-bit one, rounded: one that came from 16 bits comes back as it was.
#[inline(always)]
pub fn narrow(v: i32) -> i16 {
    ((v + 128) >> 8).clamp(i16::MIN as i32, i16::MAX as i32) as i16
}

/// `frames` as a USB packet of `bytes` (2 to 4) per sample (little endian, left first; fewer bits than the bytes hold
/// are at the top, Audio Data Formats 1.0 §2.2.2); returns its length.
#[cfg_attr(all(target_arch = "arm", target_os = "none"), allow(unsafe_code), unsafe(link_section = ".data.ram_func"))]
#[inline(never)]
pub fn to_bytes(frames: &[Wide], bytes: u8, out: &mut [u8]) -> usize {
    fn all<const B: usize>(frames: &[Wide], out: &mut [u8], sample: impl Fn(i32) -> [u8; B]) -> usize {
        let samples = frames.as_flattened().iter().zip(out.as_chunks_mut::<B>().0);
        samples.map(|(v, o)| *o = sample(*v)).count() * B
    }
    match bytes {
        2 => all(frames, out, |v| narrow(v).to_le_bytes()),
        3 => all(frames, out, |v| {
            let [a, b, c, _] = v.to_le_bytes();
            [a, b, c]
        }),
        _ => all(frames, out, |v| (v << 8).to_le_bytes()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packets_of_every_size() {
        let mut out = [0xEE; MAX_PACKET];
        let f = [[0x12_3456, -2], [WIDE_MAX, -WIDE_MAX - 1]];
        assert_eq!(to_bytes(&f, 3, &mut out), 12);
        assert_eq!(out[..12], [0x56, 0x34, 0x12, 0xFE, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F, 0, 0, 0x80]);
        assert_eq!(to_bytes(&f, 4, &mut out), 16);
        assert_eq!(out[..8], [0, 0x56, 0x34, 0x12, 0, 0xFE, 0xFF, 0xFF]);
        assert_eq!(to_bytes(&f, 2, &mut out), 8);
        assert_eq!(out[..8], [0x34, 0x12, 0, 0, 0xFF, 0x7F, 0, 0x80]);
        assert_eq!(to_bytes(&[[0; 2]; MAX_FRAMES], 4, &mut out), MAX_PACKET);
        for v in i16::MIN..=i16::MAX {
            assert_eq!(narrow((v as i32) << 8), v);
        }
    }
}
