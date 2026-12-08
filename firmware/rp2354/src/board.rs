//! RP2354B pins and which board this is (scratch/4USB_firmware_plan.md §1–§3).
//!
//! One image runs on two boards. The pins that differ are driven only after [`straps`] (and, on 0.21.0, the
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
//! | 11 | KEY (MX switch to GND) | | 36 | DBG_TX (UART1 TX) |
//! | 9 / 28 / 29 | Bluetooth module EN, UART0 TX / RX | | 40 | ADC: VSNS (VBUS or +5V × 47/147) |
//!
//! What differs:
//!
//! | GPIO | 0.12.0 ([`Kind::Legacy`]) | 0.21.0 ([`Kind::Rear4`]) |
//! |---|---|---|
//! | 0 | SVC_SEL, 100 kΩ up: low = Hub-0, high = the PWR/SERVICE port | SVC_SEL (S_RP), 10 kΩ down: high = Hub-0, low = the recovery link to PC4 |
//! | 1 | PWR_ST (input): high = powered by the PWR port | PC4_SEL (S_PC), 10 kΩ down: high = AT32F405 #2, low = parked / recovery |
//! | 4 / 5 | unconnected | I2C0 SDA / SCL to both TUSB320LAI (4.7 kΩ up) |
//! | 7 | unconnected | TC_INT_N (both TUSB320s, wired-OR) |
//! | 30 / 31 | unconnected | PMUX_L / PMUX_R (three-state, 1 kΩ into the half muxes' CP2) |
//! | 40 | VSNS_PWR (the PWR port's VBUS) | VSNS_5V (the +5V rail) |
//! | 41 / 42 | RP_CC1 / RP_CC2 (ADC) | PMUX_M (three-state) / ST_M (U_M's ST, 10 kΩ up; low = 5V_R) |

use core::sync::atomic::AtomicU32;

use embassy_rp::gpio::{Flex, Level, Output, Pull};
use embassy_time::Timer;
use kvm_core::Route;
use kvm_proto::ctrl::Pc;

/// Self-test bits of the detection (`selftest::BOARD`, `MIDDLE3`, `MIDDLE4`), set once at boot.
pub static SELFTEST: AtomicU32 = AtomicU32::new(0);

/// Which board, decided once at boot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum Kind {
    /// 0.12.0 up to 0.19.0: two rear PCs and the PWR/SERVICE port; `aux1` from 0.19.0 on.
    Legacy { aux1: bool },
    /// 0.21.0: four rear PCs. `pc3` / `pc4`: that port's TUSB320 answered. Neither did: degraded, PC3 and PC4 off and
    /// GPIO1 never driven.
    Rear4 { pc3: bool, pc4: bool },
}

impl Kind {
    pub const fn rear4(self) -> bool {
        matches!(self, Kind::Rear4 { .. })
    }

    /// A 0.21.0 board whose middle ports didn't answer: PC1, PC2 and the front ports only.
    pub const fn degraded(self) -> bool {
        matches!(self, Kind::Rear4 { pc3: false, pc4: false })
    }

    /// The middle port of `pc` is in use (its TUSB320 answered).
    pub const fn middle(self, pc: Pc) -> bool {
        match (self, pc) {
            (Kind::Rear4 { pc3, .. }, Pc::Pc3) => pc3,
            (Kind::Rear4 { pc4, .. }, Pc::Pc4) => pc4,
            _ => false,
        }
    }

    pub const fn aux1(self) -> bool {
        match self {
            Kind::Legacy { aux1 } => aux1,
            Kind::Rear4 { .. } => true,
        }
    }

