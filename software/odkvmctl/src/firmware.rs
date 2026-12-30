//! The firmware that ships with the host software, and the file each way of installing takes (software.md §9
//! "Firmware page").
//!
//! - **Bundled** ([`bundled`]): the packages carry the release's `kvm-rp2354.bin`, its module images
//!   (`kvm-module-esp32c3.bin`, `kvm-module-esp32.bin`), `kvm-rp2354.uf2` and `kvm-first.uf2`, in `/usr/share/opendyn-kvm/firmware` (Linux) or in `firmware\` next to the programs
//!   (Windows).
//!   `OPENDYN_FIRMWARE` names another folder; programs run from a build tree (`target/...`) take its `dist/`.
//! - **The ESP32-S31 port** (hardware 2.x, experimental, in no release) takes `kvm-esp32s31.bin`, over a PC port only:
//!   its Bluetooth is on the same chip, so no module image follows, and its boot ROM has no drive (a new board:
//!   `espflash`, DEVELOPMENT.md).
//! - **A path** is one of those files, or a folder holding them. Over a PC port the KVM gets an image ([`for_pc`]: a
//!   `.bin` or an update UF2; a folder's `kvm-rp2354.bin`). The boot ROM's drive gets the UF2 its board takes
//!   ([`for_bootloader`]): a KVM an update UF2 (made from the `.bin` if need be), a new board `kvm-first.uf2`, taken
//!   from the same folder when the path names another file of the release. The Bluetooth module's firmware
//!   ([`module_for`]) is the release folder's image for the module's chip (`Status.bt_chip`: [`module_bin`]), streamed
//!   over a PC port after the RP2354B's.
//! - **On the web** ([`web`]): the page's release (`kvm-rp2354.bin` and the module images) is fetched beside the app
//!   and kept in memory; it stands in for a folder named [`web::FOLDER`], the bundled firmware there, so the
//!   functions here read it like files.

use std::path::{Path, PathBuf};

use kvm_proto::link::bt::Chip;
use kvm_proto::modimage;

use crate::{fl, image};

pub const UPDATE_BIN: &str = "kvm-rp2354.bin";
/// The ESP32-S31 port's image (hardware 2.x).
pub const S31_BIN: &str = "kvm-esp32s31.bin";
/// The module images, one per chip ([`module_bin`]).
pub const MODULE_BINS: [&str; 2] = ["kvm-module-esp32c3.bin", "kvm-module-esp32.bin"];
pub const UPDATE_UF2: &str = "kvm-rp2354.uf2";
pub const FIRST_UF2: &str = "kvm-first.uf2";

/// A firmware file chosen for installing, and checked to be a KVM's firmware.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chosen {
    /// The file it came from.
    pub file: PathBuf,
    /// The firmware version, and the hardware major version it is for.
    pub version: u32,
    pub hw_major: u8,
    /// What to send: the image (PC port) or the UF2 (boot ROM's drive).
    pub data: Vec<u8>,
}

/// The firmware folder that shipped with these programs, if there is one.
#[cfg(not(target_arch = "wasm32"))]
pub fn bundled() -> Option<PathBuf> {
    let env = std::env::var_os("OPENDYN_FIRMWARE").map(PathBuf::from);
    let exe = std::env::current_exe().ok().and_then(|e| e.canonicalize().ok());
    env.into_iter().chain(exe.iter().flat_map(|e| bundle_dirs(e))).find(|d| d.join(UPDATE_BIN).is_file())
}

/// The page's release, once fetched ([`web::load`]).
#[cfg(target_arch = "wasm32")]
pub fn bundled() -> Option<PathBuf> {
    web::loaded().then(|| PathBuf::from(web::FOLDER))
}

/// Where a release's firmware lies for the executable `exe`: next to it (Windows), in the `share` beside its `bin`
/// (Linux packages), in the app bundle's `Resources` beside its `MacOS` (macOS), or in a build tree's `dist/`
/// (`target/<profile>/`, `target/<triple>/<profile>/`).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn bundle_dirs(exe: &Path) -> Vec<PathBuf> {
    let Some(dir) = exe.parent() else { return Vec::new() };
    let mut out = vec![dir.join("firmware")];
    if let Some(prefix) = dir.parent() {
        out.push(prefix.join("share").join("opendyn-kvm").join("firmware"));
        out.push(prefix.join("Resources").join("firmware"));
    }
    if let Some(root) =
        dir.ancestors().take(3).find(|a| a.file_name().is_some_and(|n| n == "target")).and_then(Path::parent)
    {
        out.push(root.join("dist"));
    }
    out
}

