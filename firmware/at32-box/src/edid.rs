//! Type A box: EDID emulation (extensions_plan.md §9.2, link-protocol.md §9).
//!
//! - I2C1/I2C2/I2C3 are slaves on PC A/B/C's DDC lines (5 V tolerant pins, the PCs' own pull-ups): the EDID at 0x50
//!   and the E-DDC segment pointer at 0x30 (own address 2), so EDIDs of up to four blocks are served. The slave of the
//!   input that has the monitor is off ([`serve`]): that PC's DDC reaches the monitor through the muxes.
//! - The monitor's EDID is read on its own DDC (PB8 SCL / PB9 SDA, open drain, 10k to the monitor's 5 V) by bit-banging,
//!   in short transactions so the link task keeps its reply deadline, blocks 2 and 3 through the segment pointer.
//! - What the PCs get is the EDID as read (or as the master wrote it) cut to what the box serves, with consistent
//!   counts and checksums (`kvm_proto::ext::edid`): never a base block that promises blocks the box can't give.
//!
//! An SCDC (0x54) slave for the inputs without the monitor would take own address 2 masked to 0x50-0x57, and 0x30 on
//! own address 1 (link-protocol.md §9, not yet).

use core::cell::RefCell;
use core::sync::atomic::{AtomicU8, Ordering};

use at32f4xx_pac::at32f405::{self as pac, interrupt};
use critical_section::Mutex;
use embassy_time::Timer;
pub use kvm_proto::ext::edid::{BLOCK, MAX_BLOCKS, MAX_LEN, block_ok};
use kvm_proto::ext::edid::{declared_blocks, fit};

use crate::board::{MON_SCL, MON_SDA, Pin};
use crate::clocks::SYSCLK_HZ;

const EDID_ADDR: u8 = 0x50;
const SEGMENT_ADDR: u8 = 0x30;

/// The monitor's EDID as read (or as the master wrote it), and the EDID the PCs without the monitor get.
pub struct Cache {
    pub raw: [u8; MAX_LEN],
    /// What the slaves serve: `raw` cut to [`Cache::blocks`] blocks ([`Cache::settle`]).
    pub served: [u8; MAX_LEN],
    /// Blocks served; 0: no EDID.
    pub blocks: u8,
    /// `raw` has more blocks than are served (or a later one is bad): its counts were lowered.
    pub cut: bool,
}

impl Cache {
    pub fn valid(&self) -> bool {
        self.blocks > 0
    }

    /// Serves `raw`: its good blocks from the base on, as many as it declares and the box serves, the counts and
    /// checksums fixed where it is cut. Returns whether what is served changed.
    pub fn settle(&mut self) -> bool {
        let before = (self.blocks, self.served);
        let good = (0..MAX_BLOCKS).take_while(|&k| block_ok(&self.raw[k * BLOCK..(k + 1) * BLOCK], k == 0)).count();
        let blocks = if good == 0 {
            0
        } else {
            let block1 = (good >= 2).then(|| &self.raw[BLOCK..2 * BLOCK]);
            let declared = declared_blocks(&self.raw[..BLOCK], block1);
            self.cut = declared > good.min(MAX_BLOCKS);
            declared.min(good)
        };
        self.served = [0; MAX_LEN];
        self.served[..blocks * BLOCK].copy_from_slice(&self.raw[..blocks * BLOCK]);
        if blocks > 0 {
            self.cut |= fit(&mut self.served, blocks);
        } else {
            self.cut = false;
        }
        self.blocks = blocks as u8;
        before != (self.blocks, self.served)
    }
}

pub static CACHE: Mutex<RefCell<Cache>> =
    Mutex::new(RefCell::new(Cache { raw: [0; MAX_LEN], served: [0; MAX_LEN], blocks: 0, cut: false }));

