//! The video path: mux selection, the retrain pulse, the redriver, and on Type A the PCs' HPD and EDIDs
//! (extensions_plan.md §8.1 / §9, link-protocol.md §9).

use core::cell::RefCell;

use critical_section::Mutex;
use defmt::{info, warn};
use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Ticker, Timer};
use kvm_proto::ext::msg::NO_INPUT;

use crate::board::{self, Board};
use crate::edid;

/// A Type B or Type A source reads an HPD low of at least this long as an unplug and trains the link afresh. The
/// master may ask for a longer one (`VIDEO_SELECT.hpd_low`): [`State::hpd_low_ms`].
const RETRAIN_LOW_MS: u16 = kvm_proto::ext::msg::HPD_LOW_DEFAULT_MS;
/// The monitor's HPD must hold a level this long to count.
const HPD_DEBOUNCE: Duration = Duration::from_millis(20);
/// Type A: the redriver's HPD low for longer than its THPD_UNPLUG (2-4 ms, PI3HDX12311.pdf) resets it: unplug mode,
/// its snooped SCDC registers (the last PC's TMDS clock ratio and scrambling) back to their defaults.
const RD_RESET_LOW: Duration = Duration::from_millis(5);

/// Type B: the PI3DPX1203B runs while an input is selected and the monitor is there, and sleeps otherwise (it takes
/// 0.8 W). `PRSNT#` is active low.
fn type_b_redriver(on: bool) {
    board::RD_PRSNT_N.set(!on);
}

/// What the rest of the firmware sees and changes.
pub struct State {
    pub board: Board,
    /// The selected input, or [`NO_INPUT`].
    pub input: u8,
    pub monitor: bool,
    /// Bit n: input n's HPD is high (Type A: what this box drives; Type B: the selected input sees the monitor's).
    pub inputs_hpd: u8,
    /// A video state change the master hasn't been told of (`STATUS.flags`).
    pub changed: bool,
    /// The HPD pulse: the master's last `VIDEO_SELECT.hpd_low`, or the default.
    pub hpd_low_ms: u16,
}

pub static STATE: Mutex<RefCell<State>> = Mutex::new(RefCell::new(State {
    board: Board::TypeB,
    input: 0,
    monitor: false,
    inputs_hpd: 0,
    changed: false,
    hpd_low_ms: RETRAIN_LOW_MS,
}));

#[derive(Clone, Copy)]
pub enum Cmd {
    Select { input: u8, retrain: bool, hpd_low_ms: u16 },
    /// Type A: read the monitor's EDID again.
    Learn,
}

pub static CMD: Signal<CriticalSectionRawMutex, Cmd> = Signal::new();

pub fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    critical_section::with(|cs| f(&mut STATE.borrow_ref_mut(cs)))
}

/// The mux selects for an input: MUX 1 port A = PC A; MUX 1 port B = MUX 2's common side, whose port A = PC B and
/// port B = PC C. The sideband follows the data on both muxes.
fn set_muxes(input: u8) {
    let (m1, m2) = match input {
        0 => (false, false),
        1 => (true, false),
        _ => (true, true),
    };
    board::MUX1_AB.set(m1);
    board::MUX1_SB.set(m1);
    board::MUX2_AB.set(m2);
    board::MUX2_SB.set(m2);
}

/// Type A: drives the PCs' HPD from `bits` and serves the cached EDID on every input but `input`. The pins pull the
/// HPD FETs' gates low to assert HPD and let go to drop it (board::hpd_assert).
fn type_a_outputs(input: u8, bits: u8, edid_on: bool) {
    for (n, pin) in board::HPD.iter().enumerate() {
        board::hpd_assert(*pin, bits & 1 << n != 0);
        edid::serve(n, edid_on && n as u8 != input);
    }
}

fn edid_valid() -> bool {
    critical_section::with(|cs| edid::CACHE.borrow_ref(cs).valid())
}

/// Type A: which inputs get HPD high. Once a monitor EDID is cached every input keeps it (the PCs keep their
/// displays when the box switches); the selected input follows the monitor.
fn type_a_hpd(input: u8, monitor: bool) -> u8 {
    let mut bits = if edid_valid() { 0b111 } else { 0 };
    if (input as usize) < 3 {
        bits &= !(1 << input);
        if monitor {
            bits |= 1 << input;
        }
    }
    bits
}

