//! The Bluetooth side's log: to the engine, which keeps the latest for `odkvmctl device log`, as the module's.

use core::fmt::Write;

use kvm_proto::link::bt::{BtMsg, LOG_MAX};

pub use crate::stacklog::stack_lines;

/// One line of the log (what doesn't fit 160 bytes is cut).
pub fn line(args: core::fmt::Arguments) {
    let mut text: heapless::String<160> = heapless::String::new();
    let _ = text.write_fmt(args);
    // In pieces of a message each, cut at a character's start.
    let mut rest = text.as_str();
    while !rest.is_empty() {
        let mut n = rest.len().min(LOG_MAX);
        while !rest.is_char_boundary(n) {
            n -= 1;
        }
        crate::link::send(&BtMsg::Log { text: &rest[..n] });
        rest = &rest[n..];
    }
}
