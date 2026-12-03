//! OpenDynKVM firmware for the extension boxes' AT32F405: the Type B and the Type A 3:1 video switch box
//! (hardware/typeB, hardware/typeA; extensions_plan.md; link-protocol.md).
//!
//! One image for both boards; PC14 says which. Two modes, chosen at power-up (link-protocol.md §1, §11):
//! - **Link mode**: the box is a device on the KVM's LINK bus ([`kvm_proto::ext`]) with three units: the video switch,
//!   its button and its status LED. Its `BUS_SEL` is high, so the bus also runs through it to the boxes behind it.
//! - **USB mode**, with a PC on port A: the box is a USB device ("OpenDynKVM Box (Type A/B)") and the master of the
//!   bus behind its port B, which the KVM software drives through it ([`bridge`]).
//!
//! In both, a box without a master (none has talked to it for 3 s) works on its own: the button cycles the inputs and
//! the LED shows the input. Its firmware is updated over USB only: the ROM's DFU on port A, entered from USB mode or
//! with the button held at power-up.
#![no_std]
#![no_main]

mod app;
mod board;
mod bootloader;
mod bridge;
mod clocks;
mod edid;
mod led;
#[path = "../../at32f405/src/time.rs"]
mod time;
mod uart;
mod usbfs;
mod video;

use core::sync::atomic::{AtomicBool, Ordering};

use defmt::{info, unwrap};
use embassy_executor::Spawner;
use embassy_futures::select::select;
use embassy_time::{Duration, Instant, Ticker, Timer};
use kvm_proto::ext::msg::{Event, EventKind, NO_INPUT};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_usb::class::hid::{self, HidReaderWriter};
use embassy_usb::{Builder, Handler, UsbDevice};
use kvm_proto::ext::usb;
use kvm_proto::ext::{Action, Device, Identity, Receiver, RxEvent};
use static_cell::StaticCell;
use {defmt_rtt as _, panic_probe as _};

use board::{Board, cycles};

pub const FW_VERSION: u32 = {
    let (major, minor, patch) = kvm_proto::FIRMWARE_VERSION;
    kvm_proto::version_u32(major, minor, patch)
};

/// The boards' revision, `INFO.hw_rev` (hardware 0.1.0 of both boxes).
const HW_REV: u8 = 1;
/// Events the box keeps for the master (its one button makes two per press).
const EVENTS: usize = 16;
/// The shortest gap between the end of a request and our reply: the master's transceiver lets go of the bus.
const TURNAROUND_US: u32 = 30;
/// A press this long is a long press (Type A: read the monitor's EDID again).
const LONG_PRESS: Duration = Duration::from_millis(2_000);

type Dev = Device<EVENTS>;

static DEVICE: static_device::Cell = static_device::Cell::new();

/// The device state shared by the link task (frames) and the button task (events).
mod static_device {
    use core::cell::RefCell;

    use critical_section::Mutex;

    use super::Dev;

    pub struct Cell(Mutex<RefCell<Option<Dev>>>);

    impl Cell {
        pub const fn new() -> Self {
            Self(Mutex::new(RefCell::new(None)))
        }

        pub fn set(&self, d: Dev) {
            critical_section::with(|cs| *self.0.borrow_ref_mut(cs) = Some(d));
        }

        pub fn with<R>(&self, f: impl FnOnce(&mut Dev) -> R) -> R {
            critical_section::with(|cs| f(self.0.borrow_ref_mut(cs).as_mut().expect("device set at boot")))
        }
    }
}

fn now_ms() -> u32 {
    Instant::now().as_millis() as u32
}

/// The LINK bus: frames in, replies out, after the delay the protocol asks for.
#[embassy_executor::task]
async fn link_task(board: Board) -> ! {
    let mut app = app::BoxApp::new(board);
    let mut rx = Receiver::new();
    let mut reader = uart::Reader::new();
    let mut wire = [0u8; kvm_proto::ext::frame::MAX_WIRE];
    loop {
        // woken by the line going idle after a frame, or every 50 ms for the address timeout
        let _ = select(uart::IDLE.wait(), Timer::after_millis(50)).await;
        let idle_at = uart::IDLE_AT.load(Ordering::Relaxed);
        let mut pending: Option<(u32, usize, Action)> = None;
        reader.drain(|b| {
            if rx.push(b) == RxEvent::Frame
                && let Some(f) = rx.frame()
            {
                let (reply, action) = DEVICE.with(|d| {
                    let (r, a) = d.handle(&f, now_ms(), &mut app);
                    let r = r.map(|r| {
                        wire[..r.wire.len()].copy_from_slice(r.wire);
                        (r.delay_us, r.wire.len())
                    });
                    (r, a)
                });
                if let Some((delay, len)) = reply {
                    pending = Some((delay, len, action));
                } else if action != Action::None {
                    pending = Some((0, 0, action));
                }
            }
        });
        DEVICE.with(|d| d.tick(now_ms()));
        let Some((delay_us, len, action)) = pending else { continue };
        if len > 0 {
            // the reply's time counts from the end of the request (the idle interrupt's time stamp)
            cycles::wait_since(idle_at, cycles::from_us(delay_us.max(TURNAROUND_US)));
            uart::send(&wire[..len]);
        }
        match action {
            Action::None => {}
            Action::Reset => {
                Timer::after_millis(2).await;
                cortex_m::peripheral::SCB::sys_reset();
            }
            Action::Identify(seconds) => {
                app::IDENTIFY_UNTIL.store(now_ms().wrapping_add(seconds as u32 * 1000), Ordering::Relaxed);
                app::IDENTIFY.store(seconds > 0, Ordering::Relaxed);
            }
        }
    }
}

