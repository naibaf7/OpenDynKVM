//! What the Bluetooth side and the mix share (the ESP32-S31 port only): the sound of a phone or a Bluetooth host, the
//! mix for a headset, the headset's microphone, the microphone for a host, and who is there. The Bluetooth side is on
//! one core, the mix in an interrupt on the other.
//!
//! [`Wireless`] is all zeros while nothing is connected, so that zeroed memory is a new one: it is large, and lies
//! outside the chip's internal RAM.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use crate::RATE;
use crate::ring::Ring;

/// The sample rate of a headset's microphone.
pub const SPEECH_HZ: u32 = 16_000;

/// A device's connection to the KVM's sound.
#[derive(Default)]
pub struct Link {
    connected: AtomicBool,
    streaming: AtomicBool,
}

impl Link {
    const fn new() -> Self {
        Link { connected: AtomicBool::new(false), streaming: AtomicBool::new(false) }
    }

    pub fn connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    pub fn streaming(&self) -> bool {
        self.streaming.load(Ordering::Relaxed)
    }

    pub fn set(&self, connected: bool, streaming: bool) {
        self.connected.store(connected, Ordering::Relaxed);
        self.streaming.store(streaming, Ordering::Relaxed);
    }
}

/// Which side of Bluetooth a headset is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Radio {
    Classic = 1,
    Le = 2,
}

pub struct Wireless {
    /// A phone's or a host's sound, at [`Wireless::input_rate`]: of the one that has it ([`Wireless::plays`]).
    pub input: Ring<8192>,
    /// The microphone for the host that hears it, at [`RATE`], the same on both channels.
    pub host_microphone: Ring<4096>,
    /// The mix for a headset, at [`RATE`].
    pub output: Ring<4096>,
    /// Its microphone, at [`SPEECH_HZ`], the same on both channels.
    pub microphone: Ring<2048>,
    pub phone: Link,
    pub headset: Link,
    /// Whose the headset is ([`Radio`]); 0: there is none.
    owner: AtomicU8,
    /// The voice link that carries the microphone is up; the mix goes over it as well, as speech.
    voice: AtomicBool,
    /// The headset has a microphone for calls.
    has_microphone: AtomicBool,
    input_rate: AtomicU32,
    /// Whose the input is ([`Radio`]); 0: nobody's.
    player: AtomicU8,
    /// What the player's own volume control takes away, of 32768.
    quieter: AtomicU32,
    /// The host slots that record, a bit each.
    recording: AtomicU8,
    /// From the settings: what hosts may have (bit 0 the mix, bit 1 the microphone).
    offer: AtomicU8,
    /// From the mix: there is something to hear; somebody wants the microphone.
    sounding: AtomicBool,
    microphone_wanted: AtomicBool,
}

impl Wireless {
    pub const fn new() -> Self {
        Self {
            input: Ring::new(),
            host_microphone: Ring::new(),
            output: Ring::new(),
            microphone: Ring::new(),
            phone: Link::new(),
            headset: Link::new(),
            owner: AtomicU8::new(0),
            voice: AtomicBool::new(false),
            has_microphone: AtomicBool::new(false),
            input_rate: AtomicU32::new(0),
            player: AtomicU8::new(0),
            quieter: AtomicU32::new(0),
            recording: AtomicU8::new(0),
            offer: AtomicU8::new(0),
            sounding: AtomicBool::new(false),
            microphone_wanted: AtomicBool::new(false),
        }
    }

    /// Takes the one headset there is room for, for `side`; false while the other side has one. Both sides run on one
    /// executor; and this may lie in RAM where an atomic exchange isn't one.
    pub fn take_headset(&self, side: Radio) -> bool {
        let owner = self.owner.load(Ordering::Relaxed);
        if owner == 0 {
            self.owner.store(side as u8, Ordering::Relaxed);
        }
        owner == 0 || owner == side as u8
    }

    /// `side`'s headset went. Nothing happens if it had none.
    pub fn leave_headset(&self, side: Radio) {
        if self.owner.load(Ordering::Relaxed) == side as u8 {
            self.headset.set(false, false);
            self.set_has_microphone(false);
            self.set_voice(false);
            self.owner.store(0, Ordering::Relaxed);
        }
    }

    pub fn input_rate(&self) -> u32 {
        match self.input_rate.load(Ordering::Relaxed) {
            0 => RATE,
            r => r,
        }
    }

    /// `side` starts to play at `hz`: the newest has the input, whoever had it before.
    pub fn start_input(&self, side: Radio, hz: u32) {
        self.player.store(side as u8, Ordering::Relaxed);
        self.input_rate.store(hz, Ordering::Relaxed);
        self.set_input_gain(32768);
    }

