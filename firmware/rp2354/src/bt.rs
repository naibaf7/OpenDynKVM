//! The Bluetooth module: whether it is there, its link, and its firmware (software.md §4.13). It is on the board
//! (ESP32-C3-MINI-1, boards 0.16.0 on, when fitted), or an ESP32 board on a front port (a *dongle*, for a KVM without
//! it: [`dongle_task`]): an ESP32-C3's own USB serial port, or an original ESP32 behind its board's CP210x bridge. The
//! module is an ESP32-C3 (Bluetooth LE) or an ESP32 (LE and Classic, `firmware/esp32`), on the board's UART or on a
//! dongle alike; each runs its chip's firmware, says its chip in its `Hello` (else its ROM tells it: [`CHIP`]), and
//! everything above the line is the same.
//!
//! - **Fitted or not:** boards 0.12–0.15 leave GPIO28/29 unconnected, and a 0.16.0 board can be built without the
//!   module (assembly variant without `Fit = BT`). At boot `main` samples `ESP_TXD` (GPIO29) for up to 0.5 s with the
//!   pad's pull-down on: only the module's TXD0, idling high, lifts it. Without it [`run`] stops at once, nothing is
//!   sent on GPIO28, and the KVM looks for a dongle instead.
//! - **Link:** UART0 (GPIO28 TX → the module's RXD0, GPIO29 RX ← its TXD0) at [`BAUD`], or the dongle's USB serial
//!   port ([`crate::dongle`]): the AT32F405 links' frames and ARQ ([`kvm_proto::link::bt`]), the RP2354B as master, one
//!   frame out and one back per exchange.
//! - **Firmware:** the module runs the RP2354B's own version, which the RP2354B doesn't keep: the host software
//!   streams it (`FwTarget::Module`, [`crate::modstream`]), and [`crate::espisp`] writes it as it arrives. A module that
//!   says `Hello` with another version, or nothing within [`HELLO_TIMEOUT`], waits for that, Bluetooth off
//!   ([`State::NeedsUpdate`]); a stream that comes while the module is up reprograms it too. Into its ROM bootloader:
//!   - on the board, by `EnterRom`, or caught there with a break on TX (blank, or a firmware that doesn't come up and
//!     resets). The module's BOOT strap is on TX; its EN has a line from GPIO9 from 0.18.0 on (through 1 kΩ,
//!     hardware/tools/gen_schematic.py block 16), with which a reset under a break catches it in its ROM at once;
//!     before, only its RC, and the break waits for a reset the module makes by itself.
//!   - a dongle is sent `EnterRom` too, and restarted into its ROM by its DTR/RTS if it doesn't answer (DTR/RTS didn't
//!     get one whose firmware runs there reliably). One that never said `Hello` is someone's ESP32 board, not the
//!     module: it is only taken if it is an ESP32-C3 with a blank first sector ([`espisp::blank_c3`]: new, erased, or
//!     the module after a programming that broke off), else it is left as it is, an ordinary device.
//! - **State:** [`State`] goes to the engine (`Status.bt_module`, the diagnostics) and to the self-test
//!   (`selftest::BT_FW`).

use core::cell::RefCell;
use core::sync::atomic::{AtomicU8, AtomicU32, Ordering};

use defmt::{info, warn};
use embassy_futures::select::{Either, Either4, select, select4};
use embassy_rp::gpio::Flex;
use embassy_rp::uart::BufferedUart;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Timer};
use heapless::String;
use kvm_core::bt::{BtOut, DongleKind};
use kvm_proto::ctrl::FwState;
use kvm_proto::ctrl::diag::BtModule;
use kvm_proto::link::bt::{BAUD, BtMsg, Chip, Motion, ROLE, hello_flags};
use kvm_proto::link::{Arq, FRAME_LEN, Frame, MAX_MSG, Msg, PROTOCOL_VERSION, Prio};

use crate::dongle::Dongle;
use crate::espisp::{self, Line};
use crate::kvm;
use crate::modstream::{self, Incoming};
use crate::uartlog::uart_log;

const KEEPALIVE: Duration = Duration::from_millis(5);
/// While a Bluetooth device is connected: the module can only answer, so its reports wait for the next exchange.
const KEEPALIVE_DEVICES: Duration = Duration::from_millis(1);
/// Bit n−1: device slot n's reports come (its last `Device` state said ready).
static DEVICES_LIVE: AtomicU8 = AtomicU8::new(0);
/// While a Bluetooth host's software talks to the KVM over the control service (software.md §8.1): its requests wait
/// in the module for the next exchange, so the link runs at [`KEEPALIVE_DEVICES`] until this long after the last one.
const CONTROL_BUSY: Duration = Duration::from_millis(500);
/// When the last control request from a Bluetooth host came (ms since boot; 0: none yet).
static CONTROL_AT: AtomicU32 = AtomicU32::new(0);

/// A Bluetooth host's software is talking to the KVM: its answers and next requests go at once.
fn control_busy() -> bool {
    let at = CONTROL_AT.load(Ordering::Relaxed);
    at != 0 && (Instant::now().as_millis() as u32).wrapping_sub(at) < CONTROL_BUSY.as_millis() as u32
}
/// A frame takes 0.24 ms at 3 Mbaud; the module answers within a millisecond.
const REPLY_TIMEOUT: Duration = Duration::from_millis(4);
/// On a dongle a frame is two USB packets each way, one per millisecond (`dongle.rs`): about 4 ms an exchange, more
/// while either side is busy. USB loses no frame, it only delays one, so this waits for a late reply instead of taking
/// it for lost (the module waits as long for a frame's second packet, `firmware/esp32c3/src/link.rs`). Until 0.1.21 it
/// was 10 ms: with the mouse going to a Bluetooth host about 15 exchanges a second ran over it, each one resent, and
/// the late reply then broke the next exchange too, 20–30 ms without motion each time (first dongle, 2026-11-15: the
/// pointer stuttered).
const REPLY_TIMEOUT_USB: Duration = Duration::from_millis(40);
/// Exchanges that fail this long make the link lost. The module answers within a millisecond, but its Bluetooth side can
/// keep its flash busy a while (a bond being written).
const LINK_TIMEOUT: Duration = Duration::from_secs(3);
/// How long a just-reset module may take to say `Hello` (its boot: ROM, second-stage bootloader, radio start).
const HELLO_TIMEOUT: Duration = Duration::from_secs(4);

