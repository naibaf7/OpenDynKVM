//! OpenDynKVM firmware for the RP2354B (software.md §4): USB host for the front ports, the switching engine, and the
//! SPI links to the two AT32F405s.
//!
//! Core 0 runs everything that talks to the engine; core 1 runs only the two link loops, which have the tightest
//! timing.
//!
//! One image for 0.12.0, 0.21.0 and 1.0.0. Here: the RP2354B's pins and peripherals. What the boards share is in
//! `firmware/common`, with [`chip`] between the two; the ESP32-S31 port runs the same (`firmware/esp32s31`).
#![no_std]
#![no_main]

mod chip;
mod dongle;
mod espisp;
mod modstream;
mod module;
mod straps;
mod usbh;

// The firmware all boards share (`firmware/common`).
#[path = "../../common/src/at32isp.rs"]
mod at32isp;
#[path = "../../common/src/audio.rs"]
mod audio;
#[path = "../../common/src/board.rs"]
mod board;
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
use embassy_executor::{Executor, InterruptExecutor, Spawner};
use embassy_rp::adc::{self, Adc};
use embassy_rp::block::{self, Architecture, Block, Security};
use embassy_rp::flash::Flash;
use embassy_rp::gpio::{Flex, Input, Level, Output, Pull};
use embassy_rp::i2c::{self, I2c};
use embassy_rp::interrupt;
use embassy_rp::interrupt::{InterruptExt, Priority};
use embassy_rp::multicore::{Stack, spawn_core1};
use embassy_rp::peripherals::{I2C0, PIO0, SPI0, SPI1, UART0};
use embassy_rp::pio::{self, Pio};
use embassy_rp::pio_programs::ws2812::{PioWs2812, PioWs2812Program};
use embassy_rp::spi::{self, Spi};
use embassy_rp::uart::{self, BufferedUart, UartTx};
use embassy_rp::{bind_interrupts, dma, pac};
use kvm_proto::ctrl::selftest as st;
use static_cell::StaticCell;
use {defmt_rtt as _, panic_probe as _};

use crate::board::{At32Lines, Board, FrontPort, Kind, Router};

const VERSION: (u8, u8, u8) = kvm_proto::FIRMWARE_VERSION;
pub const FW_VERSION: u32 = kvm_proto::version_u32(VERSION.0, VERSION.1, VERSION.2);
/// The first board the image runs on (`FwId`: `odkvmctl update` checks the major version only).
const HW: (u8, u8, u8) = kvm_proto::HARDWARE_VERSION;

/// Which firmware and board this image is: `odkvmctl update` refuses an image for another board.
#[used]
static FW_ID: kvm_proto::rpimage::FwId = kvm_proto::rpimage::FwId::new(FW_VERSION, HW.0);

/// The boot ROM's image definition (RP2350 datasheet §5.9.3), in place of embassy-rp's (feature `imagedef-none`): a
/// Secure Arm executable with a VERSION item (major, minor << 8 | patch), so `picotool info` and the ROM's A/B choice
/// see the firmware version. The update writer sets the TBYB flag on images that arrive over USB (`update`).
#[unsafe(link_section = ".start_block")]
#[used]
static IMAGE_DEF: Block<3> = Block::new([
    block::item_image_type_exe(Security::Secure, Architecture::Arm),
    block::item_generic_2bs(0, 2, block::ITEM_1BS_VERSION),
    (VERSION.0 as u32) << 16 | (VERSION.1 as u32) << 8 | VERSION.2 as u32,
]);

bind_interrupts!(struct Irqs {
    PIO0_IRQ_0 => pio::InterruptHandler<PIO0>;
    UART0_IRQ => uart::BufferedInterruptHandler<UART0>;
    I2C0_IRQ => i2c::InterruptHandler<I2C0>;
    ADC_IRQ_FIFO => adc::InterruptHandler;
    DMA_IRQ_0 => dma::InterruptHandler<embassy_rp::peripherals::DMA_CH0>,
        dma::InterruptHandler<embassy_rp::peripherals::DMA_CH1>,
        dma::InterruptHandler<embassy_rp::peripherals::DMA_CH2>,
        dma::InterruptHandler<embassy_rp::peripherals::DMA_CH3>,
        dma::InterruptHandler<embassy_rp::peripherals::DMA_CH4>,
        dma::InterruptHandler<embassy_rp::peripherals::DMA_CH5>;
});

