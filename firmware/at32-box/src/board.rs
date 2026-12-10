//! Pins of the extension boxes' AT32F405 (hardware/typeB/board.py and typeA/board.py, block 6). Both boards share
//! one map; PC14 tells them apart.
//!
//! | Pin | Both | Type B | Type A |
//! |---|---|---|---|
//! | PA0 | the monitor's HPD (input) | | |
//! | PA1 | `MUX_EN` (both muxes) | | |
//! | PA3 | Port A's VBUS × 10/32 (the TPS2121's PR1 tap; analog, ADC1_IN3: vbus.rs) | | |
//! | PA4 / PA5 | | PI3DPX1203B `PRSNT#` (high = power-down) / - | PC A / PC B HPD FET gate (low = HPD high, input = HPD low) |
//! | PA6 | | | PC C HPD FET gate (low = HPD high, input = HPD low) |
//! | PA7 | the status LED's data | | |
//! | PA8 / PB4 | | | I2C3 SCL / SDA: PC C's DDC |
//! | PA11 / PA12 | Port B's D− / D+: OTGFS1, a USB host for the next box | | |
//! | PA15 | | | PI3HDX12311 `HPD` (low > 2 ms = unplug, clears its SCDC state) |
//! | PB0 / PB1 | MUX 1 `D_AB_SEL` / `SIDEBAND_SEL` | | |
//! | PB2 / PF6 | MUX 2 `D_AB_SEL` / `SIDEBAND_SEL` | | |
//! | PB6 / PB7 | | | I2C1 SCL / SDA: PC A's DDC |
//! | PB8 / PB9 | | | the monitor's DDC (bit-banged EDID read) |
//! | PB10 / PB3 | | | I2C2 SCL / SDA: PC B's DDC |
//! | PB12 / PB13 | `FAULT_A` / `FAULT_B` (TPS2552, low = tripped) | | |
//! | OTGHS1_D− / D+ (pins 26 / 27) | Port A: OTGHS1, a USB device for the master (dedicated pins, no GPIO, no mux) | | |
//! | PC13 | the button (low = pressed; this chip's pull-up) | | |
//! | PC14 | board: low = Type B, high = Type A | | |
//! | PF0 / PF1 | the 12 MHz crystal: OTGHS1's PHY and the PLL (OTGFS1's 48 MHz) | | |

use at32f4xx_pac::at32f405 as pac;
use pac::gpioa::RegisterBlock as Gpio;

#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum Board {
    TypeA,
    TypeB,
}

pub const MODE_INPUT: u32 = 0b00;
pub const MODE_OUTPUT: u32 = 0b01;
pub const MODE_MUX: u32 = 0b10;
pub const MODE_ANALOG: u32 = 0b11;
pub const PULL_UP: u32 = 0b01;
const MUX_I2C: u32 = 4;

pub fn gpioa() -> &'static Gpio {
    // SAFETY: MMIO; every access is a single-bit set/clear write or a read-modify-write at init.
    unsafe { &*pac::GPIOA::ptr() }
}
pub fn gpiob() -> &'static Gpio {
    unsafe { &*pac::GPIOB::ptr() }
}
pub fn gpioc() -> &'static Gpio {
    unsafe { &*pac::GPIOC::ptr() }
}
pub fn gpiof() -> &'static Gpio {
    unsafe { &*pac::GPIOF::ptr() }
}