/// What the RP2354B knows of the module (`Status.bt_module`, the diagnostics, the self-test; the log).
#[derive(Debug, Clone, Copy, PartialEq, Eq, defmt::Format)]
#[repr(u8)]
pub enum State {
    /// Not looked yet.
    Unknown = 0,
    /// Not fitted (or a board before 0.16.0), and no dongle.
    Absent = 1,
    /// The link is up and it runs this firmware's version.
    Up = 2,
    /// Being programmed from the host software's stream.
    Programming = 3,
    /// Waiting for its `Hello` (after a reset, or after programming).
    Starting = 4,
    /// It runs another version, or none: waiting for the host software to stream this one's.
    NeedsUpdate = 5,
}

pub static STATE: AtomicU8 = AtomicU8::new(State::Unknown as u8);
pub static LINK_ERRORS: AtomicU32 = AtomicU32::new(0);

pub fn state() -> State {
    match STATE.load(Ordering::Relaxed) {
        1 => State::Absent,
        2 => State::Up,
        3 => State::Programming,
        4 => State::Starting,
        5 => State::NeedsUpdate,
        _ => State::Unknown,
    }
}

/// The state as hosts see it.
pub fn module(s: State) -> BtModule {
    match s {
        State::Unknown | State::Absent => BtModule::Absent,
        State::Starting => BtModule::Starting,
        State::Up => BtModule::Up,
        State::Programming => BtModule::Programming,
        State::NeedsUpdate => BtModule::NeedsUpdate,
    }
}

fn set_state(s: State) {
    STATE.store(s as u8, Ordering::Relaxed);
    kvm::with(|e| e.set_bt_module(module(s)));
}

/// The module's chip as last heard (`Chip` as a number): which image the host software streams for it.
pub static CHIP: AtomicU8 = AtomicU8::new(Chip::Unknown as u8);

fn set_chip(c: Chip) {
    if CHIP.swap(c as u8, Ordering::Relaxed) != c as u8 {
        uart_log!("Bluetooth module: {}", c.name());
    }
    kvm::with(|e| e.set_bt_chip(c));
}

fn chip() -> Chip {
    Chip::from_u8(CHIP.load(Ordering::Relaxed))
}

type Queue = Channel<CriticalSectionRawMutex, Msg, 24>;
static TO_BT_HI: Queue = Channel::new();
static TO_BT_LO: Queue = Channel::new();
/// The selected host's motion, coalesced until the link has room for it ([`Motion`]): one report waits at a time.
static MOTION: embassy_sync::blocking_mutex::Mutex<CriticalSectionRawMutex, RefCell<Motion>> =
    embassy_sync::blocking_mutex::Mutex::new(RefCell::new(Motion::new()));
static MOTION_READY: Signal<CriticalSectionRawMutex, ()> = Signal::new();

fn take_motion() -> Option<kvm_proto::link::bt::Out> {
    MOTION.lock(|m| m.borrow_mut().take())
}

/// Queues a message for the module; dropped (and counted) if the queue is full.
fn queue(m: &BtMsg) {
    let mut buf = [0u8; MAX_MSG];
    let Ok(n) = m.encode(&mut buf) else { return };
    let Ok(msg) = Msg::from_slice(&buf[..n]) else { return };
    let q = if m.prio() == Prio::High { &TO_BT_HI } else { &TO_BT_LO };
    if q.try_send(msg).is_err() {
        kvm::DROPPED.fetch_add(1, Ordering::Relaxed);
    }
}

/// The version a module must run: this firmware's.
fn wanted() -> u32 {
    crate::FW_VERSION
}

/// Programs the module from the host software's stream; its ROM loader listens. The update's state goes to the engine.
/// The caller restarts an ESP32 into its new firmware ([`espisp::Done::ResetIt`]).
async fn update<L: Line>(line: &mut L) -> Result<espisp::Done, espisp::Error> {
    let mut src = Incoming::open().await?;
    let h = *src.header();
    let done = espisp::program(line, &h, &mut src, progress, differs).await?;
    kvm::with(|e| e.set_fw_state(FwState::Done, h.file_len() as u32));
    Ok(done)
}

/// How programming the module went, into its log (`odkvmctl device log`): the diagnostics' ROM error is only the
/// last one.
fn note(e: espisp::Error) {
    use core::fmt::Write as _;
    let mut line: String<120> = String::new();
    let _ = write!(line, "RP2354B: programming the module ({}) failed: {}", chip().name(), espisp::describe(e));
    let now = Instant::now().as_millis() as u32;
    kvm::with(|en| en.bt_log(&line, now));
}

fn note_done(ms: u64) {
    use core::fmt::Write as _;
    let mut line: String<120> = String::new();
    let _ = write!(line, "RP2354B: the module ({}) programmed in {ms} ms", chip().name());
    let now = Instant::now().as_millis() as u32;
    kvm::with(|en| en.bt_log(&line, now));
}

/// A piece of the flash after an image that didn't check out: its place, length and MD5, into the module's log (to
/// compare with the image's, `odkvmctl device log`).
fn differs(at: u32, len: u32, md5: &[u8; 32]) {
    use core::fmt::Write as _;
    let mut line: String<120> = String::new();
    let _ = write!(line, "RP2354B: flash {at:#08x}+{len:#07x}: md5 {}", core::str::from_utf8(md5).unwrap_or("?"));
    let now = Instant::now().as_millis() as u32;
    kvm::with(|en| en.bt_log(&line, now));
}

/// Programming progress for the engine (`Status.bt_progress`).
fn progress(done: usize, total: usize) {
    let pct = (done * 100 / total.max(1)) as u8;
    kvm::with(|e| e.set_bt_progress(pct));
}