#[interrupt]
fn USBCTRL_IRQ() {
    usbh::on_interrupt();
}

/// The sound output's: it has a packet to send every millisecond, whatever the other tasks are at. Below every other
/// interrupt.
///
/// Its tasks are core 0's, but they can be woken on core 1, and a wake pends `SWI_IRQ_0` in the NVIC of the core it
/// runs on. embassy-rp's time driver wakes every timer that is due from whichever core schedules the next one, so core
/// 1's link tasks wake the audio task's timer about one time in a few hundred; that wake was lost, and the sound
/// stopped for good after some 70-110 packets (2026-12-30). Core 1 has the interrupt too and hands it over by the SIO
/// doorbell ([`SIO_IRQ_BELL`]).
static EXECUTOR_AUDIO: InterruptExecutor = InterruptExecutor::new();

#[interrupt]
unsafe fn SWI_IRQ_0() {
    if pac::SIO.cpuid().read() != 0 {
        pac::SIO.doorbell_out_set().write(|w| w.set_doorbell_out_set(1));
        return;
    }
    // SAFETY: only this handler calls it, and only on core 0.
    unsafe { EXECUTOR_AUDIO.on_interrupt() }
}

/// Core 0's: core 1 rang it, with a wake of the audio task ([`EXECUTOR_AUDIO`]).
#[interrupt]
fn SIO_IRQ_BELL() {
    pac::SIO.doorbell_in_clr().write(|w| w.set_doorbell_in_clr(1));
    interrupt::SWI_IRQ_0.pend();
}

/// DVDD comes from the external TLV73311, so the on-chip regulator goes high-impedance (design.md §6). Its
/// low-power mode must never be used: there its output is tied to DVDD.
fn vreg_hiz() {
    const POWMAN_PASSWORD: u32 = 0x5AFE << 16;
    let mut v = pac::POWMAN.vreg().read();
    v.set_hiz(true);
    pac::POWMAN.vreg().write_value(pac::powman::regs::Vreg(POWMAN_PASSWORD | (v.0 & 0xFFFF)));
}

fn serial() -> [u8; 8] {
    // Hex of the low 32 bits of the chip ID.
    let id = embassy_rp::otp::get_chipid().unwrap_or(0) as u32;
    let mut s = [b'0'; 8];
    for (i, c) in s.iter_mut().enumerate() {
        let nibble = (id >> (28 - 4 * i)) & 0xF;
        *c = b"0123456789ABCDEF"[nibble as usize];
    }
    s
}

#[embassy_executor::task]
async fn link1(
    spi: Spi<'static, SPI0, spi::Async>,
    cs: Output<'static>,
    irq: Input<'static>,
    lines: At32Lines,
    seed: u8,
) -> ! {
    link::run(0, spi, cs, irq, lines, seed).await
}

#[embassy_executor::task]
async fn link2(
    spi: Spi<'static, SPI1, spi::Async>,
    cs: Output<'static>,
    irq: Input<'static>,
    lines: At32Lines,
    seed: u8,
) -> ! {
    link::run(1, spi, cs, irq, lines, seed).await
}

