//! OpenDynKVM firmware on the ESP32-S31, an experimental port: one chip does what the RP2354B and the Bluetooth module
//! do (software.md §4.15).
//!
//! - Core 0 runs everything that talks to the engine, as on the RP2354B.
//! - Core 1 runs the two AT32F405 links on an interrupt executor, and below them the Bluetooth side ([`kvm_s31_bt`]):
//!   pairing's arithmetic must not hold a link up.
//!
//! Here: the chip's pins and peripherals. What the boards share is in `firmware/common`,
//! with [`chip`] between the two.
#![no_std]
#![no_main]

extern crate alloc;

mod chip;
#[path = "../../esp32c3/src/lastpanic.rs"]
mod lastpanic;
mod module;
mod usbh;

// The firmware all boards share (`firmware/common`).
#[path = "../../common/src/at32isp.rs"]
mod at32isp;
#[path = "../../common/src/audio.rs"]
mod audio;
#[allow(dead_code, reason = "the RP2354B's boards")]
#[path = "../../common/src/board.rs"]
mod board;
#[allow(dead_code, reason = "the RP2354B's boards")]
#[path = "../../common/src/bt.rs"]
mod bt;
#[path = "../../common/src/diag.rs"]
mod diag;
#[path = "../../common/src/flash.rs"]
mod flash;
#[path = "../../common/src/host.rs"]
mod host;
#[path = "../../common/src/kvm.rs"]
mod kvm;
#[path = "../../common/src/link.rs"]
mod link;
#[path = "../../common/src/middle.rs"]
mod middle;
#[allow(dead_code, reason = "the RP2354B's boards")]
#[path = "../../common/src/power.rs"]
mod power;
#[path = "../../common/src/selftest.rs"]
mod selftest;
#[path = "../../common/src/start.rs"]
mod start;
#[path = "../../common/src/storage.rs"]
mod storage;
#[path = "../../common/src/system.rs"]
mod system;
#[path = "../../common/src/uartlog.rs"]
mod uartlog;
#[path = "../../common/src/ui.rs"]
mod ui;
#[path = "../../common/src/update.rs"]
mod update;

use defmt::{info, unwrap};
use defmt_rtt as _;
use embassy_executor::Spawner;
use esp_hal::analog::adc::{Adc, AdcConfig, Attenuation};
use esp_hal::clock::CpuClock;
use esp_hal::i2c::master::{Config as I2cConfig, I2c};
use esp_hal::interrupt::Priority;
use esp_hal::peripherals::{DMA_AXI_CH0, DMA_AXI_CH1, GPIO20, GPIO21, GPIO22, GPIO24, GPIO25, GPIO38, SPI2, SPI3};
use esp_hal::psram::{Psram, PsramConfig};
use esp_hal::rmt::{Rmt, RmtConfig, TxConfig};
use esp_hal::spi::master::Spi;
use esp_hal::system::Stack;
use esp_hal::time::Rate;
use esp_hal::timer::timg::TimerGroup;
use esp_hal::tsens::{self, TemperatureSensor};
use esp_hal::uart::{self, UartTx};
use esp_rtos::embassy::{Executor, InterruptExecutor};
use kvm_proto::ctrl::selftest as st;
use static_cell::StaticCell;

use crate::board::{At32Lines, Board, FrontPort, Kind, Router};
use crate::chip::{Flex, Input, Level, Output, Pull};

const VERSION: (u8, u8, u8) = kvm_proto::FIRMWARE_VERSION;
pub const FW_VERSION: u32 = kvm_proto::version_u32(VERSION.0, VERSION.1, VERSION.2);
const HW: (u8, u8, u8) = kvm_proto::HARDWARE_VERSION_2;

/// Which firmware and board this image is: `odkvmctl update` refuses an image for another board.
#[used]
static FW_ID: kvm_proto::rpimage::FwId = kvm_proto::rpimage::FwId::new(FW_VERSION, HW.0);

