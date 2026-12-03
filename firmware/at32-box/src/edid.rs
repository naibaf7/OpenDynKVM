//! Type A box: EDID emulation (extensions_plan.md §9.2, link-protocol.md §9).
//!
//! - I2C1/I2C2/I2C3 are 0x50 slaves on PC A/B/C's DDC lines (5 V tolerant pins, the PCs' own pull-ups) and serve
//!   [`CACHE`]. The slave of the input that has the monitor is off ([`serve`]): that PC's DDC reaches the monitor
//!   through the muxes.
//! - The monitor's EDID is read on its own DDC (PB8 SCL / PB9 SDA, open drain, 10k to the monitor's 5 V) by bit-banging,
//!   in short transactions so the link task keeps its reply deadline.
//!
//! Only 256-byte EDIDs (a base block and one extension) are served; the E-DDC segment pointer (0x30) is not answered.

use core::cell::RefCell;
use core::sync::atomic::{AtomicU8, Ordering};

use at32f4xx_pac::at32f405::{self as pac, interrupt};
use critical_section::Mutex;
use embassy_time::Timer;

use crate::board::{MON_SCL, MON_SDA, Pin};
use crate::clocks::SYSCLK_HZ;

pub const LEN: usize = 256;
const EDID_ADDR: u8 = 0x50;
const HEADER: [u8; 8] = [0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00];

/// The EDID the PCs without the monitor get; `valid` once one has been read (or written by the master).
pub struct Cache {
    pub data: [u8; LEN],
    pub valid: bool,
}

pub static CACHE: Mutex<RefCell<Cache>> = Mutex::new(RefCell::new(Cache { data: [0; LEN], valid: false }));

/// The byte each slave sends next (its EDID offset), by input.
static OFFSET: [AtomicU8; 3] = [const { AtomicU8::new(0) }; 3];
/// A write's first byte is the offset.
static FIRST: [AtomicU8; 3] = [const { AtomicU8::new(0) }; 3];

fn i2c(n: usize) -> &'static pac::i2c1::RegisterBlock {
    // SAFETY: MMIO register blocks.
    unsafe {
        match n {
            0 => &*pac::I2C1::ptr(),
            1 => &*pac::I2C2::ptr(),
            _ => &*pac::I2C3::ptr(),
        }
    }
}

const EVT: [pac::Interrupt; 3] = [pac::Interrupt::I2C1_EVT, pac::Interrupt::I2C2_EVT, pac::Interrupt::I2C3_EVT];
const ERR: [pac::Interrupt; 3] = [pac::Interrupt::I2C1_ERR, pac::Interrupt::I2C2_ERR, pac::Interrupt::I2C3_ERR];

/// Clocks and configures the three slaves (all off until [`serve`]).
pub fn init() {
    let crm = unsafe { &*pac::CRM::ptr() };
    crm.apb1en().modify(|_, w| w.i2c1().set_bit().i2c2().set_bit().i2c3().set_bit());
    for n in 0..3 {
        let r = i2c(n);
        r.ctrl1().write(|w| w.i2cen().clear_bit());
        // Slave timing from the 72 MHz APB1: divider 9 (111 ns), SCL setup 5 x 111 = 555 ns (>= 250 ns standard mode),
        // SDA hold 2 x 111 = 222 ns.  SCLL/SCLH only matter to a master.
        r.clkctrl().write(|w| unsafe { w.divl().bits(8).divh().bits(0).scld().bits(4).sdad().bits(2).scll().bits(0x13).sclh().bits(0x0F) });
        r.oaddr1().write(|w| unsafe { w.addr1().bits((EDID_ADDR as u16) << 1).addr1en().set_bit() });
        unsafe {
            let mut nvic = cortex_m::Peripherals::steal().NVIC;
            nvic.set_priority(EVT[n], 1 << 4);
            nvic.set_priority(ERR[n], 1 << 4);
            cortex_m::peripheral::NVIC::unmask(EVT[n]);
            cortex_m::peripheral::NVIC::unmask(ERR[n]);
        }
    }
}

/// Turns input `n`'s slave on or off.
pub fn serve(n: usize, on: bool) {
    let r = i2c(n);
    if on {
        r.ctrl1().write(|w| unsafe {
            w.dflt().bits(2)
                .addrien().set_bit()
                .rdien().set_bit()
                .tdien().set_bit()
                .stopien().set_bit()
                .ackfailien().set_bit()
                .errien().set_bit()
                .i2cen().set_bit()
        });
    } else {
        r.ctrl1().write(|w| w.i2cen().clear_bit());
    }
}

fn event(n: usize) {
    let r = i2c(n);
    let sts = r.sts().read();
    if sts.addrf().bit_is_set() {
        if sts.sdir().bit_is_set() {
            // the PC reads: drop a byte left in the transmit register, so the first one is at the offset
            r.sts().write(|w| w.tdbe().set_bit());
        } else {
            FIRST[n].store(1, Ordering::Relaxed);
        }
        r.clr().write(|w| w.addrc().set_bit());
    }
    if sts.rdbf().bit_is_set() {
        let b = r.rxdt().read().bits() as u8;
        if FIRST[n].swap(0, Ordering::Relaxed) == 1 {
            OFFSET[n].store(b, Ordering::Relaxed); // the offset; data written to an EDID is ignored
        }
    }
    if sts.tdis().bit_is_set() {
        let at = OFFSET[n].fetch_add(1, Ordering::Relaxed);
        let b = critical_section::with(|cs| CACHE.borrow_ref(cs).data[at as usize]);
        r.txdt().write(|w| unsafe { w.bits(b as u32) });
    }
    if sts.ackfail().bit_is_set() {
        r.clr().write(|w| w.ackfailc().set_bit()); // the PC's NACK after its last byte
    }
    if sts.stopf().bit_is_set() {
        r.clr().write(|w| w.stopc().set_bit());
    }
}

