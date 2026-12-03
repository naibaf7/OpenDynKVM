//! 144 MHz from the internal HICK: the box has no crystal (its USB is only the ROM's crystal-less DFU).
//!
//! The KVM's AT32F405 firmware's fallback path (firmware/at32f405/src/clocks.rs): HICK / 6 = 8 MHz into the PLL with
//! `PLLRCS` = 0, × 72 / 4 = 144 MHz (VCO 576 MHz), 4 flash wait states, the automatic step-by-step switch. APB2 runs
//! at 144 MHz, APB1 at 72 MHz (USART2 and I2C1-3 are on APB1). The HICK is factory-calibrated to 1 %, which is plenty
//! for 250 kbaud.

use at32f4xx_pac::at32f405 as pac;

pub const SYSCLK_HZ: u32 = 144_000_000;
pub const APB1_HZ: u32 = SYSCLK_HZ / 2;

const PLL_MS: u8 = 1;
const PLL_NS_HICK: u16 = 72;
const PLL_FP_DIV4: u8 = 0b0010;
const WAIT_STATES_144MHZ: u8 = 4;
const SCLKSEL_HICK: u8 = 0b00;
const SCLKSEL_PLL: u8 = 0b10;
const APB_DIV1: u8 = 0b000;
const APB_DIV2: u8 = 0b100;

pub fn init() {
    // SAFETY: runs once at boot, before anything else touches these peripherals.
    let crm = unsafe { &*pac::CRM::ptr() };
    let flash = unsafe { &*pac::FLASH::ptr() };
    flash.psr().modify(|_, w| unsafe { w.wtcyc().bits(WAIT_STATES_144MHZ) });
    crm.pllcfg().modify(|_, w| unsafe {
        w.pllrcs().clear_bit(); // HICK / 6
        w.pll_ms().bits(PLL_MS);
        w.pll_ns().bits(PLL_NS_HICK);
        w.pll_fp().bits(PLL_FP_DIV4)
    });
    crm.ctrl().modify(|_, w| w.pllen().set_bit());
    while crm.ctrl().read().pllstbl().bit_is_clear() {}
    crm.cfg().modify(|_, w| unsafe {
        w.ahbdiv().bits(0);
        w.apb1div().bits(APB_DIV2);
        w.apb2div().bits(APB_DIV1)
    });
    crm.misc2().modify(|_, w| unsafe { w.auto_step_en().bits(0b11) });
    crm.cfg().modify(|_, w| unsafe { w.sclksel().bits(SCLKSEL_PLL) });
    while crm.cfg().read().sclksts().bits() != SCLKSEL_PLL {}
    crm.misc2().modify(|_, w| unsafe { w.auto_step_en().bits(0) });
}

/// Back to the reset clock (HICK / 6, PLL off, no bus dividers) before the ROM bootloader takes over, which expects
/// the clock tree it starts from.
pub fn deinit() {
    let crm = unsafe { &*pac::CRM::ptr() };
    crm.misc2().modify(|_, w| unsafe { w.auto_step_en().bits(0b11) });
    crm.cfg().modify(|_, w| unsafe { w.sclksel().bits(SCLKSEL_HICK) });
    while crm.cfg().read().sclksts().bits() != SCLKSEL_HICK {}
    crm.misc2().modify(|_, w| unsafe { w.auto_step_en().bits(0) });
    crm.ctrl().modify(|_, w| w.pllen().clear_bit());
    crm.cfg().modify(|_, w| unsafe {
        w.ahbdiv().bits(0);
        w.apb1div().bits(APB_DIV1);
        w.apb2div().bits(APB_DIV1)
    });
}
