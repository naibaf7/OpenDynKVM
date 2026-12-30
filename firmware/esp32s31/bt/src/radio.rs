//! The ESP32-S31's Bluetooth controller (esp-radio's, dual mode), shared by the LE stack and the Classic host
//! ([`crate::split`]).

use embassy_executor::Spawner;
use esp_hal::system::Cpu;
use esp_radio::ble::controller::BleConnector;

use crate::split::Split;

pub type Controller = Split;

/// The controller's task's stack. An interrupt runs on the stack of the task it interrupts (esp-riscv-rt's trap entry),
/// so on this core the AT32F405 links' executor runs on this one too, next to the controller's own interrupts and, for
/// Classic, the pairing's elliptic curves (8 KB by esp-radio's reckoning). As much as on the ESP32, where esp-radio's
/// 4 KB overran (`firmware/esp32/src/radio.rs`).
const CONTROLLER_STACK: u16 = 12 * 1024;

/// The controller, for `activities` LE activities at once (connections, advertising, scanning) and a Classic link per
/// device slot, and the Classic host started on it. Its task runs on core 1, below the AT32F405 links and next to the
/// stack.
pub fn controller(spawner: Spawner, bt: esp_hal::peripherals::BT<'static>, activities: u8) -> Controller {
    let config = esp_radio::ble::Config::default()
        .with_max_connections(activities)
        .with_task_stack_size(CONTROLLER_STACK)
        .with_task_cpu(Cpu::AppCpu);
    #[cfg(feature = "classic")]
    let config = config.with_bredr_max_connections(kvm_proto::link::bt::MAX_DEVICES as u8);
    Split::new(spawner, BleConnector::new(bt, config).expect("Bluetooth controller"))
}
