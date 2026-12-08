//! A middle rear port's discovery (PC3 / PC4, boards from 0.21.0; scratch/4USB.md §3.3), without I/O: what is on
//! the port, which role its AT32F405's OTGFS1 takes (`PortMode`), whether its sink gate holds it off the KVM's supply,
//! and when its TUSB320 changes the CC role. The RP2354B firmware feeds it the TUSB320's attach state and the AT32F405's
//! `PortEvent`s; the simulator does the same with fake ones.
//!
//! | CC | Then | Result |
//! |---|---|---|
//! | open | AT32 off; gate held if the KVM has another source | `Empty` |
//! | the KVM sources (partner Rd: a box without power, a sink-only device) | AT32 host: a LINK box is mastered, anything else left alone | `LinkBox` / `Foreign` |
//! | the partner sources (Rp: a PC, a charger, a powered box) | AT32 `Discover`: a bus reset = a PC (gate released); a LINK box = mastered at once, and the role swap, after which the KVM sources (deferred while the box is the KVM's only source); neither = a charger (gate released) | `Pc` / `LinkBox` / `Charger` |
//! | detach | the TUSB320 back to DRP with Try.SNK | `Empty` |
//!
//! Two rules guard the gate: it is never held on the only source the KVM has, and it is released for a PC or a
//! charger. A box never feeds the KVM once another source is there: the KVM then swaps roles and sources it.
//!
//! The swap is never made while the box is the KVM's only source (scratch/4USB.md D7). The box stops sourcing at the
//! swap's detach, and the ID pin then takes the port off its mux, so the KVM would lose its supply and boot again from
//! the box, round and round. Such a box is mastered while it feeds the KVM, and the swap follows ([`Port::tick`]) as
//! soon as another source is there (the gate holds it off the mux first).
//!
//! The box is mastered (`BoxAttached`) when the AT32F405 first enumerates it, before the swap. The swap changes only
//! CC and VBUS: a powered box keeps its USB device connected through it (it ignores VBUS), so the AT32F405's session
//! carries on and it reports no second `LinkBox`. A session that does break meanwhile reports `Gone`, and the box is
//! mastered again at the next `LinkBox`.

use heapless::Vec;
use kvm_proto::ctrl::{Advertised, MiddleState};
use kvm_proto::link::msg::{PortEvent, PortMode};

use crate::engine::Middle;

/// How long the role swap may take: the box sees a detach, then Rp, and attaches as the sink.
pub const SWAP_MS: u32 = 2000;

/// The TUSB320's attach state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Cc {
    Open,
    /// Attached.SRC: the KVM sources (its eFuse is on, by the ID pin).
    Source,
    /// Attached.SNK: the partner sources, advertising `adv`.
    Sink(Advertised),
}

/// What the firmware does next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Action {
    /// `LinkMsg::PortMode` to the port's AT32F405.
    Mode {
        mode: PortMode,
        sink_hold: bool,
    },
    /// TUSB320: DRP with Try.SNK (boot, and after every detach).
    DrpTrySnk,
    /// TUSB320: become the source (DISABLE_TERM, MODE_SELECT = DFP, DISABLE_TERM off).
    SwapToSource,
    /// A LINK box enumerated: the engine masters the chain from now on (`Engine::box_attached`).
    BoxAttached,
    BoxDetached,
}