async fn apply(board: Board, input: u8, retrain: bool) {
    let monitor = state(|s| s.monitor);
    match board {
        Board::TypeB => {
            type_b_redriver(input != NO_INPUT && monitor);
            if input == NO_INPUT {
                board::MUX_EN.set(false);
            } else if retrain {
                // every input's HPD drops through its 100k while the muxes are off; the new PC then sees a rising edge
                board::MUX_EN.set(false);
                Timer::after(hpd_low()).await;
                set_muxes(input);
                board::MUX_EN.set(true);
            } else {
                set_muxes(input);
                board::MUX_EN.set(true);
            }
            state(|s| {
                s.input = input;
                s.inputs_hpd = if input != NO_INPUT && monitor { 1 << input } else { 0 };
            });
        }
        Board::TypeA => {
            let edid_on = edid_valid();
            if input == NO_INPUT {
                board::MUX_EN.set(false);
                board::RD_HPD.set(false);
                let bits = type_a_hpd(NO_INPUT, false);
                type_a_outputs(NO_INPUT, bits, edid_on);
                state(|s| {
                    s.input = input;
                    s.inputs_hpd = bits;
                });
                return;
            }
            // the newly selected PC talks to the monitor itself from now on: its EDID slave goes off first
            let mut bits = type_a_hpd(input, monitor);
            if retrain {
                bits &= !(1 << input);
            }
            type_a_outputs(input, bits, edid_on);
            // a fresh redriver (its HPD low resets it and clears the last PC's TMDS clock ratio), then the muxes; it
            // runs while the monitor is there
            board::RD_HPD.set(false);
            Timer::after(RD_RESET_LOW).await;
            set_muxes(input);
            board::MUX_EN.set(true);
            board::RD_HPD.set(monitor);
            if retrain {
                Timer::after(hpd_low()).await;
                bits = type_a_hpd(input, monitor);
                type_a_outputs(input, bits, edid_on);
            }
            state(|s| {
                s.input = input;
                s.inputs_hpd = bits;
            });
        }
    }
}

fn hpd_low() -> Duration {
    Duration::from_millis(state(|s| s.hpd_low_ms) as u64)
}

/// What [`learn`] found.
#[derive(PartialEq, Eq)]
enum Learnt {
    Failed,
    Same,
    /// The PCs without the monitor get another EDID than before.
    Changed,
}

/// Type A: reads the monitor's EDID with the muxes off, so no PC talks on its DDC meanwhile.
async fn learn() -> Learnt {
    let input = state(|s| s.input);
    board::MUX_EN.set(false);
    Timer::after_millis(20).await;
    let mut buf = [0u8; edid::MAX_LEN];
    let got = edid::read_monitor(&mut buf).await;
    if input != NO_INPUT {
        board::MUX_EN.set(true);
    }
    match got {
        Some(good) => {
            let (was, changed, blocks, cut) = critical_section::with(|cs| {
                let mut c = edid::CACHE.borrow_ref_mut(cs);
                let was = c.valid();
                c.raw = buf;
                let changed = c.settle();
                (was, changed, c.blocks, c.cut)
            });
            info!("monitor EDID: {} good blocks, {} served{}", good, blocks, if cut { " (cut)" } else { "" });
            if changed {
                state(|s| s.changed = true);
            }
            if was && changed { Learnt::Changed } else { Learnt::Same }
        }
        None => {
            warn!("monitor EDID read failed");
            Learnt::Failed
        }
    }
}

/// Type A: the inputs without the monitor read the EDID again (another monitor, or one whose EDID changed): their HPD
/// low for the pulse, then back.
async fn pulse_others() {
    let (input, monitor) = state(|s| (s.input, s.monitor));
    let edid_on = edid_valid();
    let bits = type_a_hpd(input, monitor);
    let own = if (input as usize) < 3 { bits & 1 << input } else { 0 };
    type_a_outputs(input, own, edid_on);
    state(|s| s.inputs_hpd = own);
    Timer::after(hpd_low()).await;
    type_a_outputs(input, bits, edid_on);
    state(|s| {
        s.inputs_hpd = bits;
        s.changed = true;
    });
}

/// Runs the video path: commands from the link and the button, and the monitor's HPD.
#[embassy_executor::task]
pub async fn run(board: Board) -> ! {
    state(|s| s.board = board);
    if board == Board::TypeA {
        edid::init();
    }
    apply(board, 0, false).await;

    let mut ticker = Ticker::every(Duration::from_millis(5));
    let mut level = board::MON_HPD.is_high();
    let mut since = Instant::now();
    let mut monitor = false;
    loop {
        match select(CMD.wait(), ticker.next()).await {
            Either::First(Cmd::Select { input, retrain, hpd_low_ms }) => {
                info!("select input {} (retrain {}, {} ms)", input, retrain, hpd_low_ms);
                state(|s| s.hpd_low_ms = hpd_low_ms);
                apply(board, input, retrain).await;
            }
            Either::First(Cmd::Learn) => {
                if board == Board::TypeA && monitor {
                    let learnt = learn().await;
                    if learnt != Learnt::Failed {
                        let input = state(|s| s.input);
                        apply(board, input, false).await;
                    }
                    if learnt == Learnt::Changed {
                        pulse_others().await;
                    }
                }
            }
            Either::Second(()) => {}
        }
        // the monitor's HPD, debounced
        let now = board::MON_HPD.is_high();
        if now != level {
            level = now;
            since = Instant::now();
            // Type B: the PC sees the monitor's HPD through the muxes at once and may start on the link before the
            // debounce is over, so the redriver wakes on the raw edge (it only sleeps on the debounced fall)
            if board == Board::TypeB && now && state(|s| s.input) != NO_INPUT {
                type_b_redriver(true);
            }
        }
        if level != monitor && since.elapsed() >= HPD_DEBOUNCE {
            monitor = level;
            info!("monitor {}", if monitor { "connected" } else { "gone" });
            state(|s| {
                s.monitor = monitor;
                s.changed = true;
            });
            let input = state(|s| s.input);
            let learnt = if board == Board::TypeA && monitor { learn().await } else { Learnt::Failed };
            apply(board, input, board == Board::TypeA && monitor).await;
            if learnt == Learnt::Changed {
                pulse_others().await;
            }
        }
    }
}