/// The side button: events for the master, or on its own the next input (and on Type A a long press re-reads the
/// monitor's EDID).
#[embassy_executor::task]
async fn button_task(board: Board) -> ! {
    let mut ticker = Ticker::every(Duration::from_millis(5));
    let mut stable = false;
    let mut count = 0u8;
    let mut pressed_at = Instant::now();
    loop {
        ticker.next().await;
        let down = !board::BUTTON.is_high();
        if down == stable {
            count = 0;
            continue;
        }
        count += 1;
        if count < 4 {
            continue; // 20 ms debounce
        }
        stable = down;
        count = 0;
        let master = DEVICE.with(|d| d.master_present());
        let kind = if down { EventKind::ButtonDown } else { EventKind::ButtonUp };
        if master {
            DEVICE.with(|d| d.push_event(Event { unit: app::UNIT_BUTTON, kind, index: 0, value: 0 }));
            continue;
        }
        if down {
            pressed_at = Instant::now();
        } else if pressed_at.elapsed() >= LONG_PRESS {
            if board == Board::TypeA {
                video::CMD.signal(video::Cmd::Learn);
            }
        } else {
            let input = video::state(|s| s.input);
            let next = if input == NO_INPUT { 0 } else { (input + 1) % app::INPUTS };
            video::state(|s| s.changed = true);
            video::CMD.signal(video::Cmd::Select { input: next, retrain: true });
        }
    }
}

/// The status LED: the master's colour, or the input's; blinking while identify runs.
#[embassy_executor::task]
async fn led_task() -> ! {
    let mut ticker = Ticker::every(Duration::from_millis(50));
    let mut last = [1u8; 3];
    let mut tick = 0u32;
    loop {
        ticker.next().await;
        tick = tick.wrapping_add(1);
        if app::IDENTIFY.load(Ordering::Relaxed)
            && now_ms().wrapping_sub(app::IDENTIFY_UNTIL.load(Ordering::Relaxed)) < u32::MAX / 2
        {
            app::IDENTIFY.store(false, Ordering::Relaxed);
        }
        let master = DEVICE.with(|d| d.master_present());
        let set = app::LED_RGB.load(Ordering::Relaxed);
        let colour = if master && set & 1 << 24 != 0 {
            [(set >> 16) as u8, (set >> 8) as u8, set as u8]
        } else {
            match video::state(|s| s.input) {
                i if (i as usize) < led::INPUT_COLOURS.len() => led::INPUT_COLOURS[i as usize],
                _ => [0, 0, 0],
            }
        };
        let mut c = led::dim(colour, app::BRIGHTNESS.load(Ordering::Relaxed));
        if app::IDENTIFY.load(Ordering::Relaxed) && (tick / 5) % 2 == 1 {
            c = [255, 255, 255];
        }
        if c != last {
            led::show(c[0], c[1], c[2]);
            last = c;
        }
    }
}

/// How long a candidate USB port gets to send a bus reset before the box takes it for the LINK bus.
const USB_WAIT: Duration = Duration::from_millis(300);

static USB_RESET: AtomicBool = AtomicBool::new(false);
static USB_STOP: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// Notes the host's first bus reset: a PC is on port A.
struct UsbEvents;

impl Handler for UsbEvents {
    fn reset(&mut self) {
        USB_RESET.store(true, Ordering::Relaxed);
    }
}

#[embassy_executor::task]
async fn usb_task(mut dev: UsbDevice<'static, usbfs::Driver>) -> ! {
    // `run` never returns: only the stop signal ends this
    let _ = select(dev.run(), USB_STOP.wait()).await;
    usbfs::shutdown();
    info!("no USB host on port A: link mode");
    loop {
        Timer::after_secs(3600).await;
    }
}