    /// Whether `side`'s sound, at `hz`, goes into the input. One that lost it gets it back once the other has stopped.
    pub fn plays(&self, side: Radio, hz: u32) -> bool {
        if self.player.load(Ordering::Relaxed) == 0 {
            self.start_input(side, hz);
        }
        self.player.load(Ordering::Relaxed) == side as u8
    }

    /// `side` stopped. Nothing happens if the input isn't its.
    pub fn stop_input(&self, side: Radio) {
        if self.player.load(Ordering::Relaxed) == side as u8 {
            self.player.store(0, Ordering::Relaxed);
            self.set_input_gain(32768);
        }
    }

    /// The player's own volume, as a factor in 1.15 fixed point.
    pub fn input_gain(&self) -> i32 {
        32768 - self.quieter.load(Ordering::Relaxed).min(32768) as i32
    }

    pub fn set_input_gain(&self, gain: i32) {
        self.quieter.store(32768 - gain.clamp(0, 32768) as u32, Ordering::Relaxed);
    }

    /// Whether the host in slot `slot` (from 0) records.
    pub fn recording(&self, slot: usize) -> bool {
        self.recording.load(Ordering::Relaxed) & 1 << slot != 0
    }

    pub fn set_recording(&self, slot: usize, on: bool) {
        let all = self.recording.load(Ordering::Relaxed) & !(1 << slot);
        self.recording.store(all | (on as u8) << slot, Ordering::Relaxed);
    }

    /// Whether the KVM's settings let hosts play into the mix, and let them have the microphone.
    pub fn offered(&self) -> (bool, bool) {
        let o = self.offer.load(Ordering::Relaxed);
        (o & 1 != 0, o & 2 != 0)
    }

    pub fn offer(&self, sound: bool, microphone: bool) {
        self.offer.store(sound as u8 | (microphone as u8) << 1, Ordering::Relaxed);
    }

    pub fn voice(&self) -> bool {
        self.voice.load(Ordering::Relaxed)
    }

    pub fn set_voice(&self, up: bool) {
        self.voice.store(up, Ordering::Relaxed);
    }

    pub fn has_microphone(&self) -> bool {
        self.has_microphone.load(Ordering::Relaxed)
    }

    pub fn set_has_microphone(&self, has: bool) {
        self.has_microphone.store(has, Ordering::Relaxed);
    }

    pub fn sounding(&self) -> bool {
        self.sounding.load(Ordering::Relaxed)
    }

    pub fn microphone_wanted(&self) -> bool {
        self.microphone_wanted.load(Ordering::Relaxed)
    }

    pub fn ask(&self, sounding: bool, microphone: bool) {
        self.sounding.store(sounding, Ordering::Relaxed);
        self.microphone_wanted.store(microphone, Ordering::Relaxed);
    }
}

impl Default for Wireless {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_headset_at_a_time() {
        let w = Box::new(Wireless::new());
        assert!(w.take_headset(Radio::Le) && w.take_headset(Radio::Le));
        w.headset.set(true, true);
        w.set_has_microphone(true);
        assert!(!w.take_headset(Radio::Classic));
        w.leave_headset(Radio::Classic);
        assert!(w.headset.connected());
        w.leave_headset(Radio::Le);
        assert!(!w.headset.connected() && !w.headset.streaming() && !w.has_microphone());
        assert!(w.take_headset(Radio::Classic));
    }

    #[test]
    fn the_newest_player_is_heard() {
        let w = Box::new(Wireless::new());
        assert_eq!((w.input_rate(), w.input_gain(), w.offered()), (RATE, 32768, (false, false)));
        assert!(w.plays(Radio::Classic, 44_100));
        assert_eq!(w.input_rate(), 44_100);
        w.start_input(Radio::Le, RATE);
        w.set_input_gain(1000);
        assert!(w.plays(Radio::Le, RATE) && !w.plays(Radio::Classic, 44_100));
        assert_eq!((w.input_rate(), w.input_gain()), (RATE, 1000));
        // The other's end changes nothing; this one's hands it back, at its rate and volume.
        w.stop_input(Radio::Classic);
        assert!(!w.plays(Radio::Classic, 44_100));
        w.stop_input(Radio::Le);
        assert!(w.plays(Radio::Classic, 44_100));
        assert_eq!((w.input_rate(), w.input_gain()), (44_100, 32768));
    }

    #[test]
    fn who_records() {
        let w = Box::new(Wireless::new());
        w.set_recording(2, true);
        w.set_recording(0, true);
        w.set_recording(2, false);
        assert_eq!([0, 1, 2, 3].map(|i| w.recording(i)), [true, false, false, false]);
    }
}
