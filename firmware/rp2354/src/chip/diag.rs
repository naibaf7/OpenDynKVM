//! What the RP2354B measures of itself (`crate::diag`): its clocks, counted by the frequency counter against the 12 MHz
//! crystal (datasheet §8.1.4), and why it last reset (POWMAN `CHIP_RESET`, read once at boot).

use core::sync::atomic::{AtomicU8, Ordering};

use embassy_rp::pac;
use embassy_rp::pac::clocks::vals::Fc0src;
use embassy_time::Timer;
use kvm_core::diag::Clocks;
use kvm_proto::ctrl::diag::ResetCause;

static RESET: AtomicU8 = AtomicU8::new(ResetCause::Software as u8);

/// The frequency counter's test interval: 2^10 µs ≈ 1 ms, resolving 2 kHz (datasheet Table 574).
const FC0_INTERVAL: u8 = 10;

/// Why the chip last started. Called once, early at boot.
pub fn note_reset_cause() {
    let r = pac::POWMAN.chip_reset().read();
    let cause = if r.had_glitch_detect() {
        ResetCause::Glitch
    } else if r.had_bor() {
        ResetCause::BrownOut
    } else if r.had_por() {
        ResetCause::PowerOn
    } else if r.had_run_low() {
        ResetCause::RunPin
    } else if r.had_watchdog_reset_powman()
        || r.had_watchdog_reset_powman_async()
        || r.had_watchdog_reset_swcore()
        || r.had_watchdog_reset_rsm()
    {
        ResetCause::Watchdog
    } else if r.had_dp_reset_req() || r.had_rescue() || r.had_hzd_sys_reset_req() {
        ResetCause::Debugger
    } else {
        ResetCause::Software
    };
    RESET.store(cause as u8, Ordering::Relaxed);
}

/// Counts `src` for about 1 ms against `clk_ref` (the crystal); Hz, or 0 if the counter doesn't finish.
async fn count(src: Fc0src) -> u32 {
    let c = pac::CLOCKS;
    for _ in 0..20 {
        if !c.fc0_status().read().running() {
            break;
        }
        Timer::after_micros(250).await;
    }
    c.fc0_ref_khz().write(|w| w.set_fc0_ref_khz(embassy_rp::clocks::clk_ref_freq() / 1000));
    c.fc0_interval().write(|w| w.set_fc0_interval(FC0_INTERVAL));
    c.fc0_min_khz().write(|w| w.set_fc0_min_khz(0));
    c.fc0_max_khz().write(|w| w.set_fc0_max_khz(0x01FF_FFFF));
    // Writing the source starts the count.
    c.fc0_src().write(|w| w.set_fc0_src(src));
    for _ in 0..20 {
        Timer::after_micros(250).await;
        let s = c.fc0_status().read();
        if s.done() && !s.running() {
            let r = c.fc0_result().read();
            return r.khz() * 1000 + r.frac() as u32 * 1000 / 32;
        }
    }
    0
}

pub fn reset_cause() -> ResetCause {
    ResetCause::from_u8(RESET.load(Ordering::Relaxed)).unwrap_or(ResetCause::Software)
}

/// The clocks as counted now (about 10 ms).
pub async fn clocks() -> Option<Clocks> {
    let xosc = pac::XOSC.status().read();
    Some(Clocks {
        xosc_hz: if xosc.enabled() && xosc.stable() { embassy_rp::clocks::xosc_freq() } else { 0 },
        pll_sys_hz: count(Fc0src::PLL_SYS_CLKSRC_PRIMARY).await,
        pll_usb_hz: count(Fc0src::PLL_USB_CLKSRC_PRIMARY).await,
        clk_sys_hz: count(Fc0src::CLK_SYS).await,
        clk_usb_hz: count(Fc0src::CLK_USB).await,
        clk_peri_hz: count(Fc0src::CLK_PERI).await,
        clk_adc_hz: count(Fc0src::CLK_ADC).await,
        rosc_hz: count(Fc0src::ROSC_CLKSRC).await,
        clk_sys_set_hz: embassy_rp::clocks::clk_sys_freq(),
    })
}