/// Queues what the engine asks of the module; dropped while there is no module (or its link is down). Motion is
/// coalesced ([`Motion`]); anything else goes after the motion before it.
pub fn send(o: BtOut) {
    if state() != State::Up {
        return;
    }
    if let BtOut::Input { host, id, data } = &o
        && Motion::is_motion(*id)
    {
        if let Some((host, id, data)) = MOTION.lock(|m| m.borrow_mut().add(*host, *id, data)) {
            queue(&BtMsg::Input { host, id, data: &data });
        }
        MOTION_READY.signal(());
        return;
    }
    while let Some((host, id, data)) = take_motion() {
        queue(&BtMsg::Input { host, id, data: &data });
    }
    let m = match &o {
        BtOut::Input { host, id, data } => BtMsg::Input { host: *host, id: *id, data },
        BtOut::Select { host, pinned } => BtMsg::Select { host: *host, pinned: *pinned },
        BtOut::Pair { on, seconds } => BtMsg::Pair { on: *on, seconds: *seconds },
        BtOut::Forget(host) => BtMsg::Forget { host: *host },
        BtOut::Passkey { host, value } => BtMsg::Passkey { host: *host, value: *value },
        BtOut::Policy { host, policy } => BtMsg::Policy { host: *host, policy: *policy },
        BtOut::RequestState => BtMsg::RequestState,
        BtOut::Scan { on, seconds } => BtMsg::Scan { on: *on, seconds: *seconds },
        BtOut::PairDevice(addr) => BtMsg::PairDevice { addr: *addr },
        BtOut::ForgetDevice(dev) => BtMsg::ForgetDevice { dev: *dev },
        BtOut::EraseAll => BtMsg::EraseAll,
        BtOut::RequestMap(dev) => BtMsg::RequestMap { dev: *dev },
        BtOut::DeviceOutput { dev, id, data } => BtMsg::DeviceOutput { dev: *dev, id: *id, data },
        BtOut::Control { host, data } => BtMsg::ControlReply { host: *host, data },
    };
    queue(&m);
}

/// A message from the module into the engine.
fn deliver(m: &[u8]) {
    let Ok(msg) = BtMsg::decode(m) else { return };
    match msg {
        BtMsg::Hello { proto, fw_version, .. } => {
            info!("Bluetooth module: protocol {}, firmware {=u32:#x}", proto, fw_version);
            kvm::with(|e| e.bt_hello(fw_version));
        }
        BtMsg::Host(h) => kvm::with(|e| e.bt_host(h)),
        BtMsg::Output { host, id, data } => kvm::with(|e| e.bt_output(host, id, data)),
        BtMsg::Event { kind, host, value } => kvm::with(|e| e.bt_event(kind, host, value)),
        BtMsg::DeviceInput { dev, id, data } => {
            let now = Instant::now().as_millis() as u32;
            kvm::with(|e| e.bt_device_input(dev, id, data, now));
        }
        BtMsg::Device { state, name } => {
            if let Some(bit) = state.dev.checked_sub(1).filter(|i| *i < 8).map(|i| 1u8 << i) {
                if state.ready() {
                    DEVICES_LIVE.fetch_or(bit, Ordering::Relaxed);
                } else {
                    DEVICES_LIVE.fetch_and(!bit, Ordering::Relaxed);
                }
            }
            kvm::with(|e| e.bt_device(state, name));
        }
        BtMsg::DeviceMap { dev, offset, total, data } => kvm::with(|e| e.bt_device_map(dev, offset, total, data)),
        BtMsg::Found { addr, rssi, appearance, name } => kvm::with(|e| e.bt_found(addr, rssi, appearance, name)),
        BtMsg::Log { text } => {
            let now = Instant::now().as_millis() as u32;
            kvm::with(|e| e.bt_log(text, now));
        }
        BtMsg::ControlRequest { host, data } => {
            let now = Instant::now().as_millis() as u32;
            CONTROL_AT.store(now.max(1), Ordering::Relaxed);
            kvm::with(|e| e.bt_control(host, data, now));
        }
        _ => {}
    }
}

/// Why the link loop ended.
#[derive(Clone, Copy)]
enum Exit {
    /// Another firmware version (the module was told to restart into its ROM bootloader).
    Outdated(u32),
    /// No `Hello` in time: blank, a firmware that doesn't come up, or (a dongle) not the module at all.
    Silent,
    /// The link stopped answering.
    Lost,
    /// The host software streams the module's firmware: a module that was up was told to restart into its ROM.
    Update { was_up: bool },
}

/// A frame worth of the message `m`, for the ARQ.
fn push(arq: &mut Arq<8>, m: &BtMsg) {
    let mut buf = [0u8; MAX_MSG];
    if let Ok(n) = m.encode(&mut buf) {
        let _ = arq.push(&buf[..n], m.prio());
    }
}

/// Reads one frame within `timeout`: the next [`FRAME_LEN`] bytes that start with the magic and pass the CRC. Bytes
/// before a magic are skipped, which resynchronises after a lost byte.
/// What came back for a frame.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reply {
    Frame,
    /// Nothing, or not the whole frame, within the time.
    Missing,
    /// A whole frame whose CRC failed.
    Bad,
}

async fn read_frame<L: Line>(line: &mut L, raw: &mut [u8; FRAME_LEN], timeout: Duration) -> Reply {
    let deadline = Instant::now() + timeout;
    let left = || deadline.saturating_duration_since(Instant::now());
    let mut b = [0u8; 1];
    loop {
        match line.read_within(&mut b, left()).await {
            Ok(1) if b[0] == kvm_proto::link::frame::MAGIC => break,
            Ok(0) | Err(()) => return Reply::Missing,
            Ok(_) => {}
        }
    }
    raw[0] = b[0];
    let mut got = 1;
    while got < FRAME_LEN {
        match line.read_within(&mut raw[got..], left()).await {
            Ok(0) | Err(()) => return Reply::Missing,
            Ok(n) => got += n,
        }
    }
    if Frame::decode(raw).is_ok() { Reply::Frame } else { Reply::Bad }
}

