//! What the shared firmware (`firmware/common/src`) needs of the chip, on the RP2354B. The ESP32-S31 has a module with
//! the same names (`firmware/esp32s31/src/chip`): a difference between the chips belongs here, not into the shared
//! modules.

pub mod diag;
pub mod flash;
pub mod slots;

use core::mem::MaybeUninit;
use core::pin::Pin;
use core::task::{Context, Poll};

use defmt::Format;
use embassy_futures::yield_now;
use embassy_rp::adc::{Adc, Async as AdcAsync, Channel};
use embassy_rp::i2c::I2c;
use embassy_rp::pac;
use embassy_rp::peripherals::{I2C0, PIO0, SPI0, SPI1};
use embassy_rp::pio_programs::ws2812::{Grb, PioWs2812};
use embassy_rp::spi::{self, Spi};
use embassy_rp::uart::UartTx;
use embassy_time::Instant;
use kvm_core::Engine;
use kvm_core::leds::COUNT;
use kvm_proto::ctrl::PORTS;
use kvm_proto::link::FRAME_LEN;
use static_cell::ConstStaticCell;

use crate::host::{PROBE_BUFFER, ProbeBuffers};
use crate::link::LinkSpi;

pub use embassy_rp::gpio::{Flex, Input, Level, Output, Pull};
/// For what only core 0's tasks touch: no lock, but a panic from anywhere else.
pub use embassy_sync::blocking_mutex::raw::ThreadModeRawMutex as CoreRawMutex;

/// The chip's name in the logs.
pub const NAME: &str = "RP2354B";

/// The PCs' sound on its way to the mix.
pub fn sound_rings() -> &'static crate::audio::Rings {
    static RINGS: crate::audio::Rings = [const { kvm_audio::ring::Ring::new() }; kvm_proto::ctrl::PCS];
    &RINGS
}

/// Bluetooth's sound: only the ESP32-S31 port has it.
pub const fn wireless() -> Option<&'static kvm_audio::wireless::Wireless> {
    None
}

/// The LEDs' chain (`write(&[RGB8; COUNT])`).
pub type Leds = PioWs2812<'static, PIO0, 0, COUNT, Grb>;
/// `DBG_TX` (`write(&[u8])`).
pub type ConsoleTx = UartTx<'static, embassy_rp::uart::Async>;

/// The SPI controllers of the links, for [`frame`].
pub trait LinkInstance: spi::Instance {
    const REGS: pac::spi::Spi;
}

impl LinkInstance for SPI0 {
    const REGS: pac::spi::Spi = pac::SPI0;
}

impl LinkInstance for SPI1 {
    const REGS: pac::spi::Spi = pac::SPI1;
}

/// One frame each way, 23 µs, by core 1 itself, which has only the links to run. By DMA it took two interrupts and as
/// many wakes, whose code comes from flash: some 300 µs from one frame to the next, and longer while the mouse moved,
/// where one PC's sound needs three frames a millisecond (2026-12-30).
#[unsafe(link_section = ".data.ram_func")]
#[inline(never)]
fn frame(p: pac::spi::Spi, rx: &mut [u8; FRAME_LEN], tx: &[u8; FRAME_LEN]) {
    /// Bytes the receive FIFO holds.
    const FIFO: usize = 8;
    let (mut sent, mut got) = (0, 0);
    while got < FRAME_LEN {
        let sr = p.sr().read();
        if sr.rne() {
            rx[got] = p.dr().read().data() as u8;
            got += 1;
        }
        if sent < FRAME_LEN && sent - got < FIFO && sr.tnf() {
            p.dr().write(|w| w.set_data(tx[sent] as u16));
            sent += 1;
        }
    }
}

/// About 1 µs from the chip select to the clock, and back: the AT32F405 drives its line, and its DMA stores the last
/// byte.
const SELECT_CYCLES: u32 = 150;

/// A future whose code runs from RAM, as far as the compiler puts it into this `poll`: the links' loop.
pub struct Hot<F>(F);

pub fn hot<F: Future>(f: F) -> Hot<F> {
    Hot(f)
}

impl<F: Future> Future for Hot<F> {
    type Output = F::Output;

    #[unsafe(link_section = ".data.ram_func")]
    #[inline(never)]
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<F::Output> {
        // SAFETY: the future inside is pinned with this one, and never moved out.
        unsafe { self.map_unchecked_mut(|s| &mut s.0) }.poll(cx)
    }
}

/// Until `at`, a few µs off: the other link gets its turn, and what is left of the time passes here.
pub async fn link_gap(at: Instant) {
    yield_now().await;
    while Instant::now() < at {}
}

impl<T: LinkInstance> LinkSpi for Spi<'static, T, spi::Async> {
    async fn exchange(&mut self, cs: &mut Output<'static>, rx: &mut [u8; FRAME_LEN], tx: &[u8; FRAME_LEN]) -> bool {
        cs.set_low();
        cortex_m::asm::delay(SELECT_CYCLES);
        frame(T::REGS, rx, tx);
        cortex_m::asm::delay(SELECT_CYCLES);
        cs.set_high();
        true
    }

    async fn transfer(&mut self, rx: &mut [u8], tx: &[u8]) -> bool {
        Spi::transfer(self, rx, tx).await.is_ok()
    }

    fn set_frequency(&mut self, hz: u32) {
        Spi::set_frequency(self, hz);
    }
}