/// A pin: its port and number.
#[derive(Clone, Copy)]
pub struct Pin(pub fn() -> &'static Gpio, pub u32);

impl Pin {
    pub fn set(self, high: bool) {
        let g = (self.0)();
        if high {
            g.scr().write(|w| unsafe { w.bits(1 << self.1) });
        } else {
            g.clr().write(|w| unsafe { w.bits(1 << self.1) });
        }
    }

    pub fn is_high(self) -> bool {
        (self.0)().idt().read().bits() & (1 << self.1) != 0
    }

    fn mode(self, mode: u32) {
        let g = (self.0)();
        g.cfgr().modify(|r, w| unsafe { w.bits(field2(r.bits(), self.1, mode)) });
    }

    fn open_drain(self) {
        let g = (self.0)();
        g.omode().modify(|r, w| unsafe { w.bits(r.bits() | 1 << self.1) });
    }

    fn pull_up(self) {
        let g = (self.0)();
        g.pull().modify(|r, w| unsafe { w.bits(field2(r.bits(), self.1, PULL_UP)) });
    }

    fn mux(self, func: u32) {
        let g = (self.0)();
        let p = self.1;
        if p < 8 {
            g.muxl().modify(|r, w| unsafe { w.bits(r.bits() & !(0xF << (4 * p)) | func << (4 * p)) });
        } else {
            let q = p - 8;
            g.muxh().modify(|r, w| unsafe { w.bits(r.bits() & !(0xF << (4 * q)) | func << (4 * q)) });
        }
        self.mode(MODE_MUX);
    }

    /// A push-pull output, set to `high` before it drives.
    pub fn output(self, high: bool) {
        self.set(high);
        self.mode(MODE_OUTPUT);
    }

    /// An open-drain output, released (high through the board's pull-up).
    pub fn output_od(self) {
        self.set(true);
        self.open_drain();
        self.mode(MODE_OUTPUT);
    }

    pub fn input(self) {
        self.mode(MODE_INPUT);
    }

    /// For the ADC: the digital input off (it would sit between its thresholds).
    pub fn analog(self) {
        self.mode(MODE_ANALOG);
    }
}

/// Sets the 2-bit field of pin `p`.
fn field2(old: u32, p: u32, v: u32) -> u32 {
    (old & !(0b11 << (2 * p))) | (v << (2 * p))
}

pub const MON_HPD: Pin = Pin(gpioa, 0);
pub const MUX_EN: Pin = Pin(gpioa, 1);
/// Port A's VBUS through the TPS2121's PR1 divider (22k / 10k: 1.56 V at 5 V), ADC1_IN3.
pub const VBUS_A: Pin = Pin(gpioa, 3);
/// Type B: the redriver's `PRSNT#`, high = power-down (its 10k pull-down runs it while this chip is in reset).
pub const RD_PRSNT_N: Pin = Pin(gpioa, 4);
/// Type A: the gates of the 2N7002s that pull the PCs' HPD low (2026-12-02). Each gate has 100k up to its PC's own
/// +5 V (pin 18), so HPD is low whenever this pin lets go - in reset, unpowered, or as an input. Driven low, the FET
/// is off and HPD goes up through 1k to that +5 V. Never driven high: the gate sits at 5 V (the pin is 5 V tolerant
/// only as an input). See [`hpd_assert`].
pub const HPD_A: Pin = Pin(gpioa, 4);
pub const HPD_B: Pin = Pin(gpioa, 5);
pub const HPD_C: Pin = Pin(gpioa, 6);
pub const LED: Pin = Pin(gpioa, 7);
/// Type A: the redriver's HPD input (3.3 V; its 100k pull-down holds unplug mode while this chip is in reset).
pub const RD_HPD: Pin = Pin(gpioa, 15);
pub const MUX1_AB: Pin = Pin(gpiob, 0);
pub const MUX1_SB: Pin = Pin(gpiob, 1);
pub const MUX2_AB: Pin = Pin(gpiob, 2);
pub const MUX2_SB: Pin = Pin(gpiof, 6);
pub const MON_SCL: Pin = Pin(gpiob, 8);
pub const MON_SDA: Pin = Pin(gpiob, 9);
pub const FAULT_A: Pin = Pin(gpiob, 12);
pub const FAULT_B: Pin = Pin(gpiob, 13);
pub const BUTTON: Pin = Pin(gpioc, 13);
pub const BOARD_ID: Pin = Pin(gpioc, 14);
/// The PCs' HPD on Type A, by input.
pub const HPD: [Pin; 3] = [HPD_A, HPD_B, HPD_C];
/// I2C SCL / SDA per input on Type A (I2C1, I2C2, I2C3).
const DDC_PINS: [(Pin, Pin); 3] = [(Pin(gpiob, 6), Pin(gpiob, 7)), (Pin(gpiob, 10), Pin(gpiob, 3)), (Pin(gpioa, 8), Pin(gpiob, 4))];

/// Clocks the ports, reads the board strap and sets every pin up for that board. The muxes keep their pull-ups'
/// state (Port A, enabled) until the firmware selects an input.
pub fn init() -> Board {
    let crm = unsafe { &*pac::CRM::ptr() };
    crm.ahben1().modify(|_, w| w.gpioa().set_bit().gpiob().set_bit().gpioc().set_bit().gpiof().set_bit());
    // the strap has its own 10k; PC14 is an input after reset
    cortex_m::asm::delay(1_000);
    let board = if BOARD_ID.is_high() { Board::TypeA } else { Board::TypeB };

    for p in [MON_HPD, BUTTON, BOARD_ID, FAULT_A, FAULT_B] {
        p.input();
    }
    BUTTON.pull_up(); // the boards have no pull-up of their own on PC13: this chip's
    VBUS_A.analog();
    MUX_EN.output(true);
    for p in [MUX1_AB, MUX1_SB, MUX2_AB, MUX2_SB] {
        p.output(false);
    }
    LED.output(false);
    match board {
        Board::TypeB => {
            RD_PRSNT_N.output(true); // off until an input is selected and the monitor is there (video.rs)
        }
        Board::TypeA => {
            for p in HPD {
                hpd_assert(p, false); // HPD low until there is an EDID to give
            }
            RD_HPD.output(false);
            MON_SCL.output_od();
            MON_SDA.output_od();
            for (scl, sda) in DDC_PINS {
                for p in [scl, sda] {
                    p.open_drain();
                    p.mux(MUX_I2C);
                }
            }
        }
    }
    board
}

/// Type A: a PC's HPD high (`on`: the gate pulled low) or low (the pin an input: the gate's 100k to the PC's +5 V
/// turns the FET on).
pub fn hpd_assert(pin: Pin, on: bool) {
    if on {
        pin.output(false);
    } else {
        pin.input();
    }
}

/// The chip's 96-bit unique ID (RM v2.02, device electronic signature: UID[95:0] at 0x1FFF_F7E8).
pub fn uid() -> [u8; 12] {
    let mut out = [0u8; 12];
    for (k, chunk) in out.chunks_mut(4).enumerate() {
        // SAFETY: the read-only device electronic signature.
        let w = unsafe { core::ptr::read_volatile((0x1FFF_F7E8 + 4 * k) as *const u32) };
        chunk.copy_from_slice(&w.to_le_bytes());
    }
    out
}

/// The DWT cycle counter, for the µs timing the 1 ms time driver can't give (the LED's bits, the DDC's clock).
pub mod cycles {
    use crate::clocks::SYSCLK_HZ;

    pub fn init(mut dcb: cortex_m::peripheral::DCB, mut dwt: cortex_m::peripheral::DWT) {
        dcb.enable_trace();
        dwt.enable_cycle_counter();
    }

    pub fn now() -> u32 {
        cortex_m::peripheral::DWT::cycle_count()
    }

    pub const fn from_us(us: u32) -> u32 {
        us * (SYSCLK_HZ / 1_000_000)
    }

    /// Spins until `now() - start >= cycles`.
    pub fn wait_since(start: u32, cycles: u32) {
        while now().wrapping_sub(start) < cycles {}
    }
}