/// The link's exchanges over [`LINK_WINDOW`], into the module's log (`odkvmctl device log`) when motion went to a
/// wireless host or an exchange failed: how many, how they failed (each holds every wireless report up for the reply
/// timeout), and where an exchange's time goes: writing the frame, waiting for the reply, idle between exchanges.
#[derive(Default)]
struct LinkWindow {
    since: Option<Instant>,
    exchanges: u32,
    missing: u32,
    bad: u32,
    /// A whole, good frame the ARQ didn't take (out of sequence: one before it went missing).
    refused: u32,
    /// The replies that came (a missing one always takes the whole timeout).
    reply_us: u64,
    reply_max_us: u64,
    write_us: u64,
    write_max_us: u64,
    idle_us: u64,
    /// Motion messages sent (the motion of the exchanges' time, each put together from the mouse's reports).
    motion: u32,
}
const LINK_WINDOW: Duration = Duration::from_secs(5);

/// Microseconds as milliseconds with one decimal.
struct Ms(u64);

impl core::fmt::Display for Ms {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{}.{}", self.0 / 1000, self.0 % 1000 / 100)
    }
}

impl LinkWindow {
    fn idle(&mut self, took: Duration) {
        self.idle_us += took.as_micros();
    }

    fn count(&mut self, reply: Reply, failed: bool, write: Duration, took: Duration) {
        self.since.get_or_insert_with(Instant::now);
        self.exchanges += 1;
        self.write_us += write.as_micros();
        self.write_max_us = self.write_max_us.max(write.as_micros());
        if failed {
            match reply {
                Reply::Missing => self.missing += 1,
                Reply::Bad => self.bad += 1,
                Reply::Frame => self.refused += 1,
            }
        } else {
            self.reply_us += took.as_micros();
            self.reply_max_us = self.reply_max_us.max(took.as_micros());
        }
        if self.since.is_some_and(|t| t.elapsed() >= LINK_WINDOW) {
            let w = core::mem::take(self);
            let failed = w.missing + w.bad + w.refused;
            if failed == 0 && w.motion == 0 {
                return;
            }
            use core::fmt::Write as _;
            let now = Instant::now().as_millis() as u32;
            // Two lines: the log keeps 96 characters of each.
            let mut line: String<96> = String::new();
            let _ = write!(
                line,
                "RP2354B: link 5 s: {} exchanges, {} motion, {failed} failed ({} no reply, {} bad, {} order)",
                w.exchanges, w.motion, w.missing, w.bad, w.refused
            );
            kvm::with(|en| en.bt_log(&line, now));
            let ok = (w.exchanges - failed).max(1) as u64;
            line.clear();
            let _ = write!(
                line,
                "RP2354B: link 5 s: write {} max {}, reply {} max {}, idle {} ms",
                Ms(w.write_us / w.exchanges.max(1) as u64),
                Ms(w.write_max_us),
                Ms(w.reply_us / ok),
                Ms(w.reply_max_us),
                w.idle_us / 1000
            );
            kvm::with(|en| en.bt_log(&line, now));
        }
    }
}

/// Runs the link until it ends. `silent_after`: how long a module may stay without `Hello` (None: as long as it
/// takes). `on_hello(current)` runs on every `Hello` from the module, `current` whether it runs the version wanted.
async fn link_loop<L: Line>(
    line: &mut L,
    seed: u8,
    check: Option<u32>,
    silent_after: Option<Duration>,
    on_hello: &impl Fn(bool),
) -> Exit {
    let mut arq: Arq<8> = Arq::new(seed);
    let mut check = check;
    let started = Instant::now();
    let mut last_ok = started;
    let mut up = false;
    let mut tx = [0u8; FRAME_LEN];
    let mut rx = [0u8; FRAME_LEN];
    let mut window = LinkWindow::default();
    // The module's boot log and anything from before.
    let mut junk = [0u8; 64];
    while let Ok(n) = line.read_within(&mut junk, Duration::from_millis(5)).await {
        if n == 0 {
            break;
        }
    }
    push(&mut arq, &BtMsg::Hello { proto: PROTOCOL_VERSION, fw_version: crate::FW_VERSION, role: 0, flags: 0 });
    // Set once the module is to go into its ROM (another version, or an update): `EnterRom` is on its way, return once
    // it is acknowledged.
    let mut leaving: Option<(Exit, Instant)> = None;
    let mut more = false;
    DEVICES_LIVE.store(0, Ordering::Relaxed);
    loop {
        if let Some((exit, since)) = leaving
            && (!arq.has_pending() || since.elapsed() > Duration::from_millis(300))
        {
            return exit;
        }
        if leaving.is_none() && modstream::WANTED.signaled() {
            if !up {
                return Exit::Update { was_up: false };
            }
            push(&mut arq, &BtMsg::EnterRom);
            leaving = Some((Exit::Update { was_up: true }, Instant::now()));
        }
        if !up && leaving.is_none() && silent_after.is_some_and(|t| started.elapsed() > t) {
            return Exit::Silent;
        }
        if up && last_ok.elapsed() > LINK_TIMEOUT {
            return Exit::Lost;
        }
        while arq.free(Prio::High) > 0 {
            let Ok(m) = TO_BT_HI.try_receive() else { break };
            let _ = arq.push(&m, Prio::High);
        }
        while arq.free(Prio::Low) > 0 {
            let Ok(m) = TO_BT_LO.try_receive() else { break };
            let _ = arq.push(&m, Prio::Low);
        }
        // The motion so far, after what was queued before it.
        if arq.free(Prio::High) > 0
            && let Some((host, id, data)) = take_motion()
        {
            push(&mut arq, &BtMsg::Input { host, id, data: &data });
            window.motion += 1;
        }
        // The module had something to say last time: it may have more, so ask again at once.
        if !arq.has_pending() && !more {
            let busy = DEVICES_LIVE.load(Ordering::Relaxed) != 0 || control_busy();
            let idle = if busy { KEEPALIVE_DEVICES } else { KEEPALIVE };
            let waited = Instant::now();
            let woke = select4(
                TO_BT_HI.ready_to_receive(),
                TO_BT_LO.ready_to_receive(),
                MOTION_READY.wait(),
                Timer::after(idle),
            )
            .await;
            window.idle(waited.elapsed());
            if !matches!(woke, Either4::Fourth(())) {
                continue;
            }
        }
        more = false;
        arq.next_frame().encode(&mut tx);
        let writing = Instant::now();
        if line.write_all(&tx).await.is_err() {
            // A dongle that has no room (or is going away): try again after a while.
            Timer::after(KEEPALIVE).await;
            continue;
        }
        let errors = arq.stats.errors();
        let timeout = if L::UART { REPLY_TIMEOUT } else { REPLY_TIMEOUT_USB };
        let asked = Instant::now();
        let write = asked.duration_since(writing);
        let reply = read_frame(line, &mut rx, timeout).await;
        let took = asked.elapsed();
        let got = if reply == Reply::Frame { arq.receive(&rx) } else { arq.receive(&[0; FRAME_LEN]) };
        let failed = arq.stats.errors() != errors;
        if failed {
            LINK_ERRORS.fetch_add(1, Ordering::Relaxed);
        } else {
            last_ok = Instant::now();
        }
        if up {
            window.count(reply, failed, write, took);
        }
        if let Some(m) = got {
            more = true;
            if let Ok(BtMsg::Hello { fw_version, role, flags, .. }) = BtMsg::decode(&m) {
                if role != ROLE {
                    continue;
                }
                // A firmware from before the chip was in `Hello` was the ESP32-C3's: there was no other.
                let c = Chip::from_u8(flags & hello_flags::CHIP);
                set_chip(if c == Chip::Unknown { Chip::Esp32C3 } else { c });
                let current = check.is_none_or(|want| fw_version == want);
                on_hello(current);
                if !current {
                    // It restarts into its ROM by itself (FORCE_DOWNLOAD_BOOT), on the board's UART and on a dongle
                    // alike: DTR/RTS didn't get a dongle whose firmware runs there reliably (first dongle, 2026-11-14),
                    // and on the board there is no other way.
                    push(&mut arq, &BtMsg::EnterRom);
                    leaving = Some((Exit::Outdated(fw_version), Instant::now()));
                    continue;
                }
                check = None;
                up = true;
                set_state(State::Up);
            }
            deliver(&m);
        }
    }
}

