//! The boards as the shared code sees them: which one it is ([`Kind`]), and what it switches (the front ports'
//! routers and VBUS, Hub-0, the AT32F405s' lines, the power muxes). Which pin is which is each chip's `main.rs`; on
//! the RP2354B, whose one image serves 0.12.0, 0.21.0 and 1.0.0, `straps.rs` tells them apart.

use core::sync::atomic::AtomicU32;

use kvm_core::Route;
use kvm_proto::ctrl::{Pc, selftest};

use crate::chip::{Flex, Level, Output, Pull};

/// Self-test bits of the detection (`selftest::BOARD`, `MIDDLE3`, `MIDDLE4`), set once at boot.
pub static SELFTEST: AtomicU32 = AtomicU32::new(0);

/// Which board, decided once at boot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum Kind {
    /// 0.12.0 up to 0.19.0: two rear PCs and the PWR/SERVICE port; `aux1` from 0.19.0 on.
    Legacy { aux1: bool },
    /// Four rear PCs: 0.21.0, 1.0.0 and 2.x, which differ in nothing the shared code sees but their version `hw`.
    /// `pc3` / `pc4`: that port's TUSB320 answered. Neither did: degraded, PC3 and PC4 off and PC4_SEL never driven
    /// high.
    Rear4 { hw: (u8, u8, u8), pc3: bool, pc4: bool },
}

impl Kind {
    pub const fn rear4(self) -> bool {
        matches!(self, Kind::Rear4 { .. })
    }

    /// A board with four rear PCs whose middle ports didn't answer: PC1, PC2 and the front ports only.
    pub const fn degraded(self) -> bool {
        matches!(self, Kind::Rear4 { pc3: false, pc4: false, .. })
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
            Kind::Rear4 { hw, .. } => hw,
        }
    }

    /// The self-test's bits for a board with four rear PCs: the middle ports that didn't answer.
    pub const fn selftest(self) -> u32 {
        let Kind::Rear4 { pc3, pc4, .. } = self else { return 0 };
        let mut bits = 0;
        if self.degraded() {
            bits |= selftest::BOARD;
        }
        if !pc3 {
            bits |= selftest::MIDDLE3;
        }
        if !pc4 {
            bits |= selftest::MIDDLE4;
        }
        bits
    }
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
    /// SVC_SEL, which puts the chip's one USB on Hub-0 or the recovery port ([`Board::usb_to_hub0`]); driven only once
    /// the board is known. None on the ESP32-S31, which has a USB port for each.
    svc_sel: Option<Output<'static>>,
    /// 0.21.0 on, middle ports found: PMUX_L, PMUX_R, PMUX_M (three-state, [`Board::prefer`]).
    pub pmux: Option<[Flex<'static>; 3]>,
}

impl Board {
    pub fn new(
        kind: Kind,
        ports: [FrontPort; kvm_proto::ctrl::PORTS],
        hub0_rst: Output<'static>,
        hub0_vbus: Output<'static>,
        svc_sel: Option<Output<'static>>,
        pmux: Option<[Flex<'static>; 3]>,
    ) -> Self {
        let mut b = Board { kind, ports, hub0_rst, _hub0_vbus: hub0_vbus, svc_sel, pmux };
        b.usb_to_hub0();
        b.prefer(None);
        b
    }

    /// The level of SVC_SEL that puts the RP2354B's USB on Hub-0: low on 0.12.0, high on 0.21.0.
    pub const fn hub0_level(kind: Kind) -> Level {
        if kind.rear4() { Level::High } else { Level::Low }
    }

    pub fn usb_to_hub0(&mut self) {
        if let Some(s) = &mut self.svc_sel {
            s.set_level(Self::hub0_level(self.kind));
        }
    }

    /// Before the jump into the chip's bootloader: its drive appears on the PWR/SERVICE port (0.12.0, SVC_SEL high,
    /// which in the ROM only its pull-up holds: errata E2) or on PC4 (0.21.0: both switches low, where their pull-downs
    /// hold them in the ROM too). PC4_SEL is [`At32Lines::park`]'s, on the other core: `chip::restart_to_bootloader`
    /// drives it low.
    pub fn usb_to_recovery(&mut self) {
        let level = if self.kind.rear4() { Level::Low } else { Level::High };
        if let Some(s) = &mut self.svc_sel {
            s.set_level(level);
        }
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
