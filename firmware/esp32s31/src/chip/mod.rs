//! What the shared firmware (`firmware/common/src`) needs of the chip, on the ESP32-S31. The RP2354B has a module with
//! the same names (`firmware/rp2354/src/chip`): a difference between the chips belongs here, not into the shared
//! modules.

pub mod diag;
pub mod flash;
mod gpio;
pub mod slots;

use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicPtr, Ordering};

use defmt::Format;
use embassy_sync::blocking_mutex::raw::RawMutex;
use esp_hal::Async;
use esp_hal::analog::adc::{Adc, AdcPin};
use esp_hal::gpio::Level as PinLevel;
use esp_hal::i2c::master::I2c;
use esp_hal::peripherals::{ADC1, GPIO43};
use esp_hal::rmt::{PulseCode, TxChannel};
use esp_hal::spi::master::{Config as SpiConfig, SpiDma};
use esp_hal::system::Cpu;
use esp_hal::time::Rate;
use esp_hal::tsens::TemperatureSensor;
use esp_hal::uart::UartTx;
use kvm_audio::wireless::Wireless;
use kvm_core::Engine;
use kvm_core::leds::COUNT;
use kvm_proto::ctrl::PORTS;
use smart_leds::RGB8;

use crate::audio::Rings;
use crate::host::{PROBE_BUFFER, ProbeBuffers};
use crate::link::LinkSpi;

pub use gpio::{Flex, Input, Level, Output, Pull};

/// The chip's name in the logs.
pub const NAME: &str = "ESP32-S31";

/// For what only core 0's tasks touch: no lock, but a panic from anywhere else.
pub struct CoreRawMutex;

// SAFETY: only core 0's thread mode gets in, which can't interrupt itself: its executor is the one thread that calls.
unsafe impl RawMutex for CoreRawMutex {
    const INIT: Self = CoreRawMutex;

    fn lock<R>(&self, f: impl FnOnce() -> R) -> R {
        assert!(
            Cpu::current() == Cpu::ProCpu && esp_hal::interrupt::RunLevel::current().is_thread(),
            "only for core 0's tasks"
        );
        f()
    }
}