/// The module on the board (core 0; Bluetooth hosts are lesser targets, and core 1 keeps to the AT32F405 links).
/// `fitted`: what `main` read on GPIO29 before it became the UART's RX. `en`: GPIO9, the module's EN through 1 kΩ on
/// boards from 0.18.0 (open drain, released), unconnected before: pulling it low does nothing there.
#[embassy_executor::task]
pub async fn run(mut uart: BufferedUart, fitted: bool, seed: u8, mut en: Flex<'static>) -> ! {
    release(&mut en);
    if !fitted {
        // No module on the board: the dongle task has the state from here on.
        if state() == State::Unknown {
            set_state(State::Absent);
        }
        info!("no Bluetooth module on the board");
        uart_log!("no Bluetooth module on the board (GPIO29 low): an ESP32 board on a front port can be one");
        loop {
            Timer::after_secs(3600).await;
        }
    }
    uart_log!("Bluetooth module fitted");
    set_state(State::Starting);
    let mut seed = seed;
    loop {
        uart.set_baudrate(BAUD);
        let exit = link_loop(&mut uart, seed, Some(wanted()), Some(HELLO_TIMEOUT), &|_| {}).await;
        seed = seed.wrapping_add(0x55);
        kvm::with(|e| e.bt_link_down());
        match exit {
            Exit::Lost => {
                // Maybe it restarted with TX low and sits in its ROM: then restart it once more, into its firmware.
                warn!("Bluetooth module stopped answering");
                uart_log!("Bluetooth module stopped answering");
                set_state(State::Starting);
                if espisp::leave_rom(&mut uart).await {
                    uart_log!("Bluetooth module was in its ROM bootloader: restarted");
                } else {
                    // Hung in its firmware: restarted by EN where there is one (its watchdog does it within 5 s
                    // anyway).
                    reset(&mut en).await;
                }
                continue;
            }
            Exit::Outdated(found) => {
                info!("Bluetooth module: firmware {=u32:#x}, wanted {=u32:#x}", found, wanted());
                uart_log!("Bluetooth module runs another firmware: waiting for an update");
            }
            Exit::Silent => {
                uart_log!("Bluetooth module doesn't answer: waiting for an update");
                // Its chip, from its ROM, for the host software to pick the image; it waits there for the update.
                if chip() == Chip::Unknown {
                    catch_in_rom(&mut uart, &mut en).await;
                    if let Ok(c) = espisp::chip(&mut uart).await {
                        set_chip(c);
                    }
                }
            }
            Exit::Update { .. } => {}
        }
        if !matches!(exit, Exit::Update { .. }) {
            // In its ROM (`EnterRom`) or not answering: Bluetooth off until the host software streams this version.
            set_state(State::NeedsUpdate);
        }
        modstream::WANTED.wait().await;
        set_state(State::Programming);
        // It restarts into its ROM on EnterRom; a module that doesn't answer is caught there.
        Timer::after_millis(300).await;
        if !espisp::listening(&mut uart).await {
            catch_in_rom(&mut uart, &mut en).await;
        }
        uart_log!("Bluetooth module: programming");
        let t = Instant::now();
        match update(&mut uart).await {
            Ok(done) => {
                uart_log!("Bluetooth module programmed in {} ms", t.elapsed().as_millis());
                note_done(t.elapsed().as_millis());
                // An ESP32 is restarted into it by EN, its BOOT strap high on our idle TX.
                if done == espisp::Done::ResetIt {
                    reset(&mut en).await;
                }
            }
            Err(e) => {
                warn!("Bluetooth module: programming failed: {}", e);
                note(e);
                modstream::fail("programming");
                if !espisp::leave_rom(&mut uart).await {
                    reset(&mut en).await;
                }
            }
        }
        // The link now sees whether it answers with this version.
        set_state(State::Starting);
    }
}