fn error(n: usize) {
    i2c(n).clr().write(|w| w.buserrc().set_bit().arlostc().set_bit().oufc().set_bit());
}

#[interrupt]
fn I2C1_EVT() {
    event(0)
}
#[interrupt]
fn I2C2_EVT() {
    event(1)
}
#[interrupt]
fn I2C3_EVT() {
    event(2)
}
#[interrupt]
fn I2C1_ERR() {
    error(0)
}
#[interrupt]
fn I2C2_ERR() {
    error(1)
}
#[interrupt]
fn I2C3_ERR() {
    error(2)
}

/// A 128-byte block is an EDID block: its bytes sum to 0 (and the base block starts with the header).
pub fn block_ok(block: &[u8], base: bool) -> bool {
    block.len() == 128 && block.iter().fold(0u8, |a, &b| a.wrapping_add(b)) == 0 && (!base || block[..8] == HEADER)
}

// ── the monitor's DDC, bit-banged (~50 kHz) ────────────────────────────────────────────────────────────────────────

const HALF: u32 = SYSCLK_HZ / 100_000; // 10 µs: a 50 kHz clock, slow enough for a long cable and the 10k pull-ups
/// How long the monitor may stretch the clock.
const STRETCH_MAX: u32 = SYSCLK_HZ / 1_000; // 1 ms

fn half() {
    cortex_m::asm::delay(HALF);
}

fn release(p: Pin) {
    p.set(true)
}

fn low(p: Pin) {
    p.set(false)
}

/// Releases SCL and waits for it to go high (clock stretching); false if it doesn't.
fn scl_high() -> bool {
    release(MON_SCL);
    let start = crate::board::cycles::now();
    while !MON_SCL.is_high() {
        if crate::board::cycles::now().wrapping_sub(start) > STRETCH_MAX {
            return false;
        }
    }
    true
}

fn start() -> bool {
    release(MON_SDA);
    if !scl_high() || !MON_SDA.is_high() {
        return false; // the bus is busy
    }
    half();
    low(MON_SDA);
    half();
    low(MON_SCL);
    true
}

fn stop() {
    low(MON_SDA);
    half();
    let _ = scl_high();
    half();
    release(MON_SDA);
    half();
}

fn write_byte(b: u8) -> bool {
    for i in (0..8).rev() {
        if b & 1 << i != 0 { release(MON_SDA) } else { low(MON_SDA) }
        half();
        if !scl_high() {
            return false;
        }
        half();
        low(MON_SCL);
    }
    release(MON_SDA);
    half();
    if !scl_high() {
        return false;
    }
    let ack = !MON_SDA.is_high();
    half();
    low(MON_SCL);
    ack
}

fn read_byte(ack: bool) -> Option<u8> {
    let mut b = 0u8;
    release(MON_SDA);
    for _ in 0..8 {
        half();
        if !scl_high() {
            return None;
        }
        b = b << 1 | MON_SDA.is_high() as u8;
        half();
        low(MON_SCL);
    }
    if ack { low(MON_SDA) } else { release(MON_SDA) }
    half();
    if !scl_high() {
        return None;
    }
    half();
    low(MON_SCL);
    release(MON_SDA);
    Some(b)
}

/// One short read: `out.len()` bytes from `offset` (~2 ms for 8 bytes with the interrupts left on).
fn read_chunk(offset: u8, out: &mut [u8]) -> bool {
    let ok = start() && write_byte(EDID_ADDR << 1) && write_byte(offset) && start() && write_byte(EDID_ADDR << 1 | 1);
    if !ok {
        stop();
        return false;
    }
    let last = out.len() - 1;
    for (k, o) in out.iter_mut().enumerate() {
        match read_byte(k != last) {
            Some(b) => *o = b,
            None => {
                stop();
                return false;
            }
        }
    }
    stop();
    true
}

/// Reads the monitor's EDID (the base block and, if it says so, one extension) in 8-byte transactions, yielding
/// between them. Returns the bytes read (128 or 256), or None.
pub async fn read_monitor(out: &mut [u8; LEN]) -> Option<usize> {
    let mut len = 128;
    let mut at = 0;
    while at < len {
        let mut tries = 0;
        while !read_chunk(at as u8, &mut out[at..at + 8]) {
            tries += 1;
            if tries > 3 {
                return None;
            }
            Timer::after_millis(5).await;
        }
        at += 8;
        if at == 128 {
            if !block_ok(&out[..128], true) {
                return None;
            }
            if out[126] >= 1 {
                len = 256;
            }
        }
        Timer::after_millis(1).await;
    }
    if len == 256 && !block_ok(&out[128..], false) {
        return None; // the base block promises an extension that didn't read back right: try again later
    }
    Some(len)
}
