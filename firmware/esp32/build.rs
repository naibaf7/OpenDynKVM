//! Refuses any compiler but the one this firmware is tested with. `rust-toolchain.toml` can only name the Xtensa
//! toolchain (`esp`, whichever version espup installed), not its version.

use std::env;
use std::process::Command;

/// Espressif's Rust release, as in brackets at the end of `rustc -V`. Also in DEVELOPMENT.md, rust-toolchain.toml and
/// xtask. To change it, try the module on a chip again: built with 1.100.0.0 it never came up (2026-12-30), and an option
/// of the compiler's has broken Bluetooth pairing before (`.cargo/config.toml`).
const VERSION: &str = "1.97.0.0";

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let rustc = env::var_os("RUSTC").expect("cargo sets RUSTC");
    let out = Command::new(rustc).arg("-V").output().expect("rustc -V");
    let found = String::from_utf8_lossy(&out.stdout);
    if !found.trim_end().ends_with(&format!("({VERSION})")) {
        println!(
            "cargo::error=this firmware is built with Xtensa Rust {VERSION}, not {}: espup install --targets esp32 \
             --toolchain-version {VERSION}",
            found.trim()
        );
    }
}
