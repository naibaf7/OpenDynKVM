//! The engine (`kvm_core::Engine`) and where its outputs go. Only core-0 tasks call into it.

use core::cell::RefCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use defmt::warn;
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use kvm_core::config::Config;
use kvm_core::engine::{Engine, FwOp, Output};
use kvm_proto::ctrl::{FwState, FwTarget, Info, PORTS, Port, RebootTarget};
use kvm_proto::link::LinkMsg;
use kvm_proto::link::msg::{CTRL_REPLY_CHUNK, Command, CtrlStatus, fragments};

use crate::board::Board;
use crate::chip::{self, CoreRawMutex};
use crate::host::{PORT_CMD, PortCmd};
use crate::{link, power};

/// The engine is over 260 KB: it is built where it stays ([`Engine::place`]), at the first call of [`with`], so that
/// neither a stack nor the image ever holds a copy. Where that is, the chip says ([`chip::engine_memory`]).
static ENGINE: Mutex<CoreRawMutex, RefCell<Option<&'static mut Engine>>> = Mutex::new(RefCell::new(None));

fn build() -> &'static mut Engine {
    let memory = chip::engine_memory();
    // SAFETY: the engine's own memory, handed out once; `place` fills all of it.
    unsafe {
        Engine::place(memory.as_mut_ptr());
        memory.assume_init_mut()
    }
}

static BOARD: Mutex<CoreRawMutex, RefCell<Option<Board>>> = Mutex::new(RefCell::new(None));
/// The update under way is the Bluetooth module's (its operations go to `modstream.rs`).
static MODULE_UPDATE: AtomicBool = AtomicBool::new(false);

/// Something changed that belongs in flash (the storage task pulls the items from the engine).
pub static SAVE: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// The engine has a deadline sooner than the one the ticker sleeps on (`system::ticker`).
pub static WAKE_TICKER: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// The last [`Engine::hop_settles_at`] the ticker was woken for.
static SETTLES_AT: AtomicU32 = AtomicU32::new(0);
pub static REBOOT: Signal<CriticalSectionRawMutex, RebootTarget> = Signal::new();
/// Port whose VBUS should be cycled (passthrough switch with `power-cycle-on-switch`, a probe's last retry).
pub static POWER_CYCLE: [Signal<CriticalSectionRawMutex, ()>; PORTS] = [const { Signal::new() }; PORTS];
/// Port to unplug on its data lines and plug into Hub-0 again (`power::port_power`): the router goes off for a moment,
/// so Hub-0 sees the device leave and come back, and resets it; VBUS stays on (Aux 1, without a router: VBUS off). Taking a device back from passthrough,
/// re-detecting it, retrying a failed probe.
pub static REPLUG: [Signal<CriticalSectionRawMutex, ()>; PORTS] = [const { Signal::new() }; PORTS];
/// Counts every `Output::Route` per port, so a replug doesn't put back Hub-0 over a route the engine set meanwhile.
pub static ROUTE_GEN: [AtomicU32; PORTS] = [const { AtomicU32::new(0) }; PORTS];
pub static DROPPED: AtomicU32 = AtomicU32::new(0);

pub fn init(config: Config, info: Info, serial: &str, board: Board) {
    BOARD.lock(|b| *b.borrow_mut() = Some(board));
    with(|e| e.start(config, info, serial));
}

/// Runs `f` on the engine, then executes every output it produced.
#[track_caller]
pub fn with<R>(f: impl FnOnce(&mut Engine) -> R) -> R {
    let at = core::panic::Location::caller();
    let started = embassy_time::Instant::now();
    let r = ENGINE.lock(|cell| {
        let mut guard = cell.borrow_mut();
        let e = &mut **guard.get_or_insert_with(build);
        let r = f(e);
        while let Some(o) = e.poll_output() {
            route(e, o);
        }
        // The ticker sleeps on the deadline it saw last, up to 100 ms: a new one this close wakes it, once.
        if let Some(t) = e.hop_settles_at()
            && SETTLES_AT.swap(t, Ordering::Relaxed) != t
        {
            WAKE_TICKER.signal(());
        }
        r
    });
    slow_call(at, started.elapsed().as_micros());
    r
}

