//! Who gets the channels of a USB host controller that has a fixed number of them, each good for any transfer (the
//! ESP32-S31 port's ESP32-S31, software.md §4.15). The firmware keeps the count here and moves the data itself.
//!
//! - An interrupt endpoint holds a channel for as long as its device is there.
//! - A sound card holds one for each of its streams while it is the sound output.
//! - Control transfers take one each while they run. One is always left for them, or nothing could be set up any more;
//!   a second one runs only on a channel nobody else has, and not while a device's endpoints are being opened
//!   ([`Channels::open`]): those take their channels at once and can't wait for it to end.

#[derive(Debug, Clone, Copy)]
pub struct Channels {
    total: u8,
    interrupt: u8,
    sound: u8,
    control: u8,
    opening: u8,
}

/// Control transfers at a time.
const CONTROL_MAX: u8 = 2;

impl Channels {
    pub const fn new(total: u8) -> Channels {
        Channels { total, interrupt: 0, sound: 0, control: 0, opening: 0 }
    }

    /// Channels nobody holds for good, but for the one of the control transfers.
    pub fn free(&self) -> u8 {
        self.total - 1 - self.interrupt - self.sound
    }

    /// Channels held for good (interrupt endpoints and sound streams), and how many there are for that.
    pub fn held(&self) -> (u8, u8) {
        (self.interrupt + self.sound, self.total - 1)
    }

    /// A channel for an interrupt endpoint.
    #[must_use]
    pub fn take_interrupt(&mut self) -> bool {
        let ok = self.free() > 0;
        self.interrupt += ok as u8;
        ok
    }

    pub fn give_interrupt(&mut self) {
        self.interrupt = self.interrupt.saturating_sub(1);
    }

    /// Channels for a sound card's `n` streams: all of them or none.
    #[must_use]
    pub fn take_sound(&mut self, n: u8) -> bool {
        let ok = self.free() >= n;
        self.sound += if ok { n } else { 0 };
        ok
    }

    pub fn give_sound(&mut self, n: u8) {
        self.sound = self.sound.saturating_sub(n);
    }

    /// A channel for a control transfer; if there is none now, there will be once another one ends.
    #[must_use]
    pub fn take_control(&mut self) -> bool {
        let second = self.control < CONTROL_MAX && self.opening == 0 && self.free() >= self.control;
        let ok = self.control == 0 || second;
        self.control += ok as u8;
        ok
    }

    pub fn give_control(&mut self) {
        self.control = self.control.saturating_sub(1);
    }

    /// Channels are about to be taken for good: no second control transfer starts until [`Self::opened`].
    pub fn open(&mut self) {
        self.opening += 1;
    }

    /// Every channel [`Self::free`] counts is there to be taken: no second control transfer is running.
    pub fn is_clear(&self) -> bool {
        self.control <= 1
    }

    pub fn opened(&mut self) {
        self.opening = self.opening.saturating_sub(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn in_use(c: &Channels) -> u8 {
        c.interrupt + c.sound + c.control
    }

    #[test]
    fn without_a_sound_card_the_devices_get_all_but_one() {
        let mut c = Channels::new(16);
        assert_eq!((0..20).filter(|_| c.take_interrupt()).count(), 15);
        assert!(!c.take_sound(1));
        assert!(c.take_control());
        assert!(!c.take_control());
        assert_eq!(in_use(&c), 16);
    }

    #[test]
    fn a_sound_card_gets_what_it_needs_and_gives_it_back() {
        let mut c = Channels::new(16);
        assert!(c.take_sound(3));
        assert_eq!((0..20).filter(|_| c.take_interrupt()).count(), 12);
        assert_eq!(c.held(), (15, 15));
        c.give_sound(3);
        assert_eq!(c.held(), (12, 15));
        assert_eq!((0..20).filter(|_| c.take_interrupt()).count(), 3);
        // One device's endpoint goes: room for playback, not for a microphone as well.
        c.give_interrupt();
        assert!(!c.take_sound(2));
        assert!(c.take_sound(1));
    }

    #[test]
    fn a_second_control_transfer_only_on_a_spare_channel() {
        let mut c = Channels::new(16);
        assert!(c.take_control() && c.take_control() && !c.take_control());
        c.give_control();
        // While a device opens its endpoints, only one runs.
        c.open();
        assert!(c.is_clear() && !c.take_control());
        assert_eq!((0..20).filter(|_| c.take_interrupt()).count(), 15);
        assert_eq!(in_use(&c), 16);
        c.opened();
        assert!(!c.take_control());
        c.give_interrupt();
        assert!(c.take_control());
        assert_eq!(in_use(&c), 16);
    }

    /// Whatever happens in whatever order, no more channels are held than there are, and none that was promised is
    /// missing: what is taken for good while the way is clear, is there.
    #[test]
    fn never_more_than_there_are() {
        let mut c = Channels::new(16);
        let mut x = 1u32;
        let (mut cards, mut open) = (0u8, false);
        for _ in 0..200_000 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            match x % 8 {
                0 | 1 if open && c.is_clear() => drop(c.take_interrupt()),
                2 if c.interrupt > 0 => c.give_interrupt(),
                3 if open && c.is_clear() && cards == 0 && c.take_sound(1 + (x >> 8) as u8 % 3) => cards = c.sound,
                4 if cards > 0 => c.give_sound(core::mem::take(&mut cards)),
                5 => drop(c.take_control()),
                6 if c.control > 0 => c.give_control(),
                7 if open => {
                    c.opened();
                    open = false;
                }
                7 => {
                    c.open();
                    open = true;
                }
                _ => {}
            }
            assert!(in_use(&c) <= 16, "{c:?}");
        }
    }
}