    pub const fn hardware(self) -> (u8, u8, u8) {
        match self {
            Kind::Legacy { aux1: false } => kvm_proto::HARDWARE_VERSION,
            Kind::Legacy { aux1: true } => (0, 19, 0),
            Kind::Rear4 { .. } => kvm_proto::HARDWARE_VERSION_PCS4,
        }
    }
}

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
    /// is a degraded 0.21.0: its GPIO0 strap can only come from that board.
    pub const fn kind(&self, pc3: bool, pc4: bool) -> Kind {
        if self.consistent() && !self.s0 { Kind::Rear4 { pc3, pc4 } } else { Kind::Legacy { aux1: self.s3 } }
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

/// Reads the straps (about 4 ms). The pins are left as inputs without a pull, except GPIO10 (pulled down where
/// nothing pulls it up, as [`has_aux1`] did) and GPIO4/5 (pulled down unless the strap shows the I2C pull-ups).
pub async fn straps<'a, 'b>(
    gpio0: &mut Flex<'a>,
    gpio4: &mut Flex<'a>,
    gpio5: &mut Flex<'a>,
    gpio10: &mut Flex<'b>,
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
    Straps { s0, s0_bare, s1, s3 }
}

/// A front port's TS3USB3031 select lines.
pub struct Router {
    pub sel0: Output<'static>,
    pub sel1: Output<'static>,
}

/// One front port: its router (none on Aux 1, which sits on Hub-0 alone) and its TPS2553 enable.
pub struct FrontPort {
    pub router: Option<Router>,
    pub en: Output<'static>,
}

impl FrontPort {
    /// SEL1/SEL0: MHL = Hub-0 `1,0` (power-up default, the KVM path), USB2 = Hub-1/PC1 `0,1`, USB1 = Hub-2/PC2
    /// `0,0`, off `1,1`. Nothing on a port without a router: its device is always on Hub-0 (the engine never routes
    /// it elsewhere). PC3 and PC4 have no hub: the engine never routes a port to them.
    pub fn route(&mut self, r: Route) {
        let Some(router) = &mut self.router else { return };
        let (s1, s0) = match r {
            Route::Kvm => (true, false),
            Route::Pc(Pc::Pc1) => (false, true),
            Route::Pc(Pc::Pc2) => (false, false),
            Route::Pc(Pc::Pc3 | Pc::Pc4) | Route::Off => (true, true),
        };
        // Off first, so the device never sees two hubs at once.
        router.sel1.set_high();
        router.sel0.set_high();
        router.sel1.set_level(Level::from(s1));
        router.sel0.set_level(Level::from(s0));
    }

    pub fn power(&mut self, on: bool) {
        self.en.set_level(Level::from(on));
    }
}

/// Reset and boot-mode lines of one AT32F405, and the reset of the PC hub it sits on.
pub struct At32Lines {
    /// Released (input) normally; driven low to reset. The AT32 has its own pull-up and a 100 nF on NRST.
    nrst: Flex<'static>,
    pub boot0: Output<'static>,
    /// `HUBn_RST`, shared with the AT32's PB1 and the hub's 10 kΩ/100 nF power-on reset: released normally.
    hub_rst: Flex<'static>,
    /// AT32F405 #2 on 0.21.0: PC4_SEL (S_PC). Low parks PC4 on the open recovery link while the chip is reprogrammed or
    /// in its ROM, so PC4 never sees the ROM's DFU device on OTGFS1 (4USB §3.4).
    pc_sel: Option<Output<'static>>,
}

/// Drives an open-drain line low, or releases it.
fn open_drain(pin: &mut Flex<'static>, low: bool) {
    if low {
        pin.set_low();
        pin.set_as_output();
    } else {
        pin.set_as_input();
    }
}

impl At32Lines {
    pub fn new(
        mut nrst: Flex<'static>,
        boot0: Output<'static>,
        mut hub_rst: Flex<'static>,
        pc_sel: Option<Output<'static>>,
    ) -> Self {
        open_drain(&mut nrst, false);
        open_drain(&mut hub_rst, false);
        At32Lines { nrst, boot0, hub_rst, pc_sel }
    }

    pub fn set_reset(&mut self, asserted: bool) {
        open_drain(&mut self.nrst, asserted);
    }

    /// Holds the PC hub in reset, so the PC cannot see the AT32's ROM DFU device while it is being flashed; on 0.21.0
    /// AT32F405 #2's middle port (PC4) is parked too.
    pub fn hold_hub(&mut self, asserted: bool) {
        open_drain(&mut self.hub_rst, asserted);
        self.park(asserted);
    }

    /// PC4 off AT32F405 #2 (0.21.0; nothing elsewhere).
    pub fn park(&mut self, parked: bool) {
        if let Some(p) = &mut self.pc_sel {
            p.set_level(Level::from(!parked));
        }
    }
}

pub struct Board {
    pub kind: Kind,
    /// By `Port` index. Aux 1's enable (GPIO8) is driven low on a board without it too, where the pin is unconnected.
    pub ports: [FrontPort; kvm_proto::ctrl::PORTS],
    pub hub0_rst: Output<'static>,
    /// Held high: tells Hub-0 its upstream is powered, so it connects to the RP2354B.
    pub _hub0_vbus: Output<'static>,
    /// GPIO0, driven only once the board is known ([`Board::usb_to_hub0`]).
    svc_sel: Output<'static>,
    /// 0.21.0, middle ports found: PMUX_L, PMUX_R, PMUX_M (three-state, [`Board::prefer`]).
    pub pmux: Option<[Flex<'static>; 3]>,
}

impl Board {
    pub fn new(
        kind: Kind,
        ports: [FrontPort; kvm_proto::ctrl::PORTS],
        hub0_rst: Output<'static>,
        hub0_vbus: Output<'static>,
        svc_sel: Output<'static>,
        pmux: Option<[Flex<'static>; 3]>,
    ) -> Self {
        let mut b = Board { kind, ports, hub0_rst, _hub0_vbus: hub0_vbus, svc_sel, pmux };
        b.usb_to_hub0();
        b.prefer(None);
        b
    }

    /// The level of GPIO0 that puts the RP2354B's USB on Hub-0: low on 0.12.0, high on 0.21.0.
    pub const fn hub0_level(kind: Kind) -> Level {
        if kind.rear4() { Level::High } else { Level::Low }
    }

    pub fn usb_to_hub0(&mut self) {
        self.svc_sel.set_level(Self::hub0_level(self.kind));
    }

    /// Before the jump into the boot ROM's UF2 bootloader: its drive appears on the PWR/SERVICE port (0.12.0, SVC_SEL
    /// high, which in the ROM only its pull-up holds: errata E2) or on PC4 (0.21.0: both switches low, where their
    /// pull-downs hold them in the ROM too). The caller drives GPIO1 low on 0.21.0 ([`At32Lines::park`] is on core 1;
    /// `system::reboots` drives the pin itself).
    pub fn usb_to_recovery(&mut self) {
        self.svc_sel.set_level(if self.kind.rear4() { Level::Low } else { Level::High });
    }

    /// The power muxes' preference (0.21.0): None releases all three (automatic). PC n: the half mux of its side
    /// takes it (PC1 / PC2 = IN1 = low, PC3 / PC4 = IN2 = high), the middle mux takes that side (left = IN1 = low,
    /// right = IN2 = high), the other half mux stays automatic. A preferred input without power is passed over by the
    /// muxes themselves.
    pub fn prefer(&mut self, pc: Option<Pc>) {
        let Some(pins) = &mut self.pmux else { return };
        // (L, R, M): None = released.
        let want = match pc {
            None => [None, None, None],
            Some(Pc::Pc1) => [Some(false), None, Some(false)],
            Some(Pc::Pc3) => [Some(true), None, Some(false)],
            Some(Pc::Pc2) => [None, Some(false), Some(true)],
            Some(Pc::Pc4) => [None, Some(true), Some(true)],
        };
        for (pin, w) in pins.iter_mut().zip(want) {
            pin.set_pull(Pull::None);
            match w {
                None => pin.set_as_input(),
                Some(high) => {
                    pin.set_level(Level::from(high));
                    pin.set_as_output();
                }
            }
        }
    }
}