/// Engine calls over 5 s, for [`lag_watch`]: the slowest and where it was called from, and how many took 5 ms or more.
/// Core 0 runs every task that answers a PC, the front ports and the module: a long call holds them all up (with
/// screen hop on, the module's link stalled for up to 300 ms, 2026-12-09).
struct Slow {
    max_us: u64,
    at: Option<&'static core::panic::Location<'static>>,
    over: u32,
    /// Every call: how many, their time together, and how many took 1 ms or more.
    calls: u32,
    total_us: u64,
    over_ms: u32,
}

const NO_SLOW: Slow = Slow { max_us: 0, at: None, over: 0, calls: 0, total_us: 0, over_ms: 0 };
static SLOW: Mutex<CoreRawMutex, RefCell<Slow>> = Mutex::new(RefCell::new(NO_SLOW));
const SLOW_US: u64 = 5000;

fn slow_call(at: &'static core::panic::Location<'static>, us: u64) {
    SLOW.lock(|s| {
        let mut s = s.borrow_mut();
        s.calls += 1;
        s.total_us += us;
        if us >= 1000 {
            s.over_ms += 1;
        }
        if us >= SLOW_US {
            s.over += 1;
        }
        if us > s.max_us {
            s.max_us = us;
            s.at = Some(at);
        }
    });
}

/// Watches core 0's executor: how late a 2 ms timer fires (a task that runs long without awaiting holds every other one
/// up), and the slowest engine call. Into the module's log every 5 s that either reached 5 ms (`odkvmctl device log`).
#[embassy_executor::task]
pub async fn lag_watch() -> ! {
    use core::fmt::Write as _;
    use embassy_time::{Duration, Instant, Timer};
    let mut since = Instant::now();
    let (mut late_max, mut late_over) = (0u64, 0u32);
    loop {
        let due = Instant::now() + Duration::from_millis(2);
        Timer::at(due).await;
        let late = Instant::now().saturating_duration_since(due).as_micros();
        late_max = late_max.max(late);
        if late >= SLOW_US {
            late_over += 1;
        }
        if since.elapsed() < Duration::from_secs(5) {
            continue;
        }
        since = Instant::now();
        let perf = chip::Perf::take();
        let slow = SLOW.lock(|s| core::mem::replace(&mut *s.borrow_mut(), NO_SLOW));
        // Or the engine busy a fifth of the time.
        if late_max >= SLOW_US || slow.max_us >= SLOW_US || slow.total_us >= 1_000_000 {
            let now = Instant::now().as_millis() as u32;
            let mut line: heapless::String<96> = heapless::String::new();
            let _ = write!(
                line,
                "{}: core 0 5 s: a timer {} ms late at most, {late_over} times 5 ms or more",
                chip::NAME,
                late_max / 1000
            );
            with(|e| e.bt_log(&line, now));
            line.clear();
            let (file, place) = slow.at.map_or(("?", 0), |l| (l.file().rsplit('/').next().unwrap_or("?"), l.line()));
            let _ = write!(
                line,
                "{}: slowest engine call {} ms, {file}:{place}; {} of 5 ms or more",
                chip::NAME,
                slow.max_us / 1000,
                slow.over
            );
            with(|e| e.bt_log(&line, now));
            line.clear();
            let _ = write!(
                line,
                "{}: {} engine calls, {} us each, {} ms busy, {} took 1 ms+",
                chip::NAME,
                slow.calls,
                slow.total_us / u64::from(slow.calls.max(1)),
                slow.total_us / 1000,
                slow.over_ms
            );
            with(|e| e.bt_log(&line, now));
            perf.lines(|args| {
                line.clear();
                let _ = write!(line, "{}: {args}", chip::NAME);
                with(|e| e.bt_log(&line, now));
            });
        }
        late_max = 0;
        late_over = 0;
    }
}

