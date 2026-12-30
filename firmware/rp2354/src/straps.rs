//! The RP2354B's pins and which board this is (scratch/4USB_firmware_plan.md §1–§3).
//!
//! One image runs on 0.12.0, 0.21.0 and 1.0.0 (0.21.0 as produced: the same pins). The pins that differ are driven only after [`straps`] (and, on 0.21.0, the
//! TUSB320s in `middle::probe`) said which board it is; until then they keep their reset state, which on 0.21.0 is the
//! recovery path (both USB switches on their 10 kΩ pull-downs: PC4 ↔ the RP2354B).
//!
//! Common to both:
//!
//! | GPIO | Net | | GPIO | Net |
//! |---|---|---|---|---|
//! | 16–19 | AT1 MISO/CS/SCK/MOSI (SPI0) | | 44–47 | AT2 MISO/CS/SCK/MOSI (SPI1) |
//! | 12 / 13 / 14 | AT1 IRQ / NRST / BOOT0 | | 38 / 39 / 43 | AT2 IRQ / NRST / BOOT0 |
//! | 6 | HUB1_RST (open drain, shared with AT1 PB1) | | 35 | HUB2_RST (open drain, shared with AT2 PB1) |
//! | 20 / 21 / 22 / 23 | KB router SEL0 / SEL1, VBUS enable / fault | | 24 / 25 / 26 / 27 | MS, likewise |
//! | 34 / 37 / 32 / 33 | Aux 2 router SEL0 / SEL1, VBUS enable / fault | | 2 / 3 | Hub-0 RESET_N / VBUS_DET |
//! | 8 / 10 | Aux 1 VBUS enable / fault (0.19.0 on; no router) | | 15 | LED data (via 74AHCT1G125) |
//! | 11 | KEY (MX switch to GND) | | 36 | DBG_TX (UART1 TX); 10 kΩ up on 1.0.0, its strap |
//! | 9 / 28 / 29 | Bluetooth module EN, UART0 TX / RX | | 40 | ADC: VSNS (VBUS or +5V × 47/147) |
//!
//! What differs:
//!
//! | GPIO | 0.12.0 ([`Kind::Legacy`]) | 0.21.0, 1.0.0 ([`Kind::Rear4`]) |
//! |---|---|---|
//! | 0 | SVC_SEL, 100 kΩ up: low = Hub-0, high = the PWR/SERVICE port | SVC_SEL (S_RP), 10 kΩ down: high = Hub-0, low = the recovery link to PC4 |
//! | 1 | PWR_ST (input): high = powered by the PWR port | PC4_SEL (S_PC), 10 kΩ down: high = AT32F405 #2, low = parked / recovery |
//! | 4 / 5 | unconnected | I2C0 SDA / SCL to both TUSB320LAI (4.7 kΩ up) |
//! | 7 | unconnected | TC_INT_N (both TUSB320s, wired-OR) |
//! | 30 / 31 | unconnected | PMUX_L / PMUX_R (three-state, 1 kΩ into the half muxes' CP2) |
//! | 40 | VSNS_PWR (the PWR port's VBUS) | VSNS_5V (the +5V rail) |
//! | 41 / 42 | RP_CC1 / RP_CC2 (ADC) | PMUX_M (three-state) / ST_M (U_M's ST, 10 kΩ up; low = 5V_R) |

use embassy_rp::gpio::{Flex, Pull};
use embassy_time::Timer;

use crate::board::Kind;

/// The straps read at boot, before any differing pin is driven.
#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
pub struct Straps {
    /// S0: GPIO0 with the pad pull-up. Low only against 0.21.0's 10 kΩ pull-down.
    pub s0: bool,
    /// S0′: GPIO0 without a pull: must agree with S0, or the pin floats.
    pub s0_bare: bool,
    /// S1: GPIO4 and GPIO5 with the pad pull-down. High only against 0.21.0's I2C pull-ups.
    pub s1: bool,
    /// S3: GPIO10 (Aux 1's FAULT pull-up, 0.19.0 on).
    pub s3: bool,
    /// S4: GPIO36 (DBG_TX) with the pad pull-down. High only against 1.0.0's 10 kΩ pull-up.
    pub s4: bool,
}

impl Straps {
    /// GPIO0's strap reads the same with and without the pad's pull: it is a resistor, not a floating pin.
    pub const fn consistent(&self) -> bool {
        self.s0 == self.s0_bare
    }

    /// The 0.21.0 strap: GPIO0 pulled down and the I2C bus pulled up. Then the TUSB320s are asked (S2).
    pub const fn rear4(&self) -> bool {
        self.consistent() && !self.s0 && self.s1
    }

    /// The board, given which TUSB320s answered (only asked where [`Straps::rear4`]). A 0.21.0 strap with neither
    /// is a degraded 0.21.0: its GPIO0 strap can only come from that board. 1.0.0 is 0.21.0 with one more strap (S4).
    pub const fn kind(&self, pc3: bool, pc4: bool) -> Kind {
        if self.consistent() && !self.s0 {
            let hw = if self.s4 { kvm_proto::HARDWARE_VERSION_1 } else { kvm_proto::HARDWARE_VERSION_PCS4 };
            Kind::Rear4 { hw, pc3, pc4 }
        } else {
            Kind::Legacy { aux1: self.s3 }
        }
    }
}

/// Five reads 200 µs apart, all high.
async fn steady_high<'d>(pins: &mut [&mut Flex<'d>]) -> bool {
    Timer::after_millis(1).await;
    let mut high = true;
    for _ in 0..5 {
        high &= pins.iter().all(|p| p.is_high());
        Timer::after_micros(200).await;
    }
    high
}

/// Reads the straps (about 8 ms). The pins are left as inputs without a pull, except GPIO10 (pulled down where
/// nothing pulls it up, as [`has_aux1`] did) and GPIO4/5 (pulled down unless the strap shows the I2C pull-ups).
pub async fn read<'a, 'b>(
    gpio0: &mut Flex<'a>,
    gpio4: &mut Flex<'a>,
    gpio5: &mut Flex<'a>,
    gpio10: &mut Flex<'b>,
    gpio36: &mut Flex<'a>,
) -> Straps {
    gpio0.set_as_input();
    gpio0.set_pull(Pull::Up);
    let s0 = steady_high(&mut [&mut *gpio0]).await;
    gpio0.set_pull(Pull::None);
    // The pad's pull just went: without one a floating pin keeps its level a while, so wait for a resistor to win.
    Timer::after_millis(1).await;
    let s0_bare = steady_high(&mut [&mut *gpio0]).await;

    for p in [&mut *gpio4, &mut *gpio5] {
        p.set_as_input();
        p.set_pull(Pull::Down);
    }
    let s1 = steady_high(&mut [&mut *gpio4, &mut *gpio5]).await;
    if s1 {
        gpio4.set_pull(Pull::None);
        gpio5.set_pull(Pull::None);
    }

    gpio10.set_as_input();
    gpio10.set_pull(Pull::Down);
    let s3 = steady_high(&mut [&mut *gpio10]).await;
    // Pulled up from here on where it is (the power task reads it), held low where it isn't.
    gpio10.set_pull(if s3 { Pull::None } else { Pull::Down });

    // An adapter on DBG_TX has its RX there, an input: only a pull-up on the board lifts it.
    gpio36.set_as_input();
    gpio36.set_pull(Pull::Down);
    let s4 = steady_high(&mut [&mut *gpio36]).await;
    gpio36.set_pull(Pull::None);
    Straps { s0, s0_bare, s1, s3, s4 }
}
