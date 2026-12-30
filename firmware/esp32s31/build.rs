//! Embeds the AT32F405 firmware (software.md §4.9), as the RP2354B's build script does.

use std::path::PathBuf;

#[path = "../common/build/at32.rs"]
mod at32;

fn main() {
    println!("cargo:rerun-if-changed=../common/build/at32.rs");
    at32::embed(&PathBuf::from(std::env::var_os("OUT_DIR").unwrap()));
}