/// The byte each slave sends next (its offset in the segment), by input.
static OFFSET: [AtomicU8; 3] = [const { AtomicU8::new(0) }; 3];
/// The segment pointer (E-DDC): set by a write to 0x30, back to 0 at every STOP.
static SEGMENT: [AtomicU8; 3] = [const { AtomicU8::new(0) }; 3];
/// What the next byte written is ([`NEXT_NONE`], [`NEXT_OFFSET`], [`NEXT_SEGMENT`]).
static NEXT: [AtomicU8; 3] = [const { AtomicU8::new(0) }; 3];
const NEXT_NONE: u8 = 0;
const NEXT_OFFSET: u8 = 1;
const NEXT_SEGMENT: u8 = 2;
/// The read going on is at 0x30 (nothing there to read).
static READ_SEGMENT: [AtomicU8; 3] = [const { AtomicU8::new(0) }; 3];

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
        r.oaddr2().write(|w| unsafe { w.addr2().bits(SEGMENT_ADDR).addr2en().set_bit() });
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
        let segment = sts.addr().bits() == SEGMENT_ADDR;
        if sts.sdir().bit_is_set() {
            // the PC reads: drop a byte left in the transmit register, so the first one is at the offset
            r.sts().write(|w| w.tdbe().set_bit());
            READ_SEGMENT[n].store(segment as u8, Ordering::Relaxed);
        } else {
            NEXT[n].store(if segment { NEXT_SEGMENT } else { NEXT_OFFSET }, Ordering::Relaxed);
        }
        r.clr().write(|w| w.addrc().set_bit());
    }
    if sts.rdbf().bit_is_set() {
        let b = r.rxdt().read().bits() as u8;
        match NEXT[n].swap(NEXT_NONE, Ordering::Relaxed) {
            NEXT_SEGMENT => SEGMENT[n].store(b, Ordering::Relaxed),
            NEXT_OFFSET => OFFSET[n].store(b, Ordering::Relaxed),
            _ => {} // data written to an EDID is ignored
        }
    }
    if sts.tdis().bit_is_set() {
        let b = if READ_SEGMENT[n].load(Ordering::Relaxed) != 0 {
            0xFF
        } else {
            // the offset wraps within its segment (E-DDC)
            let at =
                SEGMENT[n].load(Ordering::Relaxed) as usize * 256 + OFFSET[n].fetch_add(1, Ordering::Relaxed) as usize;
            critical_section::with(|cs| CACHE.borrow_ref(cs).served.get(at).copied().unwrap_or(0xFF))
        };
        r.txdt().write(|w| unsafe { w.bits(b as u32) });
    }
    if sts.ackfail().bit_is_set() {
        r.clr().write(|w| w.ackfailc().set_bit()); // the PC's NACK after its last byte
    }
    if sts.stopf().bit_is_set() {
        SEGMENT[n].store(0, Ordering::Relaxed);
        NEXT[n].store(NEXT_NONE, Ordering::Relaxed);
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

/// One short read: `out.len()` bytes from EDID byte `at` (~2 ms for 8 bytes with the interrupts left on). Past the
/// first two blocks the transaction starts with the E-DDC segment pointer (0x30), which the monitor resets at the STOP.
fn read_chunk(at: usize, out: &mut [u8]) -> bool {
    let (segment, offset) = ((at / 256) as u8, (at % 256) as u8);
    let pointer = segment == 0 || (start() && write_byte(SEGMENT_ADDR << 1) && write_byte(segment));
    let ok = pointer
        && start()
        && write_byte(EDID_ADDR << 1)
        && write_byte(offset)
        && start()
        && write_byte(EDID_ADDR << 1 | 1);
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

/// One block, in 8-byte transactions, yielding between them; a block that doesn't check is read again (three tries).
async fn read_block(k: usize, out: &mut [u8]) -> bool {
    for _ in 0..3 {
        let mut at = 0;
        while at < BLOCK {
            let mut tries = 0;
            while !read_chunk(k * BLOCK + at, &mut out[at..at + 8]) {
                tries += 1;
                if tries > 3 {
                    return false;
                }
                Timer::after_millis(5).await;
            }
            at += 8;
            Timer::after_millis(1).await;
        }
        if block_ok(out, k == 0) {
            return true;
        }
    }
    false
}

/// Reads the monitor's EDID: the base block, then the extensions it declares (byte 126, or block 1's HF-EEODB), up to
/// [`MAX_BLOCKS`]. Returns the good blocks from the base on (a later one that never reads back right ends them, and
/// [`Cache::settle`] serves the EDID cut there), or None without a good base block.
pub async fn read_monitor(out: &mut [u8; MAX_LEN]) -> Option<usize> {
    *out = [0; MAX_LEN];
    if !read_block(0, &mut out[..BLOCK]).await {
        return None;
    }
    let mut want = declared_blocks(&out[..BLOCK], None).min(MAX_BLOCKS);
    let mut good = 1;
    while good < want {
        if !read_block(good, &mut out[good * BLOCK..(good + 1) * BLOCK]).await {
            break;
        }
        if good == 1 {
            want = declared_blocks(&out[..BLOCK], Some(&out[BLOCK..2 * BLOCK])).min(MAX_BLOCKS);
        }
        good += 1;
    }
    Some(good)
}
