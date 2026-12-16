//! The ROM's printf into the module's log: the Bluetooth controller's own lines, its asserts among them, which say
//! where it stopped only there. Shared by the ESP32 and the ESP32-C3 firmware (on the C3 since 0.1.79: its controller
//! asserted right after a pairing, 2026-12-16, and the panic said only `assert_wrapper called`).

use crate::log;

unsafe extern "C" {
    /// The ROM's printf's character output.
    fn ets_install_putc1(putc: unsafe extern "C" fn(core::ffi::c_char));
}

/// What the ROM's printf prints once the link has UART0: the Bluetooth controller's own lines, its asserts among them
/// ("ASSERT_PARAM(%d %d), in %s at line %d", then it stops), which on UART0 would only be noise on the link. Kept in
/// RTC fast RAM, a reset doesn't clear it: [`run`] sends its lines to the log as they come, and the next start
/// what the last run had no time for (2026-11-25: the controller asserted in its page scan, and said where only on
/// UART0).
#[repr(C)]
struct RomOut {
    magic: u32,
    /// Bytes printed, and how many of them went to the log.
    head: u32,
    logged: u32,
    buf: [u8; ROM_OUT_LEN],
}
const ROM_OUT_LEN: usize = 512;
const ROM_OUT_MAGIC: u32 = u32::from_le_bytes(*b"ROM!");

/// [`RomOut`]'s room, as words (what esp-hal keeps across a reset).
#[esp_hal::ram(unstable(rtc_fast, persistent))]
static mut ROM_OUT_WORDS: [u32; 3 + ROM_OUT_LEN / 4] = [0; 3 + ROM_OUT_LEN / 4];

/// [`ROM_OUT_WORDS`] as the [`RomOut`] it holds (the same size and alignment, all of it plain bytes).
fn rom_out_ptr() -> *mut RomOut {
    const { assert!(core::mem::size_of::<RomOut>() == 4 * (3 + ROM_OUT_LEN / 4)) };
    (&raw mut ROM_OUT_WORDS).cast::<RomOut>()
}
/// The ROM's printf goes to [`RomOut`] (not UART0) from here on.
pub static HOOKED: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// The ROM's printf's character output from [`hook`] on (in IRAM: the controller's interrupt prints).
#[esp_hal::ram]
unsafe extern "C" fn rom_putc(c: core::ffi::c_char) {
    // SAFETY: a byte and a counter in RAM; two printers at once may mix their bytes, nothing worse.
    unsafe {
        let r = rom_out_ptr();
        let head = (*r).head;
        (*r).buf[head as usize % ROM_OUT_LEN] = c as u8;
        (*r).head = head.wrapping_add(1);
    }
}

/// The lines of [`RomOut`] not yet logged, each with `prefix`; `all`: the last one too, without its line end.
fn log_rom_out(prefix: &str, all: bool) {
    // SAFETY: read by this task alone; `rom_putc` only appends.
    let r = unsafe { &mut *rom_out_ptr() };
    let head = unsafe { core::ptr::read_volatile(&r.head) };
    if head.wrapping_sub(r.logged) as usize > ROM_OUT_LEN {
        r.logged = head.wrapping_sub(ROM_OUT_LEN as u32);
    }
    let mut line: heapless::String<100> = heapless::String::new();
    let mut at = r.logged;
    while at != head {
        let c = r.buf[at as usize % ROM_OUT_LEN];
        at = at.wrapping_add(1);
        if c == b'\n' || line.len() == line.capacity() {
            if !line.trim().is_empty() {
                log::line(format_args!("{prefix}{}", line.trim_end()));
            }
            line.clear();
            r.logged = at;
            if c == b'\n' {
                continue;
            }
        }
        if c != b'\r' {
            let _ = line.push(if c.is_ascii_graphic() || c == b' ' { c as char } else { '?' });
        }
    }
    if all {
        if !line.trim().is_empty() {
            log::line(format_args!("{prefix}{}", line.trim_end()));
        }
        r.logged = head;
    }
}

/// The ROM's printf into [`RomOut`], after the lines the last run left there went to the log.
pub fn hook() {
    // SAFETY: at start, before anything prints through the hook.
    let r = unsafe { &mut *rom_out_ptr() };
    if r.magic == ROM_OUT_MAGIC && r.head != r.logged {
        log_rom_out("before the restart, the controller printed: ", true);
    }
    r.magic = ROM_OUT_MAGIC;
    r.head = 0;
    r.logged = 0;
    // SAFETY: a function that stays.
    unsafe { ets_install_putc1(rom_putc) };
    HOOKED.store(true, core::sync::atomic::Ordering::Relaxed);
}

/// [`RomOut`]'s lines into the log as they come.
#[embassy_executor::task]
pub async fn run() {
    loop {
        embassy_time::Timer::after_millis(200).await;
        log_rom_out("controller: ", false);
    }
}