/// The module's EN (GPIO9, boards from 0.18.0): released, its 10 kΩ pull-up holds it high.
fn release(en: &mut Flex<'static>) {
    en.set_pull(embassy_rp::gpio::Pull::None);
    en.set_as_input();
}

/// Restarts the module through EN (boards from 0.18.0; nothing happens before): 20 ms low, then up through its RC.
async fn reset(en: &mut Flex<'static>) {
    en.set_low();
    en.set_as_output();
    Timer::after_millis(20).await;
    release(en);
}

/// Into the module's ROM bootloader: its BOOT strap (IO9, on our TX) held low across a reset. First a short break with
/// a reset by EN in it (boards from 0.18.0, as BOOT held at power-up); if no ROM answers, the long break that waits for
/// a reset the module makes by itself.
async fn catch_in_rom(uart: &mut BufferedUart, en: &mut Flex<'static>) {
    uart.set_baudrate(espisp::ROM_BAUD);
    let bits = 300 * espisp::ROM_BAUD / 1000;
    embassy_futures::join::join(uart.send_break(bits), async {
        Timer::after_millis(5).await;
        reset(en).await;
    })
    .await;
    if !espisp::listening(uart).await {
        espisp::break_into_rom(uart, 6000).await;
    }
}

// ── A dongle: an ESP32 board on a front port ─────────────────────────────
//
// An ESP32-C3's own USB serial port: every restart of the chip takes it off USB: its own (an erased chip's ROM finds no
// firmware and restarts every 2.5 s or so, first board 2026-11-14), and the ones the RP2354B makes (DTR/RTS into the
// ROM, RTS out of it). So a session ends with every restart, and what it found out stays with the board ([`Board`],
// by its USB serial number): the next session, when it is back, carries on from there. A CP210x bridge stays on USB
// while its ESP32 restarts: the next session starts at once, over the same line ([`Outcome::Again`]).

/// A front port's ESP32-C3 board for [`dongle_task`] (`host.rs`, when the engine wants it found out).
pub static DONGLE: Channel<CriticalSectionRawMutex, Dongle, 1> = Channel::new();
/// The board on that port left Hub-0 (`host.rs`).
pub static DONGLE_GONE: [Signal<CriticalSectionRawMutex, ()>; kvm_proto::ctrl::PORTS] =
    [const { Signal::new() }; kvm_proto::ctrl::PORTS];

/// Sessions with boards since start, and the last steps they went through (diagnostics: `BOARD_SESSIONS`,
/// `BOARD_STEPS`).
pub static SESSIONS: AtomicU32 = AtomicU32::new(0);
pub static STEPS: AtomicU32 = AtomicU32::new(0);

/// A step of a board's session, one hexadecimal digit in [`STEPS`] (the newest last).
mod step {
    pub const NEW: u32 = 0x1;
    pub const KNOWN: u32 = 0x2;
    pub const HELLO_WAIT: u32 = 0x3;
    pub const SILENT: u32 = 0x4;
    pub const LOST: u32 = 0x5;
    pub const OUTDATED: u32 = 0x6;
    pub const ROM_ANSWERS: u32 = 0x7;
    pub const INTO_ROM: u32 = 0x8;
    pub const LINES_FAILED: u32 = 0x9;
    /// Blank, or adopted (`Request::AdoptModule`): taken from its ROM.
    pub const BLANK: u32 = 0xA;
    pub const DECLINED: u32 = 0xB;
    pub const PROGRAMMING: u32 = 0xC;
    pub const PROGRAMMED: u32 = 0xD;
    pub const PROGRAM_FAILED: u32 = 0xE;
    pub const UP: u32 = 0xF;
}

fn step(code: u32) {
    // Only the dongle task writes it.
    STEPS.store(STEPS.load(Ordering::Relaxed) << 4 | code, Ordering::Relaxed);
}

/// Lets a board out of its ROM bootloader into its firmware. An ESP32-C3's own port: by the RTC watchdog, or by RTS if
/// the ROM doesn't answer (RTS from the ROM brought a board back in the ROM, `espisp::watchdog_restart`). A bridge's
/// ESP32: by RTS, its GPIO0 released (it has no FORCE_DOWNLOAD_BOOT to clear).
async fn out_of_rom(line: &mut crate::dongle::UsbLine) {
    if line.kind == DongleKind::Cp210x || espisp::watchdog_restart(line).await.is_err() {
        let _ = line.reset().await;
    }
}

/// Restarts the chip into its ROM, and notes whether its DTR/RTS went through.
async fn into_rom(line: &mut crate::dongle::UsbLine) {
    step(step::INTO_ROM);
    if line.restart_into_rom().await.is_err() {
        step(step::LINES_FAILED);
    }
}

/// What the KVM knows of a board since power-up, across its restarts.
struct Board {
    serial: String<24>,
    first_seen: Instant,
    /// Since when it should say `Hello` (first seen, programmed, or restarted when it stopped answering): the time
    /// left of [`HELLO_TIMEOUT`] is all the next session waits, as a chip that restarts sooner ends every session.
    waiting_since: Instant,
    /// It said `Hello` as the module, or was blank and is being made one.
    ours: bool,
    /// Restarted into its ROM on purpose: the next session goes there straight away.
    want_rom: bool,
    /// Restarts into the ROM that didn't get there, in a row.
    rom_misses: u8,
    /// Not the module (another firmware or chip): an ordinary device, also when it comes back from its restart.
    declined_at: Option<Instant>,
    /// It won't go into its ROM bootloader: it can't be updated, and is left alone until the KVM restarts.
    parked: bool,
}