/// The USB device: one vendor HID interface (link-protocol.md §11).
fn usb_device(board: Board, uid: &[u8; 12]) -> (UsbDevice<'static, usbfs::Driver>, bridge::Reader, bridge::Writer) {
    static EP_OUT: StaticCell<[u8; 256]> = StaticCell::new();
    static SERIAL: StaticCell<[u8; 24]> = StaticCell::new();
    static CONFIG_DESC: StaticCell<[u8; 128]> = StaticCell::new();
    static BOS_DESC: StaticCell<[u8; 32]> = StaticCell::new();
    static MSOS_DESC: StaticCell<[u8; 0]> = StaticCell::new();
    static CONTROL: StaticCell<[u8; 64]> = StaticCell::new();
    static HID_STATE: StaticCell<hid::State<'static>> = StaticCell::new();
    static EVENTS: StaticCell<UsbEvents> = StaticCell::new();

    usbfs::clock_init();
    let driver = usbfs::Driver::new(EP_OUT.init([0; 256]));
    let serial = SERIAL.init([0; 24]);
    for (k, b) in uid.iter().enumerate() {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        serial[2 * k] = HEX[(b >> 4) as usize];
        serial[2 * k + 1] = HEX[(b & 15) as usize];
    }
    let mut config = embassy_usb::Config::new(usb::VID, usb::PID);
    config.manufacturer = Some(usb::MANUFACTURER);
    config.product = Some(usb::product_string(app::kind(board)));
    config.serial_number = Some(core::str::from_utf8(serial).unwrap_or("0"));
    config.max_power = 500; // the box and the boxes it feeds take their 5 V from this port
    config.max_packet_size_0 = 64;
    let mut builder = Builder::new(
        driver,
        config,
        CONFIG_DESC.init([0; 128]),
        BOS_DESC.init([0; 32]),
        MSOS_DESC.init([]),
        CONTROL.init([0; 64]),
    );
    builder.handler(EVENTS.init(UsbEvents));
    let hid_config = hid::Config {
        report_descriptor: &usb::REPORT_DESCRIPTOR,
        request_handler: None,
        poll_ms: 1,
        max_packet_size: usb::REPORT_LEN as u16,
        hid_subclass: hid::HidSubclass::No,
        hid_boot_protocol: hid::HidBootProtocol::None,
    };
    let hid = HidReaderWriter::<_, { usb::REPORT_LEN }, { usb::REPORT_LEN }>::new(
        &mut builder,
        HID_STATE.init(hid::State::new()),
        hid_config,
    );
    let (reader, writer) = hid.split();
    (builder.build(), reader, writer)
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let cp = unwrap!(cortex_m::Peripherals::take());
    clocks::init();
    cycles::init(cp.DCB, cp.DWT);
    time::init(cp.SYST);
    let board = board::init();
    // Button held at power-up: the ROM's USB DFU on port A (BUS_SEL stays low, its pull-down's level).
    if !board::BUTTON.is_high() {
        cortex_m::asm::delay(clocks::SYSCLK_HZ / 20);
        if !board::BUTTON.is_high() {
            bootloader::enter();
        }
    }
    let uid = board::uid();
    let id = Identity { uid, kind: app::kind(board), fw_version: FW_VERSION, hw_rev: HW_REV };
    DEVICE.set(Device::new(id, cortex_m::peripheral::SYST::get_current() ^ cycles::now()));

    // USB mode if a PC answers on port A within USB_WAIT; never when port A plainly carries the LINK bus.
    let mut usb_mode = false;
    if !board::port_a_is_link_bus() {
        let (dev, reader, writer) = usb_device(board, &uid);
        spawner.spawn(unwrap!(usb_task(dev)));
        let start = Instant::now();
        while start.elapsed() < USB_WAIT && !USB_RESET.load(Ordering::Relaxed) {
            Timer::after_millis(5).await;
        }
        usb_mode = USB_RESET.load(Ordering::Relaxed);
        if usb_mode {
            uart::init();
            spawner.spawn(unwrap!(bridge::run(board, reader, writer, id)));
        } else {
            USB_STOP.signal(());
        }
    }
    if !usb_mode {
        // the LINK bus runs through this box: the boxes behind it are reachable
        board::bridge_bus(true);
        uart::init();
        spawner.spawn(unwrap!(link_task(board)));
    }
    info!("{} box, firmware {=u32:#x}, UID {=[u8]:02x}, {} mode", board, FW_VERSION, uid, if usb_mode { "USB" } else { "link" });
    spawner.spawn(unwrap!(video::run(board)));
    spawner.spawn(unwrap!(button_task(board)));
    spawner.spawn(unwrap!(led_task()));
}
