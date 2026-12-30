//! Puts memory.x where the linker finds it, embeds the AT32F405 firmware (software.md §4.9), and the SHA-256 of the
//! Bluetooth module's, one per chip (software.md §4.13): the host software streams the one for the module's chip through
//! to the module, and the RP2354B takes only these (`modstream.rs`). They come from `KVM_MODULE_IMAGE_ESP32C3` and
//! `KVM_MODULE_IMAGE_ESP32`, or `cargo xtask dist`'s `../esp32c3/target/.../release/kvm-module-esp32c3.bin` and
//! `../esp32/target/.../release/kvm-module-esp32.bin`; without one the firmware updates no module of that chip.

use std::{env, fs, path::PathBuf};

#[path = "../common/build/at32.rs"]
mod at32;

fn main() {
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::copy("memory.x", out.join("memory.x")).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    println!("cargo:rerun-if-changed=memory.x");
    println!("cargo:rerun-if-changed=../common/build/at32.rs");

    at32::embed(&out);
    module_hash(&out);
}

/// The SHA-256 of each Bluetooth module image (`kvm_proto::modimage`, one per chip) this firmware takes.
fn module_hash(out: &std::path::Path) {
    use sha2::Digest as _;
    let images = [
        ("ESP32C3", "../esp32c3/target/riscv32imc-unknown-none-elf/release/kvm-module-esp32c3.bin"),
        ("ESP32", "../esp32/target/xtensa-esp32-none-elf/release/kvm-module-esp32.bin"),
    ];
    let mut code = String::new();
    for (chip, default) in images {
        let var = format!("KVM_MODULE_IMAGE_{chip}");
        let path = env::var_os(&var).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(default));
        println!("cargo:rerun-if-env-changed={var}");
        println!("cargo:rerun-if-changed={}", path.display());
        let hash = match fs::read(&path) {
            Ok(file) => Some(<[u8; 32]>::from(sha2::Sha256::digest(&file))),
            Err(e) => {
                println!(
                    "cargo:warning=no Bluetooth module image for the {chip} ({}: {e}): this firmware updates no such \
                     module",
                    path.display()
                );
                None
            }
        };
        code += &format!(
            "/// SHA-256 of the {chip} module image this firmware takes (None: built without one).\npub const \
             MODULE_SHA256_{chip}: Option<[u8; 32]> = {hash:?};\n"
        );
    }
    fs::write(out.join("module_fw.rs"), code).unwrap();
}