const BOARDS: usize = 4;
/// How long a declined board stays declined: long enough for the restart that gave it back to its firmware.
const DECLINED_FOR: Duration = Duration::from_secs(10);
/// After a restart, how long the board may take to leave USB before its port is plugged in anew.
const REJOIN: Duration = Duration::from_millis(1500);
/// How often a restart into the ROM may miss before the board is taken as not the module.
const ROM_MISSES: u8 = 5;

fn board<'a>(boards: &'a mut heapless::Vec<Board, BOARDS>, serial: &String<24>) -> &'a mut Board {
    if let Some(i) = boards.iter().position(|b| &b.serial == serial) {
        return &mut boards[i];
    }
    if boards.is_full() {
        boards.remove(0);
    }
    let _ = boards.push(Board {
        serial: serial.clone(),
        first_seen: Instant::now(),
        waiting_since: Instant::now(),
        ours: false,
        want_rom: false,
        rom_misses: 0,
        declined_at: None,
        parked: false,
    });
    let last = boards.len() - 1;
    &mut boards[last]
}

enum Outcome {
    /// Not the module: an ordinary device from now on.
    Declined,
    /// Unplugged, or off USB for a restart.
    Gone,
    /// The chip behind a bridge restarted: the next session, over the same line.
    Again,
}

/// The chip was just restarted (into its ROM, or its firmware): a bridge's next session starts once the chip is up, an
/// ESP32-C3's when it is back on USB ([`rejoin`]).
async fn restarted(kind: DongleKind, index: usize) -> Outcome {
    match kind {
        DongleKind::Cp210x => {
            Timer::after_millis(300).await;
            Outcome::Again
        }
        DongleKind::UsbJtag => rejoin(index).await,
    }
}

/// The module as an ESP32-C3 board on a front port, for a KVM without it on the board (core 0).
#[embassy_executor::task]
pub async fn dongle_task(seed: u8) -> ! {
    let boards: RefCell<heapless::Vec<Board, BOARDS>> = RefCell::new(heapless::Vec::new());
    let mut seed = seed;
    loop {
        let mut d = DONGLE.receive().await;
        let port = d.port;
        // Its port task signals this only once it has handed the board over: one left from the board before is void.
        DONGLE_GONE[port.index()].reset();
        let outcome = loop {
            SESSIONS.fetch_add(1, Ordering::Relaxed);
            let o = match select(serve(&mut d, &boards, seed), DONGLE_GONE[port.index()].wait()).await {
                Either::First(o) => o,
                Either::Second(()) => Outcome::Gone,
            };
            seed = seed.wrapping_add(0x55);
            if !matches!(o, Outcome::Again) {
                break o;
            }
        };
        match outcome {
            Outcome::Declined => {
                uart_log!("port {}: the ESP32 board is not the Bluetooth module: an ordinary device", port.index());
                kvm::with(|e| e.dongle_declined(port));
                if !matches!(state(), State::Absent | State::Unknown) {
                    kvm::with(|e| e.bt_link_down());
                    set_state(State::Absent);
                }
            }
            // Off USB: unplugged, or a restart (it comes back as a new device, and its board record carries on). The
            // engine has it from the port (`port_detached`: Bluetooth absent until a board is the module again).
            Outcome::Gone | Outcome::Again => {
                kvm::with(|e| e.bt_link_down());
                STATE.store(State::Absent as u8, Ordering::Relaxed);
            }
        }
    }
}

/// The chip was just restarted: it leaves USB, and the session for the device it comes back as carries on (the
/// dongle task ends this one when it leaves). If Hub-0 hasn't seen it go after [`REJOIN`], its port is plugged in
/// anew, which makes it attach anew.
async fn rejoin(index: usize) -> Outcome {
    Timer::after(REJOIN).await;
    kvm::REPLUG[index].signal(());
    core::future::pending().await
}