pub type Actions = Vec<Action, 4>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
enum St {
    Empty,
    /// The partner sources: the AT32 discovers.
    Discovering,
    Pc,
    Charger,
    /// The KVM sources: the AT32 is a host and enumerates.
    Probing,
    LinkBox,
    Foreign,
    /// After a box was found while the KVM was the sink: the TUSB320 swaps to source, until then.
    Swapping {
        until: u32,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct Port {
    st: St,
    cc: Cc,
    sent: Option<(PortMode, bool)>,
    /// `BoxAttached` sent, and no `BoxDetached` since: the engine masters the chain on this port.
    mastered: bool,
}

impl Default for Port {
    fn default() -> Self {
        Self::new()
    }
}

impl Port {
    pub const fn new() -> Self {
        Port { st: St::Empty, cc: Cc::Open, sent: None, mastered: false }
    }

    /// At boot: DRP with Try.SNK first, the AT32 off.
    pub fn start(&mut self, other_source: bool) -> Actions {
        let mut out = Actions::new();
        let _ = out.push(Action::DrpTrySnk);
        self.sync(other_source, &mut out);
        out
    }

    /// The TUSB320's attach state, read after its interrupt (or polled).
    pub fn cc(&mut self, now: u32, cc: Cc, other_source: bool) -> Actions {
        let mut out = Actions::new();
        self.cc = cc;
        match (cc, self.st) {
            (Cc::Open, St::Swapping { until }) if (until.wrapping_sub(now) as i32) > 0 => {}
            (Cc::Open, St::Empty) => {}
            (Cc::Open, _) => {
                self.master(false, &mut out);
                let _ = out.push(Action::DrpTrySnk);
                self.st = St::Empty;
            }
            (Cc::Sink(_), St::Empty) => self.st = St::Discovering,
            (Cc::Source, St::Empty) => self.st = St::Probing,
            // The swap is done: the box, found before it, now sinks. Its session carried on, so no second `LinkBox`
            // comes; without one (the session broke meanwhile) the next `LinkBox` finds it again.
            (Cc::Source, St::Swapping { .. }) => self.st = if self.mastered { St::LinkBox } else { St::Probing },
            _ => {}
        }
        self.sync(other_source, &mut out);
        out
    }

    /// The AT32F405's `PortEvent`.
    pub fn event(&mut self, now: u32, e: PortEvent, other_source: bool) -> Actions {
        let mut out = Actions::new();
        match (e, self.st) {
            (PortEvent::Pc, St::Discovering) => self.st = St::Pc,
            (PortEvent::Nothing, St::Discovering) => self.st = St::Charger,
            (PortEvent::LinkBox, St::Discovering) => {
                // A powered box sources the KVM: mastered now, as the AT32F405's session goes on through the swap.
                self.master(true, &mut out);
                self.st = St::LinkBox;
                // The swap, so that the KVM sources the box instead; while the box is the only source, later (`tick`).
                if other_source {
                    self.swap(now, &mut out);
                }
            }
            (PortEvent::LinkBox, St::Probing) => {
                self.master(true, &mut out);
                self.st = St::LinkBox;
            }
            // A session that broke during the swap found the box again.
            (PortEvent::LinkBox, St::Swapping { .. }) => self.master(true, &mut out),
            (PortEvent::Foreign, St::Probing | St::Discovering) => self.st = St::Foreign,
            (PortEvent::Gone, St::LinkBox) => {
                self.master(false, &mut out);
                self.st = St::Probing;
            }
            (PortEvent::Gone, St::Swapping { .. }) => self.master(false, &mut out),
            (PortEvent::Gone, St::Foreign) => self.st = St::Probing,
            _ => {}
        }
        self.sync(other_source, &mut out);
        out
    }

    /// Timers, and the gate when the other sources change.
    pub fn tick(&mut self, now: u32, other_source: bool) -> Actions {
        let mut out = Actions::new();
        if let St::Swapping { until } = self.st
            && (until.wrapping_sub(now) as i32) <= 0
        {
            // The box didn't take the sink's role: leave it alone, and gate it where the KVM can.
            self.master(false, &mut out);
            self.st = if self.cc == Cc::Open { St::Empty } else { St::Foreign };
            let _ = out.push(Action::DrpTrySnk);
        }
        // A box that powers the KVM alone (D7): once another source is there, the KVM sources the box instead. The gate
        // takes the box off the mux in the same step (`hold`), so the swap's detach no longer reaches the KVM's supply.
        if self.st == St::LinkBox && matches!(self.cc, Cc::Sink(_)) && other_source {
            self.swap(now, &mut out);
        }
        self.sync(other_source, &mut out);
        out
    }

    /// The role swap: the TUSB320 becomes the source, and the box sees a detach, then Rp. Only with another source
    /// there, and the gate goes out first: the mux leaves the box before the box stops sourcing.
    fn swap(&mut self, now: u32, out: &mut Actions) {
        self.sync(true, out);
        let _ = out.push(Action::SwapToSource);
        self.st = St::Swapping { until: now.wrapping_add(SWAP_MS) };
    }

    /// `BoxAttached` / `BoxDetached`, each once per change.
    fn master(&mut self, on: bool, out: &mut Actions) {
        if self.mastered != on {
            self.mastered = on;
            let _ = out.push(if on { Action::BoxAttached } else { Action::BoxDetached });
        }
    }

    fn mode(&self) -> PortMode {
        match self.st {
            St::Empty | St::Foreign => PortMode::Off,
            St::Discovering => PortMode::Discover,
            St::Pc | St::Charger => PortMode::Device,
            St::Probing | St::LinkBox | St::Swapping { .. } => PortMode::Host,
        }
    }

    /// The gate: released for a PC or a charger; otherwise held while the partner sources and the KVM has another
    /// source. While the KVM sources, its ID pin keeps the mux off this input anyway.
    fn hold(&self, other_source: bool) -> bool {
        match self.st {
            St::Pc | St::Charger => false,
            _ => other_source && matches!(self.cc, Cc::Sink(_) | Cc::Open),
        }
    }

    fn sync(&mut self, other_source: bool, out: &mut Actions) {
        let now = (self.mode(), self.hold(other_source));
        // A Discover already sent isn't sent again for the gate alone: it would start the window over.
        let same = match (self.sent, now) {
            (Some((PortMode::Discover, _)), (PortMode::Discover, _)) => true,
            (sent, now) => sent == Some(now),
        };
        if !same {
            self.sent = Some(now);
            let _ = out.push(Action::Mode { mode: now.0, sink_hold: now.1 });
        }
    }

    /// The port as the engine shows it (`Engine::set_middle`).
    pub fn view(&self) -> Middle {
        let state = match self.st {
            St::Empty => MiddleState::Empty,
            St::Discovering | St::Probing | St::Swapping { .. } => MiddleState::Discovering,
            St::Pc => MiddleState::Pc,
            St::Charger => MiddleState::Charger,
            St::LinkBox => MiddleState::LinkBox,
            St::Foreign => MiddleState::Foreign,
        };
        let (vbus, adv) = match self.cc {
            Cc::Sink(a) => (true, a),
            _ => (false, Advertised::None),
        };
        Middle { state, adv, vbus, sink_held: self.sent.is_some_and(|s| s.1) }
    }

    /// Its partner gives it VBUS and the gate lets the KVM run from it.
    pub fn feeds(&self) -> bool {
        matches!(self.cc, Cc::Sink(_)) && !self.view().sink_held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn modes(a: &Actions) -> std::vec::Vec<(PortMode, bool)> {
        a.iter()
            .filter_map(|a| match a {
                Action::Mode { mode, sink_hold } => Some((*mode, *sink_hold)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_pc_is_discovered_and_may_then_power_the_kvm() {
        let mut p = Port::new();
        // Unattached with another source: the gate holds before anything is plugged in.
        assert_eq!(
            p.start(true).as_slice(),
            [Action::DrpTrySnk, Action::Mode { mode: PortMode::Off, sink_hold: true }]
        );
        let a = p.cc(0, Cc::Sink(Advertised::Default), true);
        assert_eq!(modes(&a), [(PortMode::Discover, true)]);
        assert_eq!(p.view().state, MiddleState::Discovering);
        let a = p.event(300, PortEvent::Pc, true);
        assert_eq!(modes(&a), [(PortMode::Device, false)]);
        assert!(p.feeds());
        assert_eq!(p.view(), Middle { state: MiddleState::Pc, adv: Advertised::Default, vbus: true, sink_held: false });
        // Unplugged: DRP again, AT32 off.
        let a = p.cc(1000, Cc::Open, true);
        assert_eq!(a.as_slice(), [Action::DrpTrySnk, Action::Mode { mode: PortMode::Off, sink_hold: true }]);
    }

    #[test]
    fn the_only_source_is_never_gated() {
        let mut p = Port::new();
        p.start(false);
        let a = p.cc(0, Cc::Sink(Advertised::A1_5), false);
        assert_eq!(modes(&a), [(PortMode::Discover, false)]);
        // A source appears elsewhere: the gate holds, without starting discovery over.
        assert!(modes(&p.tick(10, true)).is_empty());
    }

    #[test]
    fn a_powered_box_is_swapped_to_a_sink_and_mastered() {
        let mut p = Port::new();
        p.start(true);
        p.cc(0, Cc::Sink(Advertised::Default), true);
        // Mastered when first enumerated: the AT32F405's session goes on through the swap and reports no second
        // `LinkBox`.
        let a = p.event(400, PortEvent::LinkBox, true);
        assert_eq!(a[0], Action::BoxAttached);
        assert!(a.contains(&Action::SwapToSource));
        // The swap's own detach is no unplug.
        assert!(p.cc(450, Cc::Open, true).is_empty());
        // The KVM sources: the gate goes (the ID pin keeps the mux off this port now), and no second BoxAttached.
        assert_eq!(p.cc(600, Cc::Source, true).as_slice(), [Action::Mode { mode: PortMode::Host, sink_hold: false }]);
        assert_eq!(p.view().state, MiddleState::LinkBox);
        assert!(!p.feeds());
        let a = p.cc(5000, Cc::Open, true);
        assert_eq!(a[..2], [Action::BoxDetached, Action::DrpTrySnk]);
    }

    #[test]
    fn a_session_that_breaks_during_the_swap_is_mastered_again() {
        let mut p = Port::new();
        p.start(true);
        p.cc(0, Cc::Sink(Advertised::Default), true);
        p.event(400, PortEvent::LinkBox, true);
        assert_eq!(p.event(420, PortEvent::Gone, true).as_slice(), [Action::BoxDetached]);
        p.cc(450, Cc::Open, true);
        assert_eq!(p.cc(600, Cc::Source, true).as_slice(), [Action::Mode { mode: PortMode::Host, sink_hold: false }]);
        assert_eq!(p.view().state, MiddleState::Discovering);
        assert_eq!(p.event(800, PortEvent::LinkBox, true).as_slice(), [Action::BoxAttached]);
        assert_eq!(p.view().state, MiddleState::LinkBox);
    }

    #[test]
    fn a_box_that_powers_the_kvm_alone_is_swapped_only_once_another_source_is_there() {
        let mut p = Port::new();
        p.start(false);
        p.cc(0, Cc::Sink(Advertised::Default), false);
        // The box is the only source: mastered, no swap, no gate.
        let a = p.event(400, PortEvent::LinkBox, false);
        assert_eq!(a.as_slice(), [Action::BoxAttached, Action::Mode { mode: PortMode::Host, sink_hold: false }]);
        assert!(p.tick(5000, false).is_empty());
        assert_eq!(p.view().state, MiddleState::LinkBox);
        assert!(p.feeds());
        // A PC appears elsewhere: the gate first (the mux leaves the box), then the swap.
        let a = p.tick(6000, true);
        assert_eq!(a.as_slice(), [Action::Mode { mode: PortMode::Host, sink_hold: true }, Action::SwapToSource]);
        assert!(!p.feeds());
        assert!(p.cc(6050, Cc::Open, true).is_empty());
        assert_eq!(p.cc(6200, Cc::Source, true).as_slice(), [Action::Mode { mode: PortMode::Host, sink_hold: false }]);
        assert_eq!(p.view().state, MiddleState::LinkBox);
        // The KVM sources the box now: nothing more to swap.
        assert!(p.tick(9000, true).is_empty());
    }

    #[test]
    fn a_mastered_box_whose_swap_times_out_is_released() {
        let mut p = Port::new();
        p.start(true);
        p.cc(0, Cc::Sink(Advertised::Default), true);
        p.event(300, PortEvent::LinkBox, true);
        let a = p.tick(300 + SWAP_MS, true);
        assert_eq!(a[..2], [Action::BoxDetached, Action::DrpTrySnk]);
        assert_eq!(p.view().state, MiddleState::Foreign);
    }

    #[test]
    fn an_unpowered_box_is_sourced_and_a_foreign_device_left_alone() {
        let mut p = Port::new();
        p.start(true);
        let a = p.cc(0, Cc::Source, true);
        assert_eq!(modes(&a), [(PortMode::Host, false)]);
        assert_eq!(p.event(200, PortEvent::LinkBox, true).as_slice(), [Action::BoxAttached]);
        assert_eq!(p.event(900, PortEvent::Gone, true).as_slice(), [Action::BoxDetached]);
        let a = p.event(1000, PortEvent::Foreign, true);
        assert_eq!(modes(&a), [(PortMode::Off, false)]);
        assert_eq!(p.view().state, MiddleState::Foreign);
    }

    #[test]
    fn a_swap_that_never_completes_ends_as_foreign() {
        let mut p = Port::new();
        p.start(true);
        p.cc(0, Cc::Sink(Advertised::Default), true);
        p.event(300, PortEvent::LinkBox, true);
        assert!(p.tick(300 + SWAP_MS - 1, true).iter().all(|a| *a != Action::DrpTrySnk));
        let a = p.tick(300 + SWAP_MS, true);
        assert!(a.contains(&Action::DrpTrySnk));
        assert_eq!(p.view().state, MiddleState::Foreign);
        assert!(p.view().sink_held, "a box doesn't feed the KVM while another source is there");
    }
}