fn read(file: &Path) -> Result<Vec<u8>, String> {
    #[cfg(target_arch = "wasm32")]
    let r = web::read(file);
    #[cfg(not(target_arch = "wasm32"))]
    let r = std::fs::read(file);
    r.map_err(|e| fl!("fw-read", file = file.display().to_string(), error = e.to_string()))
}

fn is_file(p: &Path) -> bool {
    #[cfg(target_arch = "wasm32")]
    return web::read(p).is_ok();
    #[cfg(not(target_arch = "wasm32"))]
    return p.is_file();
}

fn is_dir(p: &Path) -> bool {
    #[cfg(target_arch = "wasm32")]
    return p == Path::new(web::FOLDER);
    #[cfg(not(target_arch = "wasm32"))]
    return p.is_dir();
}

/// The first of `names` in `dir`.
fn in_folder(dir: &Path, names: &[&str]) -> Result<PathBuf, String> {
    names
        .iter()
        .map(|n| dir.join(n))
        .find(|p| is_file(p))
        .ok_or_else(|| fl!("fw-not-in-folder", name = names[0], folder = dir.display().to_string()))
}

/// Whether `file` is a first-install UF2 (absolute addresses).
fn is_first(file: &Path) -> bool {
    read(file).is_ok_and(|b| image::uf2_family(&b) == Some(image::UF2_FAMILY_ABSOLUTE))
}

/// The files of a release that hold the image for a KVM of hardware `hw`, the first choice first.
fn update_files(hw: u32) -> &'static [&'static str] {
    if image::image_major(hw) == kvm_proto::HARDWARE_VERSION_2.0 { &[S31_BIN] } else { &[UPDATE_BIN, UPDATE_UF2] }
}

/// The image to send over a PC port to a KVM of hardware `hw`: `path` (a `.bin` or an update UF2), or a folder's for
/// that hardware. The caller checks it against the KVM's hardware ([`image::check_hardware`]).
pub fn for_pc(path: &Path, hw: u32) -> Result<Chosen, String> {
    let file = if is_dir(path) {
        in_folder(path, update_files(hw))?
    } else if is_first(path) {
        // The first-install UF2 is for the boot ROM; over a PC port its folder's image.
        path.parent().map(|d| in_folder(d, update_files(hw))).ok_or_else(|| fl!("img-uf2-partition-table"))??
    } else {
        path.to_path_buf()
    };
    let image = image::update_image(&read(&file)?)?;
    let (version, hw_major) = image::check_image(&image)?;
    Ok(Chosen { file, version, hw_major, data: image })
}

/// The UF2 for the boot ROM's drive: `first` (a new board): the first-install UF2 (`path`, or its folder's);
/// otherwise an update UF2 (`path`, its folder's, or made from the `.bin`).
pub fn for_bootloader(path: &Path, first: bool) -> Result<Chosen, String> {
    let dir = if is_dir(path) { path } else { path.parent().unwrap_or(Path::new(".")) };
    if first {
        let file = if !is_dir(path) && is_first(path) { path.to_path_buf() } else { in_folder(dir, &[FIRST_UF2])? };
        let data = read(&file)?;
        let (version, hw_major) = image::check_image(&image::first_image(&data)?)?;
        return Ok(Chosen { file, version, hw_major, data });
    }
    let file =
        if is_dir(path) || is_first(path) { in_folder(dir, &[UPDATE_UF2, UPDATE_BIN])? } else { path.to_path_buf() };
    let bytes = read(&file)?;
    let image = image::update_image(&bytes)?;
    let (version, hw_major) = image::check_image(&image)?;
    let data = if image::is_uf2(&bytes) { bytes } else { image::update_uf2(&image) };
    Ok(Chosen { file, version, hw_major, data })
}

/// The file name of `chip`'s module image. A chip not known yet is taken for an ESP32-C3: the module of every KVM
/// before the ESP32 (a module whose `Hello` says no chip runs the ESP32-C3's firmware).
pub fn module_bin(chip: Chip) -> String {
    let chip = if chip == Chip::Unknown { Chip::Esp32C3 } else { chip };
    format!("kvm-module-{}.bin", chip.name())
}

/// The Bluetooth module's firmware of a release for one chip (`kvm-module-<chip>.bin`, `kvm_proto::modimage`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Module {
    pub file: PathBuf,
    pub version: u32,
    pub chip: Chip,
    pub data: Vec<u8>,
}

/// Whether a KVM of hardware `hw` has a Bluetooth module with firmware of its own (the ESP32-S31 port's Bluetooth is in
/// its image).
pub fn has_module(hw: u32) -> bool {
    image::image_major(hw) != kvm_proto::HARDWARE_VERSION_2.0
}