esp_bootloader_esp_idf::esp_app_desc!();

/// The heap: the Bluetooth controller's own memory (esp-radio allocates it, for ten LE activities and four Classic links
/// at once; Classic takes some 26 KB of it: its pool, its buffers, the larger task stack), an LE device's connection
/// while it lasts, and the USB host's transfers. Half of it is in the RAM the bootloader is done with, so that core 0's
/// stack gets what is left of the main RAM.
const HEAP_RECLAIMED: usize = 64 * 1024;
const HEAP_MAIN: usize = 64 * 1024;
/// Core 1's thread mode: the Bluetooth stack, whose start takes 29 KB, and above it the links' interrupts (1.4 KB, both
/// by `-Zemit-stack-sizes`).
const CORE1_STACK_LEN: usize = 40 * 1024;

static CORE1_STACK: StaticCell<Stack<CORE1_STACK_LEN>> = StaticCell::new();
static CORE1_EXECUTOR: StaticCell<Executor> = StaticCell::new();
static LINK_EXECUTOR: StaticCell<InterruptExecutor<2>> = StaticCell::new();
/// The sound output's: it has a packet to send every millisecond, whatever the other tasks are at.
static AUDIO_EXECUTOR: StaticCell<InterruptExecutor<1>> = StaticCell::new();

static RMT: StaticCell<Rmt<'static, esp_hal::Async>> = StaticCell::new();

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    lastpanic::keep(info);
    esp_hal::system::software_reset()
}

/// Hex of the last four bytes of the chip's MAC address.
fn serial() -> [u8; 8] {
    let mac = esp_hal::efuse::base_mac_address();
    let mut s = [b'0'; 8];
    for (c, b) in s.as_chunks_mut::<2>().0.iter_mut().zip(&mac.as_bytes()[2..]) {
        c[0] = b"0123456789ABCDEF"[(b >> 4) as usize];
        c[1] = b"0123456789ABCDEF"[(b & 0xF) as usize];
    }
    s
}

/// An AT32F405's SPI at the link's clock, with its own DMA buffers. Set up on the core that uses it, where its
/// interrupt then comes.
macro_rules! link_spi {
    ($spi:expr, $dma:expr, $pins:expr) => {{
        let buffers = (esp_hal::dma_rx_buffer!(1024), esp_hal::dma_tx_buffer!(1024));
        let spi = unwrap!(Spi::new($spi, chip::spi_config(link::SPI_HZ)).ok(), "SPI")
            .with_sck($pins.0)
            .with_mosi($pins.1)
            .with_miso($pins.2)
            .with_dma($dma)
            .with_buffers(unwrap!(buffers.0.ok()), unwrap!(buffers.1.ok()))
            .into_async();
        chip::Spi(spi)
    }};
}

#[embassy_executor::task(pool_size = 2)]
async fn at32_link(
    k: usize,
    spi: chip::Spi,
    cs: Output<'static>,
    irq: Input<'static>,
    lines: At32Lines,
    seed: u8,
) -> ! {
    link::run(k, spi, cs, irq, lines, seed).await
}

