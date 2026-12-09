//! OpenDynKVM firmware for the extension boxes' AT32F405: the Type B and the Type A 3:1 video switch box
//! (hardware/typeB, hardware/typeA; extensions_plan.md; link-protocol.md).
//!
//! One image for both boards; PC14 says which. The box is a device on the LINK chain with three units: the video
//! switch, its button and its status LED ([`chain`]):
//! - **Port A** (OTGHS1) is a USB device, "OpenDynKVM Box (Type A/B)", for its master: a PC with the KVM software, a
//!   KVM's middle rear port, a KVM's front port (A-to-C cable), or the Port B of the box before it.
//! - **Port B** (OTGFS1) is a USB host for the next box; the box forwards what is meant for it.
//!
//! A box without a master (none has talked to it for 3 s) works on its own: the button cycles the inputs and the LED
//! shows the input. Its firmware is updated from a PC only: the ROM's DFU on Port A, entered with `DFU` or with the
//! button held at power-up.
#![no_std]
#![no_main]

#[path = "../../at32f405/src/adc.rs"]
#[allow(dead_code)] // the KVM's port readings
mod adc;
mod app;
mod board;
mod bootloader;
mod chain;
#[path = "../../at32f405/src/clocks.rs"]
mod clocks;
mod edid;
mod led;
#[path = "../../at32f405/src/otg.rs"]
mod otg;
#[path = "../../at32f405/src/time.rs"]
mod time;
mod vbus;
mod video;

use core::sync::atomic::Ordering;

use defmt::{info, unwrap, warn};
use embassy_executor::Spawner;
use embassy_time::{Duration, Instant, Ticker};
use embassy_usb::class::hid::{self, HidReaderWriter};
use embassy_usb::{Builder, UsbDevice};
use kvm_proto::ext::msg::{Event, EventKind, NO_INPUT};
use kvm_proto::ext::usb;
use kvm_proto::ext::{Device, Identity};
use static_cell::StaticCell;
use {defmt_rtt as _, panic_probe as _};

use board::{Board, cycles};

pub const FW_VERSION: u32 = {
    let (major, minor, patch) = kvm_proto::FIRMWARE_VERSION;
    kvm_proto::version_u32(major, minor, patch)
};

/// The boards' revision, `INFO.hw_rev`: hardware 0.2.0 of both boxes.
const HW_REV: u8 = 2;
/// Events the box keeps for the master (its one button makes two per press).
const EVENTS: usize = 16;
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
            chain::WAKE.signal(());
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
            let hpd_low_ms = video::state(|s| s.hpd_low_ms);
            video::CMD.signal(video::Cmd::Select { input: next, retrain: true, hpd_low_ms });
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

#[embassy_executor::task]
async fn usb_task(mut dev: UsbDevice<'static, otg::Driver>) -> ! {
    dev.run().await
}

/// Port A's USB device: one vendor HID interface (link-protocol.md §3).
fn usb_device(board: Board, uid: &[u8; 12]) -> (UsbDevice<'static, otg::Driver>, chain::Reader, chain::Writer) {
    static EP_OUT: StaticCell<[u8; 256]> = StaticCell::new();
    static SERIAL: StaticCell<[u8; 24]> = StaticCell::new();
    static CONFIG_DESC: StaticCell<[u8; 128]> = StaticCell::new();
    static BOS_DESC: StaticCell<[u8; 32]> = StaticCell::new();
    static MSOS_DESC: StaticCell<[u8; 0]> = StaticCell::new();
    static CONTROL: StaticCell<[u8; 64]> = StaticCell::new();
    static HID_STATE: StaticCell<hid::State<'static>> = StaticCell::new();

    let driver = otg::Driver::new(otg::Port::Hs, EP_OUT.init([0; 256]));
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
    config.max_power = 500; // the box and the boxes it feeds may take their 5 V from this port
    config.max_packet_size_0 = 64;
    let mut builder = Builder::new(
        driver,
        config,
        CONFIG_DESC.init([0; 128]),
        BOS_DESC.init([0; 32]),
        MSOS_DESC.init([]),
        CONTROL.init([0; 64]),
    );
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
    let crystal = clocks::init();
    cycles::init(cp.DCB, cp.DWT);
    time::init(cp.SYST);
    let board = board::init();
    // Button held at power-up: the ROM's USB DFU on Port A.
    if !board::BUTTON.is_high() {
        cortex_m::asm::delay(clocks::SYSCLK_HZ / 20);
        if !board::BUTTON.is_high() {
            bootloader::enter();
        }
    }
    let uid = board::uid();
    let id = Identity { uid, kind: app::kind(board), fw_version: FW_VERSION, hw_rev: HW_REV };
    DEVICE.set(Device::new(id));
    info!("{} box, firmware {=u32:#x}, UID {=[u8]:02x}", board, FW_VERSION, uid);
    if crystal {
        let (dev, reader, writer) = usb_device(board, &uid);
        let vbus_a = vbus::init();
        spawner.spawn(unwrap!(vbus::run(vbus_a)));
        spawner.spawn(unwrap!(usb_task(dev)));
        spawner.spawn(unwrap!(chain::upstream(reader, writer, id)));
        spawner.spawn(unwrap!(chain::downstream()));
    } else {
        // both USB controllers need the crystal: the box switches on its own, its button picks the input
        warn!("the 12 MHz crystal doesn't run: no USB");
    }
    spawner.spawn(unwrap!(video::run(board)));
    spawner.spawn(unwrap!(button_task(board)));
    spawner.spawn(unwrap!(led_task()));
}
