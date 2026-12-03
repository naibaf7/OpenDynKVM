//! Entering the AT32F405's ROM bootloader: its USB DFU on port A, the only way the box's firmware is updated
//! (link-protocol.md §10).
//!
//! The ROM (boot memory at 0x1FFF_A400, the "20 KB bootloader" of the RM v2.02 memory map) offers DFU on OTGFS1
//! (PA11/PA12, crystal-less). Two ways in: `DFU` on the box's USB interface in USB mode, or the button held at power-up.
//! Either way `BUS_SEL` is low (never driven, its pull-down), so port A is on the chip's USB pins. The GPIOs keep their
//! levels through the jump.

use at32f4xx_pac::at32f405 as pac;

const BOOT_MEMORY: u32 = 0x1FFF_A400;

pub fn enter() -> ! {
    cortex_m::interrupt::disable();
    // SAFETY: nothing runs after this; the ROM starts from a quiet core.
    unsafe {
        let p = cortex_m::Peripherals::steal();
        p.SYST.csr.write(0);
        for i in 0..8 {
            p.NVIC.icer[i].write(0xFFFF_FFFF);
            p.NVIC.icpr[i].write(0xFFFF_FFFF);
        }
        // the peripherals the application set up go back to reset, except the GPIOs (BUS_SEL keeps its level)
        let crm = &*pac::CRM::ptr();
        crm.apb1en().modify(|_, w| w.usart2().clear_bit().i2c1().clear_bit().i2c2().clear_bit().i2c3().clear_bit());
        crm.ahben1().modify(|_, w| w.dma1().clear_bit());
        crate::clocks::deinit();
        p.SCB.vtor.write(BOOT_MEMORY);
        cortex_m::interrupt::enable();
        cortex_m::asm::bootload(BOOT_MEMORY as *const u32)
    }
}