/// Core 1's interrupt executor: the two links. Its drivers are made here, on their core.
struct Links {
    spi1: SPI3<'static>,
    dma1: DMA_AXI_CH0<'static>,
    pins1: (GPIO24<'static>, GPIO25<'static>, GPIO38<'static>),
    end1: (Output<'static>, Input<'static>, At32Lines),
    spi2: SPI2<'static>,
    dma2: DMA_AXI_CH1<'static>,
    pins2: (GPIO20<'static>, GPIO21<'static>, GPIO22<'static>),
    end2: (Output<'static>, Input<'static>, At32Lines),
    seed: u32,
}

#[embassy_executor::task]
async fn start_links(l: Links) {
    // SAFETY: an embassy executor runs this task.
    let spawner = unsafe { Spawner::for_current_executor().await };
    let spi1 = link_spi!(l.spi1, l.dma1, l.pins1);
    let spi2 = link_spi!(l.spi2, l.dma2, l.pins2);
    let ((cs1, irq1, at1), (cs2, irq2, at2)) = (l.end1, l.end2);
    spawner.spawn(unwrap!(at32_link(0, spi1, cs1, irq1, at1, l.seed as u8)));
    spawner.spawn(unwrap!(at32_link(1, spi2, cs2, irq2, at2, (l.seed >> 8) as u8)));
}

/// The heap's use once Bluetooth is up, into the log.
#[embassy_executor::task]
async fn heap_report() {
    embassy_time::Timer::after_secs(10).await;
    uartlog::uart_log!("heap: {} bytes used, {} free", esp_alloc::HEAP.used(), esp_alloc::HEAP.free());
}

#[esp_rtos::main]
async fn main(spawner: Spawner) {
    let p = esp_hal::init(esp_hal::Config::default().with_cpu_clock(CpuClock::max()));
    esp_alloc::heap_allocator!(#[esp_hal::ram(reclaimed)] size: HEAP_RECLAIMED);
    esp_alloc::heap_allocator!(size: HEAP_MAIN);
    let psram = Psram::new(p.PSRAM, PsramConfig::default());
    chip::use_psram(&psram);
    esp_rtos::start(TimerGroup::new(p.TIMG0).timer0);
    info!("OpenDynKVM ESP32-S31 firmware {=u32:#x}", FW_VERSION);

    let uart_config = uart::Config::default().with_baudrate(uartlog::BAUD);
    let console = unwrap!(UartTx::new(p.UART0, uart_config).ok()).with_tx(p.GPIO58).into_async();
    spawner.spawn(unwrap!(uartlog::run(chip::ConsoleTx(console))));
    let last_panic = lastpanic::take();
    if let Some(text) = &last_panic {
        uartlog::uart_log!("panic in the last run: {}", text);
    }
    kvm_s31_bt::flash::init(p.FLASH);
    chip::slots::trial(TimerGroup::new(p.TIMG1).wdt);

    // The middle ports' TUSB320s, 4.7 kOhm on the board.
    let i2c = unwrap!(I2c::new(p.I2C0, I2cConfig::default().with_frequency(Rate::from_khz(100))).ok());
    let mut bus = chip::I2cBus(i2c.with_sda(p.GPIO7).with_scl(p.GPIO6).into_async());
    let found = middle::probe(&mut bus).await;
    let kind = Kind::Rear4 { hw: HW, pc3: found[0], pc4: found[1] };
    start::banner(kind);
    board::SELFTEST.store(kind.selftest() & !st::RUNNING, core::sync::atomic::Ordering::Relaxed);

    // Without its middle ports the board is used as a degraded 0.21.0 is: the muxes automatic, PC4 on the recovery
    // port.
    let (pmux, pc4_sel) = if kind.degraded() {
        (None, None)
    } else {
        let pmux = [Flex::new(p.GPIO4), Flex::new(p.GPIO3), Flex::new(p.GPIO0)];
        (Some(pmux), Some(Output::new(p.GPIO35, Level::High)))
    };
    let hub0_rst = Output::new(p.GPIO56, Level::High);
    let hub0_vbus = Output::new(p.GPIO57, Level::High);
    // As the straps hold them at power-up (`FrontPort::route`): on Hub-0, VBUS off. In `Port` order.
    let ports = [
        FrontPort {
            router: Some(Router { sel0: Output::new(p.GPIO8, Level::Low), sel1: Output::new(p.GPIO9, Level::High) }),
            en: Output::new(p.GPIO10, Level::Low),
        },
        FrontPort {
            router: Some(Router { sel0: Output::new(p.GPIO12, Level::Low), sel1: Output::new(p.GPIO13, Level::High) }),
            en: Output::new(p.GPIO14, Level::Low),
        },
        FrontPort { router: None, en: Output::new(p.GPIO54, Level::Low) },
        FrontPort {
            router: Some(Router { sel0: Output::new(p.GPIO44, Level::Low), sel1: Output::new(p.GPIO45, Level::High) }),
            en: Output::new(p.GPIO46, Level::Low),
        },
    ];
    let board = Board::new(kind, ports, hub0_rst, hub0_vbus, None, pmux);
    let key = Input::new(p.GPIO51, Pull::Up);
    let store = start::engine(board, serial(), false, &key).await;
    if let Some(text) = &last_panic {
        kvm::with(|e| e.bt_log(text, 0));
    }

    // Core 1.
    let at1 = At32Lines::new(Flex::new(p.GPIO17), Output::new(p.GPIO18, Level::Low), Flex::new(p.GPIO49), None);
    let at2 = At32Lines::new(Flex::new(p.GPIO19), Output::new(p.GPIO48, Level::Low), Flex::new(p.GPIO2), pc4_sel);
    let links = Links {
        spi1: p.SPI3,
        dma1: p.DMA_AXI_CH0,
        pins1: (p.GPIO24, p.GPIO25, p.GPIO38),
        end1: (Output::new(p.GPIO39, Level::High), Input::new(p.GPIO16, Pull::Down), at1),
        spi2: p.SPI2,
        dma2: p.DMA_AXI_CH1,
        pins2: (p.GPIO20, p.GPIO21, p.GPIO22),
        end2: (Output::new(p.GPIO23, Level::High), Input::new(p.GPIO40, Pull::Down), at2),
        seed: esp_hal::rng::Rng::new().random(),
    };
    let (interrupt, radio) = (p.FROM_CPU_INTR2, p.BT);
    module::start(spawner);
    spawner.spawn(unwrap!(heap_report()));
    esp_rtos::start_second_core(p.CPU_CTRL, CORE1_STACK.init(Stack::new()), move || {
        let executor = LINK_EXECUTOR.init(InterruptExecutor::new(interrupt));
        executor.start(Priority::Priority3).spawn(unwrap!(start_links(links)));
        CORE1_EXECUTOR.init(Executor::new()).run(|s| s.spawn(unwrap!(kvm_s31_bt::run(s, radio))));
    });

    // Core 0.
    let audio_executor = AUDIO_EXECUTOR.init(InterruptExecutor::new(p.FROM_CPU_INTR1));
    audio_executor.start(Priority::Priority2).spawn(unwrap!(audio::run()));

    let rmt = RMT.init(unwrap!(Rmt::new(p.RMT, RmtConfig::default()).ok()).into_async());
    let led_config = TxConfig::default().with_tick_rate(chip::LED_TICKS);
    let leds = chip::Leds(unwrap!(rmt.async_tx_channel(p.RMT_CH0, led_config).ok()).with_pin(p.GPIO50));
    let mut adc_config = AdcConfig::new();
    let vsns = adc_config.enable_pin(p.GPIO43, Attenuation::_0dB);
    let adc = chip::Readings {
        adc: unwrap!(Adc::new(p.ADC1, adc_config).ok()).into_async(),
        vsns,
        temp: TemperatureSensor::new(p.TSENS, tsens::Config::default()).ok(),
    };
    start::tasks(
        spawner,
        start::Parts {
            kind,
            store,
            usb: usbh::Host::new(p.USB_HS),
            key,
            leds,
            power: power::Inputs { adc, sense: power::Sense::Rear4 { st_m: Input::new(p.GPIO5, Pull::None) } },
            middle: Some((bus, Input::new(p.GPIO1, Pull::Up), found)),
            faults: [Flex::new(p.GPIO11), Flex::new(p.GPIO15), Flex::new(p.GPIO55), Flex::new(p.GPIO47)],
        },
    );
}
