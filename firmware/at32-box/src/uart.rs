//! The LINK bus on USART2 (PA2 TX, PA3 RX) through the THVD1406 (link-protocol.md §1).
//!
//! RX: DMA1 channel 1 copies every byte into a circular buffer, so nothing is lost while a task is busy. The
//! line-idle interrupt (one character time after the last byte, 40 µs at 250 kbaud) notes the cycle count, which is
//! the reference for the reply delays of `DISCOVER` slots, and wakes the link task.
//!
//! TX: byte by byte from the task (a reply is at most 136 bytes, 5.4 ms). The THVD1406 holds its receiver output
//! high-impedance while this node transmits, and the 10k pull-up makes that read as an idle line: no echo to filter.

use core::sync::atomic::{AtomicU32, Ordering};

use at32f4xx_pac::at32f405::{self as pac, interrupt};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use kvm_proto::ext::BAUD;

use crate::board::cycles;
use crate::clocks::APB1_HZ;

const RX_LEN: usize = 512;
/// DMAMUX request line of USART2_RX (RM v2.02 table 9-3).
const REQ_USART2_RX: u8 = 26;

struct RxBuf(core::cell::UnsafeCell<[u8; RX_LEN]>);
// SAFETY: written only by the DMA; the task reads bytes behind the DMA's write position.
unsafe impl Sync for RxBuf {}
static RX: RxBuf = RxBuf(core::cell::UnsafeCell::new([0; RX_LEN]));

/// The cycle count when the line last went idle after a byte.
pub static IDLE_AT: AtomicU32 = AtomicU32::new(0);
/// The line went idle: a frame (or noise) has ended.
pub static IDLE: Signal<CriticalSectionRawMutex, ()> = Signal::new();

fn usart() -> &'static pac::usart1::RegisterBlock {
    unsafe { &*pac::USART2::ptr() }
}

fn dma() -> &'static pac::dma1::RegisterBlock {
    unsafe { &*pac::DMA1::ptr() }
}

pub fn init() {
    let crm = unsafe { &*pac::CRM::ptr() };
    crm.apb1en().modify(|_, w| w.usart2().set_bit());
    crm.ahben1().modify(|_, w| w.dma1().set_bit());

    let d = dma();
    d.dma_muxsel().write(|w| w.tbl_sel().set_bit());
    d.muxc1ctrl().write(|w| unsafe { w.reqsel().bits(REQ_USART2_RX) });
    let dt = usart().dt().as_ptr() as u32;
    d.channel1().paddr().write(|w| unsafe { w.bits(dt) });
    d.channel1().maddr().write(|w| unsafe { w.bits(RX.0.get() as u32) });
    d.channel1().dtcnt().write(|w| unsafe { w.bits(RX_LEN as u16) });
    // peripheral -> memory, memory increment, circular, high priority
    d.channel1().ctrl().write(|w| unsafe { w.dtd().clear_bit().mincm().set_bit().lm().set_bit().chpl().bits(0b10) });
    d.channel1().ctrl().modify(|_, w| w.chen().set_bit());

    let u = usart();
    u.baudr().write(|w| unsafe { w.bits((APB1_HZ / BAUD) as u16) }); // 72 MHz / 250 000 = 288
    u.ctrl3().write(|w| w.dmaren().set_bit());
    u.ctrl1().write(|w| w.uen().set_bit().ten().set_bit().ren().set_bit().idleien().set_bit());
    unsafe {
        let mut nvic = cortex_m::Peripherals::steal().NVIC;
        nvic.set_priority(pac::Interrupt::USART2, 0);
        cortex_m::peripheral::NVIC::unmask(pac::Interrupt::USART2);
    }
}

#[interrupt]
fn USART2() {
    let u = usart();
    let sts = u.sts().read();
    if sts.idlef().bit_is_set() || sts.roerr().bit_is_set() || sts.ferr().bit_is_set() {
        IDLE_AT.store(cycles::now(), Ordering::Relaxed);
        // IDLEF and the error flags clear on reading STS and then DT (the DMA has the data already)
        let _ = u.dt().read().bits();
        IDLE.signal(());
    }
}

/// Reads the bytes the DMA has written since the last call.
pub struct Reader {
    pos: usize,
}

impl Reader {
    pub const fn new() -> Self {
        Self { pos: 0 }
    }

    pub fn drain(&mut self, mut f: impl FnMut(u8)) {
        let head = RX_LEN - dma().channel1().dtcnt().read().bits() as usize;
        while self.pos != head % RX_LEN {
            // SAFETY: a byte the DMA has finished writing; RX_LEN is far more than arrives between two drains.
            let b = unsafe { core::ptr::read_volatile((RX.0.get() as *const u8).add(self.pos)) };
            f(b);
            self.pos = (self.pos + 1) % RX_LEN;
        }
    }
}

/// Sends `bytes` and returns once the last stop bit is out.
pub fn send(bytes: &[u8]) {
    let u = usart();
    for &b in bytes {
        while u.sts().read().tdbe().bit_is_clear() {}
        u.dt().write(|w| unsafe { w.bits(b as u16) });
    }
    while u.sts().read().tdc().bit_is_clear() {}
}