/// `DBG_TX` (`write(&[u8])`).
pub struct ConsoleTx(pub UartTx<'static, Async>);

impl ConsoleTx {
    pub async fn write(&mut self, mut data: &[u8]) -> bool {
        while !data.is_empty() {
            let Ok(n) = self.0.write_async(data).await else { return false };
            data = &data[n..];
        }
        true
    }
}

/// The LEDs' chain (`write(&[RGB8; COUNT])`): WS2812, 800 kHz, green first, by the RMT at [`LED_TICKS`].
pub struct Leds(pub TxChannel<'static, Async>);

pub const LED_TICKS: Rate = Rate::from_mhz(20);
/// In ticks of 50 ns: a 0 is 0.4 µs high and 0.85 µs low, a 1 the other way around.
const SHORT: u16 = 8;
const LONG: u16 = 17;

impl Leds {
    pub async fn write(&mut self, colors: &[RGB8; COUNT]) {
        let zero = PulseCode::new(PinLevel::High, SHORT, PinLevel::Low, LONG);
        let one = PulseCode::new(PinLevel::High, LONG, PinLevel::Low, SHORT);
        let mut codes = [PulseCode::end_marker(); COUNT * 24 + 1];
        for (codes, c) in codes.as_chunks_mut::<24>().0.iter_mut().zip(colors) {
            let grb = u32::from_be_bytes([0, c.g, c.r, c.b]);
            for (i, code) in codes.iter_mut().enumerate() {
                *code = if grb >> (23 - i) & 1 != 0 { one } else { zero };
            }
        }
        let _ = self.0.transmit_async(&codes).await;
        // The LEDs take the colours over when the line rests.
        embassy_time::Timer::after_micros(60).await;
    }
}

/// An AT32F405's SPI, by DMA.
pub struct Spi(pub SpiDma<'static, Async>);

pub fn spi_config(hz: u32) -> SpiConfig {
    SpiConfig::default().with_frequency(Rate::from_hz(hz)).with_mode(esp_hal::spi::Mode::_0)
}

/// The links' loop as it is: only the RP2354B needs it in RAM.
pub fn hot<F: Future>(f: F) -> F {
    f
}

/// Until `at`, the time between two frames of a link.
pub async fn link_gap(at: embassy_time::Instant) {
    embassy_time::Timer::at(at).await;
}

impl LinkSpi for Spi {
    async fn transfer(&mut self, rx: &mut [u8], tx: &[u8]) -> bool {
        self.0.transfer_async(rx, tx).await.is_ok()
    }

    fn set_frequency(&mut self, hz: u32) {
        let _ = self.0.apply_config(&spi_config(hz));
    }
}

/// The CC controllers' bus.
pub struct I2cBus(pub I2c<'static, Async>);

impl I2cBus {
    pub async fn read(&mut self, addr: u8, reg: u8, buf: &mut [u8]) -> bool {
        self.0.write_read_async(addr, &[reg], buf).await.is_ok()
    }

    pub async fn write(&mut self, addr: u8, reg: u8, v: u8) -> bool {
        self.0.write_async(addr, &[reg, v]).await.is_ok()
    }
}

/// The analog readings.
pub struct Readings {
    pub adc: Adc<'static, ADC1<'static>, Async>,
    pub vsns: AdcPin<GPIO43<'static>, ADC1<'static>>,
    pub temp: Option<TemperatureSensor<'static>>,
}

impl Readings {
    /// VSNS at the pin, in mV. The ADC is differential: 2198 is 0 V and 4393 is 3.3 V, before any calibration.
    pub async fn vsns_mv(&mut self) -> u32 {
        const ZERO: u32 = 2198;
        const FULL: u32 = 4393;
        let raw = self.adc.read_oneshot(&mut self.vsns).await.map_or(0, u32::from);
        raw.saturating_sub(ZERO) * 3300 / (FULL - ZERO)
    }

    /// The die's temperature in tenths of a °C.
    pub async fn temp_dc(&mut self) -> Option<i16> {
        let t = self.temp.as_mut()?.get_temperature();
        Some((t.to_celsius().unwrap_or_else(|| t.to_uncalibrated_celsius()) * 10.0) as i16)
    }

    /// The PWR port's CC: no such port on this board.
    pub async fn cc_mv(&mut self) -> u16 {
        0
    }
}

/// What is in the PSRAM: the large things the internal RAM has no room for next to the Bluetooth controller's memory.
/// No peripheral may use it: it is behind the cache, which both cores share. A flash write stops both cores with their
/// interrupts off, so an interrupt may.
struct External {
    engine: MaybeUninit<Engine>,
    probe_buffers: ProbeBuffers,
    sound_rings: Rings,
    bluetooth: MaybeUninit<kvm_s31_bt::Resources>,
    #[cfg(feature = "bt-audio")]
    wireless: Wireless,
    #[cfg(feature = "bt-audio")]
    bluetooth_sound: kvm_s31_bt::SoundMemory,
}

/// The engine's memory, null until [`use_psram`] and once it is handed out; and the buffers.
static ENGINE: AtomicPtr<MaybeUninit<Engine>> = AtomicPtr::new(core::ptr::null_mut());
static PROBE_BUFFERS: AtomicPtr<ProbeBuffers> = AtomicPtr::new(core::ptr::null_mut());

static SOUND_RINGS: AtomicPtr<Rings> = AtomicPtr::new(core::ptr::null_mut());

/// The PCs' sound on its way to the mix.
pub fn sound_rings() -> &'static Rings {
    // SAFETY: null, or laid out and zeroed (which is empty) by `use_psram`; only ever shared.
    unsafe { SOUND_RINGS.load(Ordering::Acquire).as_ref() }.expect("no PSRAM yet")
}

#[cfg(feature = "bt-audio")]
static WIRELESS: AtomicPtr<Wireless> = AtomicPtr::new(core::ptr::null_mut());

/// What the mix shares with Bluetooth's sound; none without that.
pub fn wireless() -> Option<&'static Wireless> {
    #[cfg(feature = "bt-audio")]
    // SAFETY: null, or laid out and zeroed (which is a new one) by `use_psram`; only ever shared.
    return unsafe { WIRELESS.load(Ordering::Acquire).as_ref() };
    #[cfg(not(feature = "bt-audio"))]
    None
}

/// Lays [`External`] out in the PSRAM. Before the first use of the engine and the USB host.
pub fn use_psram(psram: &esp_hal::psram::Psram) {
    let (start, len) = psram.raw_parts();
    let aligned = start.wrapping_add(start.align_offset(align_of::<External>()));
    let room = len.saturating_sub(aligned as usize - start as usize);
    assert!(!start.is_null() && room >= size_of::<External>(), "no PSRAM");
    let at = aligned.cast::<External>();
    // SAFETY: mapped PSRAM that nothing else uses, aligned and long enough. The buffers are filled one by one, and the
    // engine by who gets it.
    let (engine, buffers) = unsafe { (&raw mut (*at).engine, &raw mut (*at).probe_buffers) };
    for i in 0..PORTS {
        // SAFETY: as above; element `i` of the array.
        unsafe { (&raw mut (*buffers)[i]).write(PROBE_BUFFER) };
    }
    // SAFETY: as above; the one reference to it, and nothing in it is read before it is written.
    kvm_s31_bt::use_resources(unsafe { &mut (*at).bluetooth });
    #[cfg(feature = "bt-audio")]
    {
        // SAFETY: as above.
        let wireless = unsafe { &raw mut (*at).wireless };
        // SAFETY: as above; all zeros is `Wireless::new()`.
        unsafe { wireless.write_bytes(0, 1) };
        WIRELESS.store(wireless, Ordering::Release);
        // SAFETY: as above.
        let memory = unsafe { &raw mut (*at).bluetooth_sound };
        // SAFETY: as above; written, and then this one reference to it.
        let memory = unsafe {
            memory.write(kvm_s31_bt::SoundMemory::new());
            &mut *memory
        };
        // SAFETY: only ever shared.
        kvm_s31_bt::use_sound(unsafe { &*wireless }, memory);
    }
    // SAFETY: as above.
    let rings = unsafe { &raw mut (*at).sound_rings };
    // SAFETY: as above; all zeros is an empty ring.
    unsafe { rings.write_bytes(0, 1) };
    SOUND_RINGS.store(rings, Ordering::Release);
    PROBE_BUFFERS.store(buffers, Ordering::Release);
    ENGINE.store(engine, Ordering::Release);
}

/// The engine's memory; called once.
pub fn engine_memory() -> &'static mut MaybeUninit<Engine> {
    let at = ENGINE.swap(core::ptr::null_mut(), Ordering::Acquire);
    assert!(!at.is_null(), "the engine's memory is handed out once");
    // SAFETY: laid out by `use_psram`; handed out once.
    unsafe { &mut *at }
}

/// The port manager's buffers.
pub fn probe_buffers() -> &'static ProbeBuffers {
    let at = PROBE_BUFFERS.load(Ordering::Acquire);
    assert!(!at.is_null(), "no PSRAM yet");
    // SAFETY: laid out and filled by `use_psram`; only ever shared.
    unsafe { &*at }
}

pub fn restart() -> ! {
    esp_hal::system::software_reset()
}

/// Into the ROM's download mode, which talks over the chip's USB Serial/JTAG port: PC4, once PC4_SEL (GPIO35) is low.
/// It belongs to the link loop on core 1 (`At32Lines`): its bit is cleared directly, as nothing runs after this.
pub fn restart_to_bootloader(_rear4: bool) {
    // GPIO35 is bit 3 of the second bank.
    esp_hal::peripherals::GPIO::regs().out1_w1tc().write(|w| unsafe { w.bits(1 << (35 - 32)) });
    esp_hal::peripherals::LP_SYS::regs().sys_ctrl().modify(|_, w| w.force_download_boot().set_bit());
    esp_hal::system::software_reset()
}

/// What `kvm::lag_watch` adds to its lines about a slow core 0: nothing on this chip.
#[derive(Clone, Copy, Format)]
pub struct Perf;

impl Perf {
    pub fn take() -> Perf {
        Perf
    }

    pub fn lines(&self, _line: impl FnMut(core::fmt::Arguments)) {}
}
