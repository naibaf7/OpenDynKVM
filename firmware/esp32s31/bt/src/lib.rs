//! The ESP32-S31 port's Bluetooth side: the module firmware's own sources (`firmware/esp32c3/src`), which otherwise run
//! on an ESP32 behind a serial link, here as tasks next to the switching engine (software.md §4.15). What the serial
//! link did, [`link`]'s queues do; the messages are the same.
//!
//! The chip is dual mode, as the original ESP32: the ESP32 module's Classic host (`firmware/esp32/src/classic.rs`, the
//! gamepads that pair only over Classic) runs here too, on esp-radio's own dual mode (its feature `bredr`). Its sound
//! (`firmware/esp32/src/sound.rs`, feature `bt-audio`) runs only here, and so does LE Audio
//! (`firmware/esp32c3/src/leaudio.rs` for headsets, `hostsound.rs` for hosts, feature `le-audio`).
#![no_std]

extern crate alloc;

#[path = "../../../esp32c3/src/ble.rs"]
mod ble;
#[path = "../../../esp32c3/src/bonds.rs"]
mod bonds;
#[cfg(feature = "classic")]
#[path = "../../../esp32/src/classic.rs"]
mod classic;
#[path = "../../../esp32c3/src/devices.rs"]
mod devices;
pub mod flash;
#[cfg(feature = "le-audio")]
#[path = "../../../esp32c3/src/hostsound.rs"]
mod hostsound;
#[cfg(feature = "le-audio")]
#[path = "../../../esp32c3/src/leaudio.rs"]
mod leaudio;
pub mod link;
mod log;
mod radio;
#[path = "../../../esp32/src/split.rs"]
mod split;
#[path = "../../../esp32c3/src/stacklog.rs"]
mod stacklog;
#[path = "../../../esp32c3/src/stall.rs"]
mod stall;

use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicPtr, Ordering};

use embassy_executor::Spawner;
use kvm_proto::link::PROTOCOL_VERSION;
use kvm_proto::link::bt::{BtMsg, Chip, ROLE, hello_flags};

pub const FW_VERSION: u32 = {
    let v = kvm_proto::FIRMWARE_VERSION;
    kvm_proto::version_u32(v.0, v.1, v.2)
};

const HELLO_FLAGS: u8 = Chip::Esp32S31 as u8 | if cfg!(feature = "classic") { hello_flags::CLASSIC } else { 0 };

pub use ble::Resources;

/// The LE stack's tables' place, until the stack has it.
static RESOURCES: AtomicPtr<MaybeUninit<Resources>> = AtomicPtr::new(core::ptr::null_mut());

/// Before [`run`]. The tables are only used in thread mode: any RAM will do.
pub fn use_resources(r: &'static mut MaybeUninit<Resources>) {
    RESOURCES.store(r, Ordering::Release);
}

fn resources() -> &'static mut MaybeUninit<Resources> {
    let r = RESOURCES.swap(core::ptr::null_mut(), Ordering::Acquire);
    // SAFETY: null, or from the `&'static mut` given to `use_resources`; the swap hands it out once.
    unsafe { r.as_mut() }.expect("use_resources comes first")
}

/// What the sound shares with the mix, from [`run`]'s caller: it has the memory for it.
#[cfg(feature = "bt-audio")]
static WIRELESS: embassy_sync::once_lock::OnceLock<&'static kvm_audio::wireless::Wireless> =
    embassy_sync::once_lock::OnceLock::new();

/// What the sound of both sides has that is large.
#[cfg(feature = "bt-audio")]
pub struct SoundMemory {
    classic: classic::sound::Memory,
    #[cfg(feature = "le-audio")]
    le: leaudio::Memory,
    #[cfg(feature = "le-audio")]
    hosts: hostsound::Memory,
}

#[cfg(feature = "bt-audio")]
impl SoundMemory {
    #[allow(clippy::new_without_default)] // for a static's place: nobody makes one elsewhere
    pub const fn new() -> SoundMemory {
        SoundMemory {
            classic: classic::sound::Memory::new(),
            #[cfg(feature = "le-audio")]
            le: leaudio::Memory::new(),
            #[cfg(feature = "le-audio")]
            hosts: hostsound::Memory::new(),
        }
    }
}

/// Before [`run`].
#[cfg(feature = "bt-audio")]
pub fn use_sound(w: &'static kvm_audio::wireless::Wireless, memory: &'static mut SoundMemory) {
    let _ = WIRELESS.init(w);
    classic::sound::use_memory(&mut memory.classic);
    #[cfg(feature = "le-audio")]
    leaudio::use_memory(&mut memory.le);
    #[cfg(feature = "le-audio")]
    hostsound::use_memory(&mut memory.hosts);
}

#[cfg(feature = "bt-audio")]
fn wireless() -> &'static kvm_audio::wireless::Wireless {
    WIRELESS.try_get().expect("use_wireless comes first")
}

/// The controller, the hosts and the devices, on the executor of `spawner`. The flash is up ([`flash::init`]), and the
/// heap has room for the controller.
///
/// The bonds are read here, and the rest is a task of its own: its frame is large, and reading takes a flash sector's
/// room on top.
#[embassy_executor::task]
pub async fn run(spawner: Spawner, bt: esp_hal::peripherals::BT<'static>) {
    log::stack_lines();
    let bonds = bonds::Bonds::load(flash::FlashStorage::new());
    let devices = bonds::DeviceBonds::load(flash::FlashStorage::new());
    link::send(&BtMsg::Hello { proto: PROTOCOL_VERSION, fw_version: FW_VERSION, role: ROLE, flags: HELLO_FLAGS });
    spawner.spawn(stack(spawner, bt, bonds, devices).expect("Bluetooth task"));
}

#[embassy_executor::task]
async fn stack(
    spawner: Spawner,
    bt: esp_hal::peripherals::BT<'static>,
    bonds: bonds::Bonds,
    devices: bonds::DeviceBonds,
) {
    ble::run(spawner, bt, bonds, devices).await
}
