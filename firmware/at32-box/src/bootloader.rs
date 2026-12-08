//! Entering the AT32F405's ROM bootloader: its USB DFU on Port A, the only way the box's firmware is updated, and
//! from a PC only (link-protocol.md §10).
//!
//! The ROM (boot memory at 0x1FFF_A400, the "20 KB bootloader" of the RM v2.02 memory map) listens on both USB
//! controllers; Port A is OTGHS1, whose PHY runs from the 12 MHz crystal, which stays on through the jump
//! (scratch/4USB.md §8 risk 3: verify on the bench). Two ways in: `DFU` on the box's USB interface, or the button
//! held at power-up. The GPIOs keep their levels through the jump.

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
        // the peripherals the application set up go back to reset, except the GPIOs
        let crm = &*pac::CRM::ptr();
        crm.ahbrst1().modify(|_, w| w.otghs().set_bit());
        crm.ahbrst1().modify(|_, w| w.otghs().clear_bit());
        crm.ahbrst2().modify(|_, w| w.otgfs1().set_bit());
        crm.ahbrst2().modify(|_, w| w.otgfs1().clear_bit());
        crm.ahben1().modify(|_, w| w.otghs().clear_bit());
        crm.ahben2().modify(|_, w| w.otgfs1().clear_bit());
        crm.apb1en().modify(|_, w| w.i2c1().clear_bit().i2c2().clear_bit().i2c3().clear_bit());
        crate::clocks::deinit();
        p.SCB.vtor.write(BOOT_MEMORY);
        cortex_m::interrupt::enable();
        cortex_m::asm::bootload(BOOT_MEMORY as *const u32)
    }
}
