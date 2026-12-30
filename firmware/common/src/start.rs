//! The start-up both chips share. Their `main.rs` makes the drivers and hands them over: first the engine with its saved
//! settings ([`engine`]), then, once the links run on core 1, core 0's tasks ([`tasks`]).

use defmt::{info, unwrap};
use embassy_executor::Spawner;
use kvm_core::store::Store;
use kvm_proto::ctrl::{Info, PORTS, Port, caps};

use crate::board::{Board, Kind};
use crate::chip::{Flex, I2cBus, Input, Leds};
use crate::uartlog::uart_log;
use crate::{diag, host, kvm, link, middle, power, selftest, storage, system, ui, update, usbh};

/// The first line on the console.
pub fn banner(kind: Kind) {
    let (v, hw) = (kvm_proto::FIRMWARE_VERSION, kind.hardware());
    uart_log!(
        "OpenDynKVM {} firmware {}.{}.{}, hardware {}.{}.{} ({:?})",
        crate::chip::NAME,
        v.0,
        v.1,
        v.2,
        hw.0,
        hw.1,
        hw.2,
        kind
    );
    if kind.degraded() {
        uart_log!("no TUSB320 answers: PC3 and PC4 are off");
    }
}

/// Starts the engine with what the flash holds; the flash driver is up by now. `module_updates`: it can pass the
/// Bluetooth module's firmware on. `key`: the KVM's.
pub async fn engine(board: Board, serial: [u8; 8], module_updates: bool, key: &Input<'static>) -> Option<Store> {
    let kind = board.kind;
    let hw = kind.hardware();
    // The slots first: that says whether the data partition is this firmware's.
    let updates = update::init().is_some();
    let (store, config) = storage::open();
    let info = Info {
        proto: kvm_proto::ctrl::PROTOCOL_VERSION,
        rp_fw: crate::FW_VERSION,
        at_fw: [0; 2],
        hw: kvm_proto::version_u32(hw.0, hw.1, hw.2),
        serial,
        caps: caps::MIRRORED
            | caps::IDENTITY
            | caps::PASSTHROUGH
            | caps::VIAL
            | if kind.aux1() { caps::AUX1 } else { 0 }
            | if kind.rear4() { caps::PCS4 } else { 0 }
            | if updates { caps::FW_UPDATE } else { 0 }
            | if module_updates { caps::BT_UPDATE } else { 0 },
        bt_fw: 0,
    };
    let serial_str = core::str::from_utf8(&info.serial).unwrap_or("");
    kvm::init(config, info, serial_str, board);
    storage::restore(&store);

    // The KVM's key held at power-up: the AT32F405s get up to 5 more programming attempts (software.md §4.9), and
    // switching and configuration from software are allowed again (§4.6). Read before the links start, which decide
    // about programming.
    let held = ui::held_at_power_up(key).await;
    if held {
        kvm::with(|e| e.allow_software(true, true));
        info!("key held at power-up: programming attempts start again, software control allowed");
        uart_log!("key held at power-up: programming attempts start again, software control allowed");
    }
    storage::load_at32_record(&store, link::image_crc(), held);
    store
}

/// What core 0's tasks run on.
pub struct Parts {
    pub kind: Kind,
    pub store: Option<Store>,
    /// The root port, with Hub-0 on it.
    pub usb: usbh::Host,
    pub key: Input<'static>,
    pub leds: Leds,
    pub power: power::Inputs,
    /// The middle ports' CC controllers, their interrupt line, and which of them answered; None on a board without.
    pub middle: Option<(I2cBus, Input<'static>, [bool; 2])>,
    /// Each front port's FAULT line, in `Port` order.
    pub faults: [Flex<'static>; PORTS],
}

/// Starts core 0's tasks, all but the Bluetooth side and the sound output, which each chip runs its own way.
pub fn tasks(spawner: Spawner, p: Parts) {
    let aux1 = p.kind.aux1();
    let (root, handle) = host::start(p.usb);
    spawner.spawn(unwrap!(host::hub_task(root, handle.clone())));
    for &port in Port::ALL.iter().filter(|p| aux1 || **p != Port::Aux1) {
        spawner.spawn(unwrap!(host::port_task(port, handle.clone())));
    }
    for k in 0..2 {
        spawner.spawn(unwrap!(link::dispatch(k)));
        spawner.spawn(unwrap!(link::uploader(k)));
    }
    spawner.spawn(unwrap!(ui::run(p.key, p.leds)));
    spawner.spawn(unwrap!(power::monitor(p.power)));
    if let Some((bus, int, found)) = p.middle.filter(|m| m.2.contains(&true)) {
        spawner.spawn(unwrap!(middle::run(bus, int, found)));
    }
    // The FAULT lines: inputs, with their 10 kΩ pull-ups on the board.
    for (&port, mut pin) in Port::ALL.iter().zip(p.faults) {
        if port != Port::Aux1 || aux1 {
            pin.set_as_input();
            spawner.spawn(unwrap!(power::port_power(port, pin)));
        }
    }
    spawner.spawn(unwrap!(storage::run(p.store)));
    spawner.spawn(unwrap!(update::run()));
    spawner.spawn(unwrap!(selftest::run()));
    spawner.spawn(unwrap!(system::ticker()));
    spawner.spawn(unwrap!(system::reboots()));
    spawner.spawn(unwrap!(diag::run()));
    spawner.spawn(unwrap!(kvm::lag_watch()));
}