/// The Bluetooth module's firmware for `chip` of the release at `path` (any of its files, or its folder; a module
/// image named is taken as it is), checked to be one; None if the release has none for that chip, or if a KVM of
/// hardware `hw` has no module.
pub fn module_for(path: &Path, hw: u32, chip: Chip) -> Result<Option<Module>, String> {
    if !has_module(hw) {
        return Ok(None);
    }
    let name = module_bin(chip);
    let file = if is_dir(path) {
        path.join(&name)
    } else if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| MODULE_BINS.contains(&n)) {
        path.to_path_buf()
    } else {
        path.parent().unwrap_or(Path::new(".")).join(&name)
    };
    if !is_file(&file) {
        return Ok(None);
    }
    let data = read(&file)?;
    let h = modimage::check(&data).ok_or_else(|| fl!("fw-module-damaged", file = file.display().to_string()))?;
    Ok(Some(Module { file, version: h.version, chip: Chip::from_u8(h.chip), data }))
}

/// The version and hardware major version of the firmware at `path` (any of the release's files, or its folder) that a
/// KVM of hardware `hw` would get.
pub fn describe(path: &Path, hw: u32) -> Result<(u32, u8), String> {
    for_pc(path, hw).or_else(|e| for_bootloader(path, true).map_err(|_| e)).map(|c| (c.version, c.hw_major))
}

/// The page's release in a browser (the web build): the files the page names (`OPENDYN_FIRMWARE_URL`, set by the
/// page; published beside the app's WebAssembly, so that both change together), fetched once as the app starts and
/// kept here. A page without that address (the simulator's) fetches nothing and has no bundled firmware.
#[cfg(target_arch = "wasm32")]
pub mod web {
    use std::path::Path;
    use std::sync::Mutex;

    /// The folder the files stand in, as the Firmware page shows it.
    pub const FOLDER: &str = "firmware";