static CORE1_STACK: StaticCell<Stack<8192>> = StaticCell::new();
static BT_TX_BUF: StaticCell<[u8; 256]> = StaticCell::new();
static BT_RX_BUF: StaticCell<[u8; 512]> = StaticCell::new();
static EXECUTOR1: StaticCell<Executor> = StaticCell::new();

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let mut p = embassy_rp::init(Default::default());
    vreg_hiz();
    // The Bluetooth module's EN (GPIO9 through 1 kΩ, boards from 0.18.0) released, and its BOOT strap (IO9, on its RXD0:
    // GPIO28) driven high until the UART takes the pin, both before anything else. The pads' reset pull-down (36–113 kΩ)
    // against the module's pull-ups leaves 2.6–3.0 V on them until here: above its 0.75 × VDD, but the module samples IO9
    // at every power-up, usually while this chip is still booting (hardware/tools/gen_schematic.py block 16). On older
    // boards both pins are unconnected, or GPIO28 is the same line without the module.
    let mut esp_en = Flex::new(p.PIN_9);
    esp_en.set_pull(Pull::None);
    esp_en.set_as_input();
    let mut esp_boot = Flex::new(p.PIN_28.reborrow());
    esp_boot.set_high();
    esp_boot.set_as_output();
    chip::diag::note_reset_cause();
    info!("OpenDynKVM RP2354B firmware {=u32:#x}", FW_VERSION);
    // Which board (scratch/4USB_firmware_plan.md §2). Nothing whose meaning differs between the boards is driven
    // before this: until GPIO0 and GPIO1 are set below, a 0.21.0 board's USB switches sit on their pull-downs, the
    // recovery path PC4 <-> RP2354B, as with a blank chip or the boot ROM.
    let mut aux1_fault = Flex::new(p.PIN_10);
    let straps = {
        let mut gpio0 = Flex::new(p.PIN_0.reborrow());
        let mut gpio4 = Flex::new(p.PIN_4.reborrow());
        let mut gpio5 = Flex::new(p.PIN_5.reborrow());
        let mut gpio36 = Flex::new(p.PIN_36.reborrow());
        straps::read(&mut gpio0, &mut gpio4, &mut gpio5, &mut aux1_fault, &mut gpio36).await
    };
    // DBG_TX, a strap until here.
    let mut uart_cfg = uart::Config::default();
    uart_cfg.baudrate = uartlog::BAUD;
    spawner.spawn(unwrap!(uartlog::run(UartTx::new(p.UART1, p.PIN_36, p.DMA_CH5, Irqs, uart_cfg))));
    // S2: the TUSB320s, only behind a 0.21.0 strap (on 0.12.0 GPIO4/5 are unconnected and stay inputs).
    let mut tusb = None;
    let mut found = [false; 2];
    if straps.rear4() {
        let mut cfg = i2c::Config::default();
        cfg.frequency = 100_000;
        // 4.7 kOhm on the board.
        cfg.sda_pullup = false;
        cfg.scl_pullup = false;
        let mut bus = chip::I2cBus(I2c::new_async(p.I2C0, p.PIN_5, p.PIN_4, Irqs, cfg));
        found = middle::probe(&mut bus).await;
        tusb = Some(bus);
    }
    let kind = straps.kind(found[0], found[1]);
    // GPIO0 to Hub-0 now: low on 0.12.0, high on 0.21.0. GPIO1: PWR_ST (an input) on 0.12.0; PC4_SEL high (PC4 to
    // AT32F405 #2) on a 0.21.0 board whose middle ports answered, never driven on a degraded one.
    let svc_sel = Output::new(p.PIN_0, Board::hub0_level(kind));
    start::banner(kind);
    uartlog::uart_log!("straps {:?}", straps);
    let unidentified = if straps.consistent() { 0 } else { st::BOARD };
    board::SELFTEST.store(kind.selftest() | unidentified, core::sync::atomic::Ordering::Relaxed);

    // The pins that differ, per board: the power readings, the mux preferences, PC4_SEL.
    let (cc, sense, pmux, pc4_sel) = match kind {
        Kind::Legacy { .. } => (
            Some([adc::Channel::new_pin(p.PIN_41, Pull::None), adc::Channel::new_pin(p.PIN_42, Pull::None)]),
            power::Sense::Legacy { pwr_st: Input::new(p.PIN_1, Pull::None) },
            None,
            None,
        ),
        Kind::Rear4 { .. } => {
            let sense = power::Sense::Rear4 { st_m: Input::new(p.PIN_42, Pull::None) };
            if kind.degraded() {
                (None, sense, None, None)
            } else {
                let pmux = [Flex::new(p.PIN_30), Flex::new(p.PIN_31), Flex::new(p.PIN_41)];
                (None, sense, Some(pmux), Some(Output::new(p.PIN_1, Level::High)))
            }
        }
    };

    // Hub-0 out of reset and told that its upstream is powered.
    let hub0_rst = Output::new(p.PIN_2, Level::High);
    let hub0_vbus = Output::new(p.PIN_3, Level::High);

    // Routers on Hub-0 (the KVM path), as the board's straps hold them at power-up: SEL1/SEL0 = 1/0 = MHL
    // (`FrontPort::route`, TS3USB3031 Table 6-1). The engine starts from that and routes a port only when it leaves it.
    // Until 0.1.5 this set 0/1, an older channel assignment: every front port went to PC1's hub and the KVM never saw
    // its device (first board, 2026-11-12). VBUS off until the port tasks switch it on. In `Port` order: Keyboard,
    // Mouse, Aux 1 (no router; GPIO8 unconnected before 0.19.0), Aux 2.
    let ports = [
        FrontPort {
            router: Some(Router { sel0: Output::new(p.PIN_20, Level::Low), sel1: Output::new(p.PIN_21, Level::High) }),
            en: Output::new(p.PIN_22, Level::Low),
        },
        FrontPort {
            router: Some(Router { sel0: Output::new(p.PIN_24, Level::Low), sel1: Output::new(p.PIN_25, Level::High) }),
            en: Output::new(p.PIN_26, Level::Low),
        },
        FrontPort { router: None, en: Output::new(p.PIN_8, Level::Low) },
        FrontPort {
            router: Some(Router { sel0: Output::new(p.PIN_34, Level::Low), sel1: Output::new(p.PIN_37, Level::High) }),
            en: Output::new(p.PIN_32, Level::Low),
        },
    ];
    let board = Board::new(kind, ports, hub0_rst, hub0_vbus, Some(svc_sel), pmux);

    chip::flash::init(Flash::new_blocking(p.FLASH));
    let key = Input::new(p.PIN_11, Pull::Up);
    let store = start::engine(board, serial(), modstream::available(), &key).await;

    // Core 1: the two SPI links, each with its AT32F405's reset and boot lines and its PC hub's reset.
    let at1 = At32Lines::new(Flex::new(p.PIN_13), Output::new(p.PIN_14, Level::Low), Flex::new(p.PIN_6), None);
    let at2 = At32Lines::new(Flex::new(p.PIN_39), Output::new(p.PIN_43, Level::Low), Flex::new(p.PIN_35), pc4_sel);
    let mut spi_cfg = spi::Config::default();
    spi_cfg.frequency = link::SPI_HZ;
    let spi0 = Spi::new(p.SPI0, p.PIN_18, p.PIN_19, p.PIN_16, p.DMA_CH0, p.DMA_CH1, Irqs, spi_cfg.clone());
    let spi1 = Spi::new(p.SPI1, p.PIN_46, p.PIN_47, p.PIN_44, p.DMA_CH2, p.DMA_CH3, Irqs, spi_cfg);
    let cs1 = Output::new(p.PIN_17, Level::High);
    let cs2 = Output::new(p.PIN_45, Level::High);
    let irq1 = Input::new(p.PIN_12, Pull::Down);
    let irq2 = Input::new(p.PIN_38, Pull::Down);
    let seed = embassy_rp::clocks::RoscRng.next_u32();
    spawn_core1(p.CORE1, CORE1_STACK.init(Stack::new()), move || {
        // A wake of the audio task here goes to core 0 (`SWI_IRQ_0`); the NVIC is each core's own.
        interrupt::SWI_IRQ_0.set_priority(Priority::P3);
        // SAFETY: its handler only rings core 0's doorbell on this core.
        unsafe { interrupt::SWI_IRQ_0.enable() };
        let executor = EXECUTOR1.init(Executor::new());
        executor.run(|s| {
            s.spawn(unwrap!(link1(spi0, cs1, irq1, at1, seed as u8)));
            s.spawn(unwrap!(link2(spi1, cs2, irq2, at2, (seed >> 8) as u8)));
        });
    });

    // Core 0.
    // The Bluetooth module (boards 0.16.0 on, when fitted; software.md §4.13): UART0 on GPIO28/29. Fitted or not: its
    // TXD0 idles high on GPIO29, which the pad's pull-down holds low on a board without it (or before 0.16.0).
    // Sampled for up to 0.5 s: a module that is still in reset (its EN on a 10 ms RC) or between the restarts of a
    // ROM that finds no firmware leaves the line to the pull-down for a moment.
    let bt_fitted = {
        let mut rx = Flex::new(p.PIN_29.reborrow());
        rx.set_as_input();
        rx.set_pull(Pull::Down);
        let mut high = false;
        for _ in 0..50 {
            embassy_time::Timer::after_millis(10).await;
            if rx.is_high() {
                high = true;
                break;
            }
        }
        rx.set_pull(Pull::None);
        high
    };
    kvm::with(|e| e.set_bt_fitted(bt_fitted));
    let mut bt_cfg = uart::Config::default();
    bt_cfg.baudrate = kvm_proto::link::bt::BAUD;
    // The UART's TX idles high where `esp_boot` held the line (its drop leaves the pad to its reset value for the moment
    // between the two).
    drop(esp_boot);
    let bt_uart = BufferedUart::new(
        p.UART0,
        p.PIN_28,
        p.PIN_29,
        Irqs,
        BT_TX_BUF.init([0; 256]),
        BT_RX_BUF.init([0; 512]),
        bt_cfg,
    );
    // `esp_en` (above): open drain, released, pulled low only to restart the module.
    spawner.spawn(unwrap!(module::run(bt_uart, bt_fitted, (seed >> 16) as u8, esp_en)));
    // Without it on the board: an ESP32-C3 board on a front port can be the module (software.md §4.13).
    spawner.spawn(unwrap!(module::dongle_task((seed >> 24) as u8)));

    interrupt::SWI_IRQ_0.set_priority(Priority::P3);
    interrupt::SIO_IRQ_BELL.set_priority(Priority::P3);
    // SAFETY: its handler only pends `SWI_IRQ_0`.
    unsafe { interrupt::SIO_IRQ_BELL.enable() };
    let audio_spawner = EXECUTOR_AUDIO.start(interrupt::SWI_IRQ_0);
    audio_spawner.spawn(unwrap!(audio::run()));
    audio_spawner.spawn(unwrap!(usbh::control_turns()));

    let mut pio = Pio::new(p.PIO0, Irqs);
    let program = PioWs2812Program::new(&mut pio.common);
    let leds = PioWs2812::new(&mut pio.common, pio.sm0, p.DMA_CH4, Irqs, p.PIN_15, &program);
    let adc = chip::Readings {
        adc: Adc::new(p.ADC, Irqs, adc::Config::default()),
        vsns: adc::Channel::new_pin(p.PIN_40, Pull::None),
        temp: adc::Channel::new_temp_sensor(p.ADC_TEMP_SENSOR),
        cc,
    };
    start::tasks(
        spawner,
        start::Parts {
            kind,
            store,
            usb: usbh::Host::new(p.USB),
            key,
            leds,
            power: power::Inputs { adc, sense },
            // The CC controllers' interrupt is open drain, wired-OR.
            middle: tusb.map(|bus| (bus, Input::new(p.PIN_7, Pull::Up), found)),
            faults: [Flex::new(p.PIN_23), Flex::new(p.PIN_27), aux1_fault, Flex::new(p.PIN_33)],
        },
    );
}