pub fn with_board<R>(f: impl FnOnce(&mut Board) -> R) -> R {
    BOARD.lock(|b| f(b.borrow_mut().as_mut().expect("board not initialised")))
}

fn route(e: &mut Engine, o: Output) {
    match o {
        Output::Report { pc, ep, data } => {
            if !link::send_report(pc, ep & 0x7F, &data) {
                DROPPED.fetch_add(1, Ordering::Relaxed);
            }
        }
        Output::DescriptorSetChanged => {
            for s in &link::DESC_DIRTY {
                s.signal(());
            }
        }
        Output::DeviceSetReport { port, iface, report_type, report_id, data } => {
            cmd(port, PortCmd::SetReport { iface, report_type, report_id, data });
        }
        Output::DeviceOut { port, iface, data } => cmd(port, PortCmd::Out { iface, data }),
        Output::DeviceControl { pc, tag, port, setup, data } => cmd(port, PortCmd::Control { pc, tag, setup, data }),
        Output::CtrlReply { pc, tag, stall, data } => {
            let status = if stall { CtrlStatus::Stall } else { CtrlStatus::Ok };
            let (k, dev) = link::at(pc);
            for (offset, chunk) in fragments(&data, CTRL_REPLY_CHUNK) {
                let m = LinkMsg::CtrlReply { dev, tag, status, total_len: data.len() as u16, offset, data: chunk };
                if !link::send_control(k, &m) {
                    DROPPED.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        Output::Route { port, route, power_cycle } => {
            ROUTE_GEN[port.index()].fetch_add(1, Ordering::Relaxed);
            with_board(|b| b.ports[port.index()].route(route));
            if power_cycle {
                POWER_CYCLE[port.index()].signal(());
            }
        }
        Output::Reprobe(port) => {
            // A new attempt (mode change, `odkvmctl port … redetect`): failed probes before it don't count.
            crate::host::PROBE_FAILS[port.index()].store(0, Ordering::Relaxed);
            // Unplugged and plugged into Hub-0 on the data lines; Hub-0's port reset restarts the device. Until 0.1.6
            // this cycled VBUS for 300 ms instead, which is no power-off: the port's 220 µF has no discharge path but
            // the device (the TPS2553 doesn't discharge its output), so VBUS sagged and came back, and a receiver
            // browned out without a reset and stayed stuck until it was replugged (first board, 2026-11-12).
            REPLUG[port.index()].signal(());
        }
        Output::Save => SAVE.signal(()),
        Output::Reboot(t) => REBOOT.signal(t),
        Output::Firmware(op) => {
            // The module's firmware goes past the update writer, to the module (`modstream.rs`).
            if let FwOp::Begin { target, .. } = &op {
                MODULE_UPDATE.store(*target == FwTarget::Module, Ordering::Relaxed);
            }
            let sent = if MODULE_UPDATE.load(Ordering::Relaxed) {
                crate::module::pass(op, e)
            } else {
                crate::update::OPS.try_send(op).is_ok()
            };
            if !sent {
                warn!("firmware update queue full");
                e.set_fw_state(FwState::Failed, 0);
            }
        }
        Output::Power(plan) => power::apply(plan),
        Output::SoundTest(seconds) => crate::audio::test_tone(seconds),
        Output::SoundLevels(levels) => crate::audio::set_levels(levels),
        Output::RemoteWakeup(pc) => {
            let (k, dev) = link::at(pc);
            if !link::send_control(k, &LinkMsg::Command { dev, cmd: Command::RemoteWakeup }) {
                DROPPED.fetch_add(1, Ordering::Relaxed);
            }
        }
        Output::Bt(b) => crate::bt::send(b),
        Output::BoxReport { pc, report } => {
            if !link::send_box_report(pc, &report) {
                DROPPED.fetch_add(1, Ordering::Relaxed);
            }
        }
    }
}

fn cmd(port: Port, c: PortCmd) {
    if PORT_CMD[port.index()].try_send(c).is_err() {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
}