    static FILES: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());

    /// Whether the page's release is here.
    pub fn loaded() -> bool {
        !FILES.lock().unwrap().is_empty()
    }

    /// One of the files, by its path in [`FOLDER`].
    pub(super) fn read(file: &Path) -> std::io::Result<Vec<u8>> {
        let name = file
            .strip_prefix(FOLDER)
            .ok()
            .and_then(|n| n.to_str())
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))?;
        let files = FILES.lock().unwrap();
        let found = files.iter().find(|(n, _)| n == name).map(|(_, d)| d.clone());
        found.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
    }

    /// Fetches the page's release, if it names one: the RP2354B's image, which must be this app's version (the host
    /// software and the firmware speak one protocol), the ESP32-S31 port's and each chip's module image of the same
    /// version. `done` runs once they are here.
    pub async fn load(done: impl Fn()) {
        let fetch = |name: &'static str| async move {
            match crate::webio::fetch_firmware(name).await {
                Ok(d) => d,
                Err(e) => {
                    crate::webio::console_warn(&format!("firmware {name}: {e}"));
                    None
                }
            }
        };
        let Some(rp) = fetch(super::UPDATE_BIN).await else { return };
        let version = kvm_proto::rpimage::fw_id(&rp).map(|(v, _)| v);
        if version != Some(crate::sim::FW_VERSION) {
            crate::webio::console_warn(&format!("firmware {}: not this app's version", super::UPDATE_BIN));
            return;
        }
        let mut files = vec![(super::UPDATE_BIN.to_string(), rp)];
        if let Some(d) = fetch(super::S31_BIN).await {
            if kvm_proto::rpimage::fw_id(&d).map(|(v, _)| v) == version {
                files.push((super::S31_BIN.to_string(), d));
            } else {
                crate::webio::console_warn(&format!("firmware {}: not this app's version", super::S31_BIN));
            }
        }
        for name in super::MODULE_BINS {
            if let Some(d) = fetch(name).await {
                if kvm_proto::modimage::check(&d).is_some_and(|h| h.version == crate::sim::FW_VERSION) {
                    files.push((name.to_string(), d));
                } else {
                    crate::webio::console_warn(&format!("firmware {name}: not this app's version"));
                }
            }
        }
        *FILES.lock().unwrap() = files;
        done();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::tests::{firmware, first_uf2, s31_firmware};

    const HW: u32 = 0x00_15_00;
    const HW2: u32 = 0x02_00_00;

    struct Release(PathBuf);

    impl Release {
        /// A release folder with the given files, from the test firmware.
        fn new(name: &str, files: &[&str]) -> Release {
            let dir = std::env::temp_dir().join(format!("odkvmctl-fw-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let fw = firmware();
            for f in files {
                let data = match *f {
                    UPDATE_BIN => fw.clone(),
                    S31_BIN => s31_firmware(),
                    UPDATE_UF2 => image::update_uf2(&fw),
                    FIRST_UF2 => first_uf2(&fw),
                    _ => unreachable!(),
                };
                std::fs::write(dir.join(f), data).unwrap();
            }
            Release(dir)
        }
    }

    impl Drop for Release {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_pc_port_takes_the_image() {
        let r = Release::new("pc", &[UPDATE_BIN, UPDATE_UF2, FIRST_UF2]);
        let fw = firmware();
        for path in [r.0.clone(), r.0.join(UPDATE_BIN), r.0.join(UPDATE_UF2), r.0.join(FIRST_UF2)] {
            let c = for_pc(&path, HW).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            assert_eq!((&c.data[..fw.len()], c.version, c.hw_major), (&fw[..], 0x100, 0), "{}", path.display());
        }
        assert_eq!(for_pc(&r.0, HW).unwrap().file, r.0.join(UPDATE_BIN));
        assert_eq!(describe(&r.0, HW), Ok((0x100, 0)));
        assert!(for_pc(&r.0, HW2).unwrap_err().contains(S31_BIN), "a release without the ESP32-S31 port's image");
    }

    #[test]
    fn each_board_takes_its_own_image_from_one_folder() {
        let r = Release::new("boards", &[UPDATE_BIN, S31_BIN]);
        for (hw, name) in [(0x00_0C_00, UPDATE_BIN), (HW, UPDATE_BIN), (0x01_00_00, UPDATE_BIN), (HW2, S31_BIN)] {
            let c = for_pc(&r.0, hw).unwrap();
            assert_eq!(c.file, r.0.join(name));
            assert_eq!(image::check_hardware(c.version, c.hw_major, hw), Ok(()));
        }
        // A file named is taken as it is, and the check refuses it.
        let c = for_pc(&r.0.join(UPDATE_BIN), HW2).unwrap();
        assert!(image::check_hardware(c.version, c.hw_major, HW2).is_err());
        // The ESP32-S31 port has no module, whatever chip its status names.
        assert_eq!(module_for(&r.0, HW2, Chip::Unknown), Ok(None));
    }

    #[test]
    fn the_boot_rom_takes_the_uf2_its_board_wants() {
        let r = Release::new("rom", &[UPDATE_BIN, FIRST_UF2]);
        // A KVM: an update UF2, made from the .bin when the release has none.
        for path in [r.0.clone(), r.0.join(UPDATE_BIN), r.0.join(FIRST_UF2)] {
            let c = for_bootloader(&path, false).unwrap();
            assert_eq!(c.file, r.0.join(UPDATE_BIN));
            assert_eq!(image::uf2_family(&c.data), Some(image::UF2_FAMILY_RP2350_ARM_S));
            assert_eq!(c.data, image::update_uf2(&firmware()));
        }
        // A new board: the first-install UF2, whichever of the release's files was picked.
        for path in [r.0.clone(), r.0.join(UPDATE_BIN), r.0.join(FIRST_UF2)] {
            let c = for_bootloader(&path, true).unwrap();
            assert_eq!((c.file, c.version), (r.0.join(FIRST_UF2), 0x100));
        }
    }

    #[test]
    fn a_new_board_needs_the_first_install_uf2() {
        let r = Release::new("nofirst", &[UPDATE_BIN]);
        let e = for_bootloader(&r.0.join(UPDATE_BIN), true).unwrap_err();
        assert!(e.contains(FIRST_UF2), "{e}");
        let empty = Release::new("empty", &[]);
        assert!(for_pc(&empty.0, HW).unwrap_err().contains(UPDATE_BIN));
    }

    #[test]
    fn bundled_firmware_is_looked_for_beside_the_programs() {
        let dirs = |exe: &str| bundle_dirs(Path::new(exe));
        assert_eq!(
            dirs("/usr/bin/opendyn-kvm")[..2],
            [PathBuf::from("/usr/bin/firmware"), PathBuf::from("/usr/share/opendyn-kvm/firmware")]
        );
        let app = "/Applications/OpenDynKVM.app/Contents/MacOS/opendyn-kvm";
        assert!(dirs(app).contains(&PathBuf::from("/Applications/OpenDynKVM.app/Contents/Resources/firmware")));
        assert!(dirs("/home/me/kvm/target/debug/opendyn-kvm").contains(&PathBuf::from("/home/me/kvm/dist")));
        assert!(
            dirs("/home/me/kvm/target/x86_64-pc-windows-gnu/release/opendyn-kvm.exe")
                .contains(&PathBuf::from("/home/me/kvm/dist"))
        );
    }
}