/// One session with a board on a front port, from its attaching to its leaving USB: finds out whether it is the
/// module, and keeps it running as one; programs it when it runs another version, or none (only if it ever said
/// `Hello`, or is blank). Returns `Declined` when it isn't the module.
async fn serve(d: &mut Dongle, boards: &RefCell<heapless::Vec<Board, BOARDS>>, seed: u8) -> Outcome {
    let Dongle { port, line, serial } = d;
    let port = *port;
    let index = port.index();
    let kind = line.kind;
    // A bridge's UART on, at the link's speed (after the ROM's, from an earlier session).
    if line.start().await.is_err() {
        step(step::LINES_FAILED);
    }
    let check = Some(wanted());
    let rec = |f: &mut dyn FnMut(&mut Board)| f(board(&mut boards.borrow_mut(), serial));
    let get = |f: &dyn Fn(&Board) -> bool| f(board(&mut boards.borrow_mut(), serial));
    let claim = || {
        let mut newly = false;
        rec(&mut |b| {
            newly = !b.ours;
            b.ours = true;
        });
        if newly {
            uart_log!("port {}: the ESP32 board is the Bluetooth module", index);
        }
        kvm::with(|e| e.dongle_claimed(port));
    };

    // Asked to make it the module whatever it runs (`Request::AdoptModule`).
    let adopt = kvm::with(|e| e.dongle_adopt(port));
    if adopt {
        rec(&mut |b| {
            b.declined_at = None;
            b.parked = false;
            b.rom_misses = 0;
        });
    }
    if get(&|b| b.declined_at.is_some_and(|t| t.elapsed() < DECLINED_FOR)) {
        step(step::DECLINED);
        return Outcome::Declined;
    }
    if get(&|b| b.ours) {
        claim();
        if get(&|b| b.parked) {
            // Bluetooth off for this board until the KVM restarts: leave it alone.
            set_state(State::NeedsUpdate);
            return core::future::pending().await;
        }
        step(step::KNOWN);
        if state() != State::Programming {
            set_state(State::Starting);
        }
    } else {
        step(step::NEW);
        if get(&|b| b.first_seen.elapsed() < Duration::from_millis(100)) {
            uart_log!("port {}: an ESP32 board: is it the Bluetooth module?", index);
        }
    }

    if !get(&|b| b.want_rom) {
        // What is left of the time to say `Hello` (an erased chip restarts every 2.5 s or so, which ends every session).
        let mut window = HELLO_TIMEOUT;
        rec(&mut |b| window = HELLO_TIMEOUT.checked_sub(b.waiting_since.elapsed()).unwrap_or(Duration::from_ticks(0)));
        let window = window.max(Duration::from_millis(500));
        step(step::HELLO_WAIT);
        let on_hello = |current: bool| {
            claim();
            if current {
                step(step::UP);
                rec(&mut |b| b.rom_misses = 0);
            }
        };
        let exit = link_loop(line, seed, check, Some(window), &on_hello).await;
        kvm::with(|e| e.bt_link_down());
        match exit {
            Exit::Lost => {
                step(step::LOST);
                warn!("Bluetooth module (port {}) stopped answering", index);
                uart_log!("Bluetooth module on port {} stopped answering: restarting it", index);
                set_state(State::Starting);
                rec(&mut |b| b.waiting_since = Instant::now());
                let _ = line.reset().await;
                return restarted(kind, index).await;
            }
            Exit::Outdated(found) => {
                // It restarts into its ROM on EnterRom (DTR/RTS is the way in if it doesn't).
                step(step::OUTDATED);
                info!("Bluetooth module (port {}): firmware {=u32:#x}, wanted {=u32:#x}", index, found, wanted());
                rec(&mut |b| b.want_rom = true);
                return restarted(kind, index).await;
            }
            Exit::Update { was_up: true } => {
                // Told to restart into its ROM for the update.
                rec(&mut |b| b.want_rom = true);
                return restarted(kind, index).await;
            }
            Exit::Silent | Exit::Update { was_up: false } => step(step::SILENT),
        }
    }

    // Its ROM bootloader: it may listen already (restarted into it on purpose, or before by someone); else restart it
    // into it.
    if !espisp::listening(line).await {
        let mut misses = 0;
        rec(&mut |b| {
            b.rom_misses += 1;
            misses = b.rom_misses;
            b.want_rom = true;
        });
        if misses > ROM_MISSES {
            // It won't go into its ROM over USB (a chip without its USB serial port's reset, or not an ESP32).
            uart_log!("port {}: the ESP32 board doesn't start its ROM bootloader", index);
            if !get(&|b| b.ours) {
                step(step::DECLINED);
                rec(&mut |b| b.declined_at = Some(Instant::now()));
                return Outcome::Declined;
            }
            rec(&mut |b| b.parked = true);
            set_state(State::NeedsUpdate);
            return core::future::pending().await;
        }
        into_rom(line).await;
        return restarted(kind, index).await;
    }
    step(step::ROM_ANSWERS);
    rec(&mut |b| {
        b.want_rom = false;
        b.rom_misses = 0;
    });
    if !get(&|b| b.ours) && adopt {
        // Adopted: whatever its flash holds, it is the module now, and waits here for its firmware.
        match espisp::chip(line).await {
            Ok(c) => {
                step(step::BLANK);
                uart_log!("port {}: adopting the ESP32 board ({}) as the Bluetooth module", index, c.name());
                set_chip(c);
                claim();
            }
            Err(_) => {
                // Not a chip the module can be.
                step(step::DECLINED);
                rec(&mut |b| b.declined_at = Some(Instant::now()));
                out_of_rom(line).await;
                return match kind {
                    DongleKind::Cp210x => Outcome::Declined,
                    DongleKind::UsbJtag => rejoin(index).await,
                };
            }
        }
    } else if !get(&|b| b.ours) {
        // Someone's own ESP32 board unless it is a blank ESP32-C3 or ESP32 (or adopted, above).
        let Ok(Some(c)) = espisp::blank(line).await else {
            step(step::DECLINED);
            rec(&mut |b| b.declined_at = Some(Instant::now()));
            // Back to its own firmware: an ESP32-C3 comes back as a new device, which is then declined at once.
            out_of_rom(line).await;
            return match kind {
                DongleKind::Cp210x => Outcome::Declined,
                DongleKind::UsbJtag => rejoin(index).await,
            };
        };
        step(step::BLANK);
        set_chip(c);
        claim();
    } else if let Ok(c) = espisp::chip(line).await {
        // The module in its ROM: its chip picks the image.
        set_chip(c);
    }

    // In its ROM: programmed as soon as the host software streams this version's firmware.
    if !modstream::WANTED.signaled() {
        uart_log!("Bluetooth module on port {}: runs another firmware, or none: waiting for an update", index);
        set_state(State::NeedsUpdate);
    }
    modstream::WANTED.wait().await;
    set_state(State::Programming);
    step(step::PROGRAMMING);
    uart_log!("Bluetooth module on port {}: programming", index);
    let t = Instant::now();
    line.programming(true);
    let result = update(line).await;
    line.programming(false);
    step(if result.is_ok() { step::PROGRAMMED } else { step::PROGRAM_FAILED });
    match result {
        Ok(done) => {
            uart_log!("Bluetooth module on port {} programmed in {} ms", index, t.elapsed().as_millis());
            note_done(t.elapsed().as_millis());
            // An ESP32 behind a bridge: by RTS, with GPIO0 high.
            if done == espisp::Done::ResetIt {
                let _ = line.reset().await;
            }
        }
        Err(e) => {
            warn!("Bluetooth module (port {}): programming failed: {}", index, e);
            note(e);
            modstream::fail("programming");
        }
    }
    rec(&mut |b| {
        b.waiting_since = Instant::now();
        // After a failed transfer it waits in its ROM for the next one.
        b.want_rom = result.is_err();
    });
    set_state(State::Starting);
    // Into its new firmware (programming ended with the watchdog restart): it comes back as a new device, whose session
    // hears its `Hello`. A transfer that failed left it in its ROM.
    if result.is_err() {
        out_of_rom(line).await;
    }
    restarted(kind, index).await
}
