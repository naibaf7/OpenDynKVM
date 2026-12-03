//! OTGFS1 as a crystal-less full-speed device (USB mode, link-protocol.md §11), driven by
//! `embassy-usb-synopsys-otg` as the KVM's AT32F405 firmware drives its OTGHS (firmware/at32f405/src/usb.rs): the
//! driver is HAL-independent, and Artery's bring-up is done here on the first poll. `GCCFG` is written directly:
//! PWRDOWN (bit 16, 1 = transceiver on) and VBUSIG (bit 21; the 5 V is the box's own, RM v2.02 §21.6.3.12). SOFOUTEN
//! stays off: its pin, PA8, is I2C3's SCL on the Type A box.
//!
//! The 48 MHz comes from the HICK straight (`PLLU_USB48_SEL`), which the ACC trims to the host's SOF
//! ([`clock_init`]): crystal-less operation, RM v2.02 chapter 22.

use at32f4xx_pac::at32f405::{self as pac, interrupt};
use embassy_usb_driver::{EndpointAddress, EndpointAllocError, EndpointType, Event, Unsupported};
use embassy_usb_synopsys_otg::otg_v1::{Otg, vals::Dspd};
use embassy_usb_synopsys_otg::{self as otg, OtgInstance, PhyType, StateStorage};

const OTGFS_BASE: usize = 0x5000_0000;
const GCCFG: usize = OTGFS_BASE + 0x38;
const GCCFG_PWRDOWN: u32 = 1 << 16;
const GCCFG_VBUSIG: u32 = 1 << 21;
/// 1280-byte dedicated FIFO RAM (RM v2.02 §21.1).
const FIFO_DEPTH_WORDS: u16 = 320;
const EXTRA_RX_FIFO_WORDS: u16 = 30;
const ENDPOINTS: usize = 4;

static STATE: StateStorage<ENDPOINTS> = StateStorage::new();

fn regs() -> Otg {
    // SAFETY: the OTGFS1 register block.
    unsafe { Otg::from_ptr(OTGFS_BASE as *mut ()) }
}

/// USB's 48 MHz from the HICK, kept on frequency by the ACC from the SOF the host sends every millisecond.
pub fn clock_init() {
    let crm = unsafe { &*pac::CRM::ptr() };
    crm.misc2().modify(|_, w| w.pllu_usb48_sel().set_bit()); // 1: HICK
    crm.ahben2().modify(|_, w| w.otgfs1().set_bit());
    crm.apb2en().modify(|_, w| w.acc().set_bit());
    let acc = unsafe { &*pac::ACC::ptr() };
    // C1/C2/C3 keep their reset values (7980/8000/8020 HICK/6 cycles per SOF), the step is 1; ENTRIM: the fine trim
    acc.ctrl1().modify(|_, w| w.entrim().set_bit().calon().set_bit());
}

/// Turns USB and the ACC off again (before the ROM's DFU takes the port).
pub fn shutdown() {
    regs().dctl().modify(|w| w.set_sdis(true));
    let acc = unsafe { &*pac::ACC::ptr() };
    acc.ctrl1().modify(|_, w| w.calon().clear_bit());
    cortex_m::peripheral::NVIC::mask(pac::Interrupt::OTGFS);
    let crm = unsafe { &*pac::CRM::ptr() };
    crm.ahben2().modify(|_, w| w.otgfs1().clear_bit());
    crm.apb2en().modify(|_, w| w.acc().clear_bit());
    crm.misc2().modify(|_, w| w.pllu_usb48_sel().clear_bit());
}

#[interrupt]
fn OTGFS() {
    // SAFETY: the driver's own interrupt handler, with its state.
    unsafe { otg::on_interrupt(regs(), &STATE.as_state()) }
}

fn trdt(_speed: Dspd) -> u8 {
    6 // full speed with AHB >= 32 MHz
}

/// The Synopsys driver plus Artery's bring-up on the first poll.
pub struct Driver(otg::Driver<'static>);

pub struct Bus {
    inner: otg::Bus<'static>,
    inited: bool,
}

impl Driver {
    pub fn new(ep_out_buffer: &'static mut [u8]) -> Self {
        let instance = OtgInstance {
            regs: regs(),
            state: STATE.as_state(),
            fifo_depth_words: FIFO_DEPTH_WORDS,
            phy_type: PhyType::InternalFullSpeed,
            extra_rx_fifo_words: EXTRA_RX_FIFO_WORDS,
            calculate_trdt_fn: trdt,
        };
        Self(otg::Driver::new(ep_out_buffer, instance, otg::Config::default()))
    }
}

impl embassy_usb_driver::Driver<'static> for Driver {
    type EndpointOut = otg::Endpoint<'static, otg::Out>;
    type EndpointIn = otg::Endpoint<'static, otg::In>;
    type ControlPipe = otg::ControlPipe<'static>;
    type Bus = Bus;

    fn alloc_endpoint_out(
        &mut self,
        ep_type: EndpointType,
        ep_addr: Option<EndpointAddress>,
        max_packet_size: u16,
        interval_ms: u8,
    ) -> Result<Self::EndpointOut, EndpointAllocError> {
        self.0.alloc_endpoint_out(ep_type, ep_addr, max_packet_size, interval_ms)
    }

    fn alloc_endpoint_in(
        &mut self,
        ep_type: EndpointType,
        ep_addr: Option<EndpointAddress>,
        max_packet_size: u16,
        interval_ms: u8,
    ) -> Result<Self::EndpointIn, EndpointAllocError> {
        self.0.alloc_endpoint_in(ep_type, ep_addr, max_packet_size, interval_ms)
    }

    fn start(self, control_max_packet_size: u16) -> (Self::Bus, Self::ControlPipe) {
        let (inner, cp) = self.0.start(control_max_packet_size);
        (Bus { inner, inited: false }, cp)
    }
}

impl Bus {
    /// PHY on, core reset, device mode (RM v2.02 §21.3.2: wait 1 ms after PWRDOWN).
    fn init(&mut self) {
        // SAFETY: OTGFS1_GCCFG.
        unsafe { core::ptr::write_volatile(GCCFG as *mut u32, GCCFG_PWRDOWN | GCCFG_VBUSIG) };
        cortex_m::asm::delay(crate::clocks::SYSCLK_HZ / 1000);
        self.inner.core_soft_reset();
        self.inner.configure_as_device();
        unsafe {
            let mut nvic = cortex_m::Peripherals::steal().NVIC;
            nvic.set_priority(pac::Interrupt::OTGFS, 1 << 4);
            cortex_m::peripheral::NVIC::unmask(pac::Interrupt::OTGFS);
        }
    }
}

impl embassy_usb_driver::Bus for Bus {
    async fn enable(&mut self) {
        self.inner.enable().await
    }

    async fn disable(&mut self) {
        self.inner.disable().await
    }

    async fn poll(&mut self) -> Event {
        if !self.inited {
            self.init();
            self.inited = true;
        }
        self.inner.poll().await
    }

    fn endpoint_set_enabled(&mut self, ep_addr: EndpointAddress, enabled: bool) {
        self.inner.endpoint_set_enabled(ep_addr, enabled)
    }

    fn endpoint_set_stalled(&mut self, ep_addr: EndpointAddress, stalled: bool) {
        self.inner.endpoint_set_stalled(ep_addr, stalled)
    }

    fn endpoint_is_stalled(&mut self, ep_addr: EndpointAddress) -> bool {
        self.inner.endpoint_is_stalled(ep_addr)
    }

    async fn remote_wakeup(&mut self) -> Result<(), Unsupported> {
        self.inner.remote_wakeup().await
    }
}