/// The CC controllers' bus.
pub struct I2cBus(pub I2c<'static, I2C0, embassy_rp::i2c::Async>);

impl I2cBus {
    pub async fn read(&mut self, addr: u8, reg: u8, buf: &mut [u8]) -> bool {
        self.0.write_read_async(addr, [reg], buf).await.is_ok()
    }

    pub async fn write(&mut self, addr: u8, reg: u8, v: u8) -> bool {
        self.0.write_async(addr, [reg, v]).await.is_ok()
    }
}

/// The analog readings.
pub struct Readings {
    pub adc: Adc<'static, AdcAsync>,
    pub vsns: Channel<'static>,
    /// The die's temperature sensor.
    pub temp: Channel<'static>,
    /// The PWR port's CC1 and CC2 (0.12.0).
    pub cc: Option<[Channel<'static>; 2]>,
}

fn mv(raw: u16) -> u32 {
    raw as u32 * 3300 / 4095
}

/// The temperature sensor's reading in tenths of a °C: 0.706 V at 27 °C, falling 1.721 mV/°C (datasheet §12.4.6).
fn temp_dc(raw: u16) -> i16 {
    let tenth_mv = raw as i32 * 33_000 / 4095;
    (270 - (tenth_mv - 7_060) * 1_000 / 1_721) as i16
}

impl Readings {
    /// VSNS at the pin, in mV.
    pub async fn vsns_mv(&mut self) -> u32 {
        self.adc.read(&mut self.vsns).await.map_or(0, mv)
    }

    /// The die's temperature in tenths of a °C.
    pub async fn temp_dc(&mut self) -> Option<i16> {
        self.adc.read(&mut self.temp).await.ok().map(temp_dc)
    }

    /// The PWR port's CC, the higher of CC1 and CC2, in mV (0 on a board without that port).
    pub async fn cc_mv(&mut self) -> u16 {
        let Some([cc1, cc2]) = &mut self.cc else { return 0 };
        let cc1 = self.adc.read(cc1).await.map_or(0, mv);
        let cc2 = self.adc.read(cc2).await.map_or(0, mv);
        cc1.max(cc2) as u16
    }
}

/// The engine's memory; called once.
pub fn engine_memory() -> &'static mut MaybeUninit<Engine> {
    static MEMORY: ConstStaticCell<MaybeUninit<Engine>> = ConstStaticCell::new(MaybeUninit::uninit());
    MEMORY.take()
}

/// The port manager's buffers.
pub fn probe_buffers() -> &'static ProbeBuffers {
    static BUFFERS: ProbeBuffers = [const { PROBE_BUFFER }; PORTS];
    &BUFFERS
}

pub fn restart() -> ! {
    cortex_m::peripheral::SCB::sys_reset()
}

/// Into the boot ROM's UF2 bootloader; its drive appears on the recovery port, which the board's switches lead to by
/// now (`Board::usb_to_recovery`). `rear4`: a 0.21.0 board (or 1.0.0), whose PC4_SEL has to go low too. It belongs to
/// the link loop on core 1 (`At32Lines`): its SIO bit is cleared directly, as nothing runs after this.
pub fn restart_to_bootloader(rear4: bool) {
    // RP2350 ROM reboot (datasheet §5.4.8.24): REBOOT_TYPE_BOOTSEL, both interfaces enabled.
    const REBOOT_TYPE_BOOTSEL: u32 = 0x0002;
    if rear4 {
        embassy_rp::pac::SIO.gpio_out(0).value_clr().write_value(1 << 1);
    }
    embassy_rp::rom_data::reboot(REBOOT_TYPE_BOOTSEL, 10, 0, 0);
}

/// What `kvm::lag_watch` adds to its lines about a slow core 0.
#[derive(Clone, Copy, Format)]
pub struct Perf {
    hits: u32,
    acc: u32,
}

impl Perf {
    /// The counts since the last call.
    pub fn take() -> Perf {
        let c = embassy_rp::pac::XIP_CTRL;
        let p = Perf { hits: c.ctr_hit().read(), acc: c.ctr_acc().read() };
        c.ctr_hit().write_value(0);
        c.ctr_acc().write_value(0);
        p
    }

    /// Code runs from flash through the XIP cache (16 KB, both cores): its hit rate since the last call, and how the
    /// QMI reads flash (window 0: timing, read format, read command; RP2350 datasheet §12.14).
    pub fn lines(&self, mut line: impl FnMut(core::fmt::Arguments)) {
        let (hits, acc) = (self.hits as u64, self.acc.max(1) as u64);
        line(format_args!("XIP {} reads, {}.{:02}% hits", self.acc, hits * 100 / acc, hits * 10000 / acc % 100));
        let m = embassy_rp::pac::QMI.mem(0);
        line(format_args!(
            "QMI timing {:08x} rfmt {:08x} rcmd {:08x}",
            m.timing().read().0,
            m.rfmt().read().0,
            m.rcmd().read().0
        ));
    }
}
