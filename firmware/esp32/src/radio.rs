//! The ESP32's controller (esp-radio's, dual mode), shared by the LE stack and the Classic host ([`crate::split`]).

use embassy_executor::Spawner;
use esp_radio::ble::controller::BleConnector;

use crate::split::Split;

pub type Controller = Split;

/// The controller's task's stack. ESP-IDF gives it 3.5 KB and runs interrupts on a stack of their own; under esp-rtos
/// every interrupt runs on the stack of the task it interrupts, so this one also holds the controller's interrupt
/// (its ROM's handlers, at an ESP-IDF interrupt stack's 1.5 KB) and the link's executor (`link::run`, 1.5 KB measured
/// with `-Zemit-stack-sizes`), each with its trap frame. esp-radio's 4 KB overran into the heap block below it once a
/// connection came up, LE or Classic (2026-11-24: a jump to an address made of a packet's bytes).
const CONTROLLER_STACK: u16 = 12 * 1024;

/// The controller, for `activities` LE activities at once (the ESP32's controller takes 9 at most), and the Classic
/// host started on it.
pub fn controller(spawner: Spawner, bt: esp_hal::peripherals::BT<'static>, activities: u8) -> Controller {
    let config = esp_radio::ble::Config::default()
        .with_max_connections(activities.min(9))
        .with_task_stack_size(CONTROLLER_STACK);
    Split::new(spawner, BleConnector::new(bt, config).expect("Bluetooth controller"))
}
