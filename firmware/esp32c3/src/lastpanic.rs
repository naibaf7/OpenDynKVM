//! The last panic's place and message, kept across the reset it ends in (RTC fast RAM is not cleared by it): its line
//! can't get out before the reset, so the next start says it (`odkvmctl device log`). Also the ESP32-S31's
//! (`firmware/esp32s31`).

use core::fmt::{self, Write};
use core::panic::PanicInfo;

use heapless::String;

const LEN: usize = 127;
/// Magic, length, text.
#[esp_hal::ram(unstable(rtc_fast, persistent))]
static mut LAST_PANIC: [u8; 5 + LEN] = [0; 5 + LEN];
const MAGIC: [u8; 4] = *b"PNC!";

/// Takes what fits and drops the rest (a dependency's path alone is longer than the room).
struct Cut<'a>(&'a mut String<LEN>);

impl Write for Cut<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        for c in s.chars() {
            if self.0.push(c).is_err() {
                break;
            }
        }
        Ok(())
    }
}

/// For the panic handler, which restarts the chip next.
pub fn keep(info: &PanicInfo) {
    let mut text: String<LEN> = String::new();
    let mut w = Cut(&mut text);
    // The end of the file's path (the crate and file), the line, then the message.
    if let Some(l) = info.location() {
        let file = l.file();
        let mut from = file.len().saturating_sub(48);
        while !file.is_char_boundary(from) {
            from += 1;
        }
        let _ = write!(w, "{}:{}: ", &file[from..], l.line());
    }
    let _ = write!(w, "{}", info.message());
    // SAFETY: nothing else runs any more; the reset follows.
    let kept = unsafe { &mut *core::ptr::addr_of_mut!(LAST_PANIC) };
    kept[..4].copy_from_slice(&MAGIC);
    kept[4] = text.len() as u8;
    kept[5..5 + text.len()].copy_from_slice(text.as_bytes());
}

/// The message of the panic the last run ended in, once (it is cleared).
pub fn take() -> Option<String<LEN>> {
    // SAFETY: read and cleared at start, before anything else runs.
    let kept = unsafe { &mut *core::ptr::addr_of_mut!(LAST_PANIC) };
    if kept[..4] != MAGIC {
        return None;
    }
    kept[..4].fill(0);
    let len = (kept[4] as usize).min(LEN);
    String::try_from(core::str::from_utf8(&kept[5..5 + len]).unwrap_or("(unreadable)")).ok()
}
