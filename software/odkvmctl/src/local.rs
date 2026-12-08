//! Settings of this computer, not of the KVM: the window's appearance and language, the monitors whose inputs follow
//! the KVM, and the switch boxes on this computer's own USB (software.md §9 "Local settings"). Everything the KVM
//! itself does is in its own flash, shared by its PCs; this is what differs per computer and user.
//!
//! - **Where:** one JSON file in the user's configuration directory: `$XDG_CONFIG_HOME/opendyn-kvm/settings.json`
//!   (`~/.config/...` when unset, or not an absolute path as the XDG spec requires) on Linux,
//!   `%APPDATA%\OpenDynKVM\settings.json` on Windows (the roaming profile: the theme and language follow the user,
//!   and a monitor binding only applies to the monitor with that id, so it is harmless on another computer),
//!   `~/Library/Application Support/OpenDynKVM/settings.json` on macOS. Start at login is kept where each system
//!   looks for it instead ([`crate::autostart`]).
//! - **Who writes:** the window (`opendyn-kvm`), one copy per user, as each setting changes; the command line reads
//!   the language, and writes the settings of a box on this computer's USB (`odkvmctl box set usbN …`). A change is a
//!   click or a command, so the whole file is written each time.
//! - **How:** to a temporary file, flushed to disk, then renamed over the old one: a crash or power cut leaves either
//!   file whole, never half of one or an empty one. On Windows the rename is tried again for a moment when it fails, as
//!   it does while a virus scanner or the search indexer holds the file.
//! - **Reading:** a missing file means the defaults. Fields this version doesn't know are ignored and missing ones
//!   take their defaults, and so does a theme or monitor mode it doesn't know (one written by a newer version). A file
//!   that still doesn't parse (edited by hand, say) also gives the defaults, but is first copied to
//!   `settings.json.unreadable`, so the next save doesn't lose it.

use std::collections::BTreeMap;
use std::io;
#[cfg(not(target_arch = "wasm32"))]
use std::path::Path;
use std::path::PathBuf;

use kvm_proto::ctrl::{BOX_INPUTS, BoxSetting, Host, MAX_PROFILES, PCS, Pc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
    /// Follow the system's dark or light mode; also what a theme this version doesn't know reads as (last, as serde
    /// wants the catch-all).
    #[default]
    #[serde(other)]
    System,
}

/// What a monitor does while a KVM profile is active.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DisplayMode {
    /// Shows the active PC, or the Bluetooth host that has the input if it has an input of its own here.
    Follow,
    /// Stays on PC1's (PC2's, PC3's, PC4's) input, whichever PC is active.
    Pc1,
    Pc2,
    Pc3,
    Pc4,
    /// Left alone; also what a mode this version doesn't know reads as (last, as serde wants the catch-all).
    #[default]
    #[serde(other)]
    Off,
}

impl DisplayMode {
    /// In the order the page offers them: the PCs as the rear panel has them ([`Pc::PANEL`]).
    pub const ALL: [DisplayMode; 6] =
        [DisplayMode::Follow, DisplayMode::Pc1, DisplayMode::Pc3, DisplayMode::Pc4, DisplayMode::Pc2, DisplayMode::Off];

    /// The PC it stays on, if it is one of those.
    pub const fn pc(self) -> Option<Pc> {
        match self {
            DisplayMode::Pc1 => Some(Pc::Pc1),
            DisplayMode::Pc2 => Some(Pc::Pc2),
            DisplayMode::Pc3 => Some(Pc::Pc3),
            DisplayMode::Pc4 => Some(Pc::Pc4),
            _ => None,
        }
    }
}

/// A monitor whose input follows the KVM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayBinding {
    /// `ddc::Display::id`.
    pub id: String,
    pub name: String,
    /// The input (MCCS VCP 0x60 value) that shows PC1, PC2, PC3, PC4 ([`Pc::index`]; a shorter list: none for the
    /// rest): how the monitor is wired.
    pub inputs: Vec<Option<u16>>,
    /// What it does in each of the KVM's profiles, from profile 0 (a profile past the list leaves it alone).
    pub profiles: Vec<DisplayMode>,
    /// Optional: the input that shows a Bluetooth host (a laptop or tablet wired to the monitor too), by the host's
    /// address (`BtHostView::address`). A host without one leaves the monitor on the PC.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bt_inputs: BTreeMap<String, u16>,
}

/// What the KVM is doing, as far as the monitors care: the active PC ([`Pc::index`]), the Bluetooth host that has the
/// input (its address; None: the PC has it), the active profile; and for the switch boxes on this computer's USB
/// ([`crate::direct`]) what they show.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KvmState {
    pub pc: usize,
    pub bt: Option<String>,
    pub profile: usize,
    pub boxes: BoxFollow,
}

/// What the switch boxes on this computer's USB follow: the host with the input (None: not known yet), its colour on
/// the KVM's LEDs at their brightness, and the hosts the KVM can select now (a box's button goes to the next of them).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BoxFollow {
    pub host: Option<Host>,
    pub led: [u8; 3],
    pub selectable: Vec<Host>,
}

impl DisplayBinding {
    /// The input that shows PC `pc` (an index), if it is set.
    pub fn input(&self, pc: usize) -> Option<u16> {
        self.inputs.get(pc).copied().flatten()
    }

    /// Sets the input that shows PC `pc`.
    pub fn input_mut(&mut self, pc: usize) -> &mut Option<u16> {
        if self.inputs.len() <= pc {
            self.inputs.resize(pc + 1, None);
        }
        &mut self.inputs[pc]
    }

    /// The input the monitor should show in state `s`; None: leave it.
    pub fn target(&self, s: &KvmState) -> Option<u16> {
        let host = s.bt.as_ref().and_then(|a| self.bt_inputs.get(a)).copied();
        match self.profiles.get(s.profile).copied().unwrap_or_default() {
            DisplayMode::Off => None,
            DisplayMode::Follow => host.or(self.input(s.pc)),
            m => m.pc().and_then(|pc| self.input(pc.index())),
        }
    }
}

/// A switch box on this computer's own USB (direct mode, [`crate::direct`]): which host each of its video inputs is,
/// and whether a switch retrains the link. A box the KVM masters keeps these in the KVM instead (`ConfigValue::Box`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalBox {
    /// Its UID, hexadecimal.
    pub uid: String,
    /// Inputs A, B, C: a host as the command line writes it (`pc1`, `host2`), or none.
    pub inputs: Vec<Option<String>>,
    #[serde(default = "yes")]
    pub retrain: bool,
}

fn yes() -> bool {
    true
}

impl LocalBox {
    pub fn new(s: &BoxSetting) -> Self {
        LocalBox {
            uid: s.uid.iter().map(|b| format!("{b:02x}")).collect(),
            inputs: s.inputs.iter().map(|h| h.map(crate::names::host_name)).collect(),
            retrain: s.retrain,
        }
    }

    /// As the box logic takes it (`kvm_core::boxes`); None for a UID that doesn't parse.
    pub fn setting(&self) -> Option<BoxSetting> {
        let mut uid = [0u8; kvm_proto::ext::UID_LEN];
        if self.uid.len() != 2 * uid.len() || !self.uid.is_ascii() {
            return None;
        }
        for (i, b) in uid.iter_mut().enumerate() {
            *b = u8::from_str_radix(&self.uid[2 * i..2 * i + 2], 16).ok()?;
        }
        let mut s = BoxSetting { uid, inputs: [None; BOX_INPUTS], retrain: self.retrain };
        for (slot, name) in s.inputs.iter_mut().zip(&self.inputs) {
            *slot = name.as_deref().and_then(crate::names::parse_host);
        }
        Some(s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Local {
    pub theme: Theme,
    pub displays: Vec<DisplayBinding>,
    /// The language of the window and the command line (`i18n::LANGUAGES`); None: the system's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Screen hop: the window places this computer's cursor where the KVM's pointer is, on the screens the system
    /// lets it (`crate::placer`, Windows and macOS). On unless turned off: running the window is the choice.
    pub place_cursor: bool,
    /// The user's names for a device's controls (the mapping editor: a gamepad's extra buttons), by the device's
    /// identity (`Controls::identity`, hexadecimal) and the control's position (`kvm_map::pos`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub control_names: BTreeMap<String, BTreeMap<u16, String>>,
    /// How the mapping editor draws a gamepad, where the user chose (`kvm_core::pads::Style::name`), by the device's
    /// identity as for `control_names` (`none`: the picture without a device).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pad_styles: BTreeMap<String, String>,
    /// The mapping editor's keyboard picture: its physical shape (`kvm_hid::layouts::Physical::name`); None: the one
    /// this computer's keyboard layout comes with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyboard: Option<String>,
    /// The switch boxes on this computer's USB that have settings of their own.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub boxes: Vec<LocalBox>,
}

impl Default for Local {
    fn default() -> Self {
        Local {
            theme: Theme::default(),
            displays: Vec::new(),
            language: None,
            place_cursor: true,
            control_names: BTreeMap::new(),
            pad_styles: BTreeMap::new(),
            keyboard: None,
            boxes: Vec::new(),
        }
    }
}

impl Local {
    /// The settings of the boxes on this computer's USB, as the box logic takes them.
    pub fn box_settings(&self) -> Vec<BoxSetting> {
        self.boxes.iter().filter_map(LocalBox::setting).collect()
    }

    /// Stores box `s`'s settings (by its UID).
    pub fn set_box(&mut self, s: &BoxSetting) {
        let entry = LocalBox::new(s);
        match self.boxes.iter_mut().find(|b| b.uid == entry.uid) {
            Some(b) => *b = entry,
            None => self.boxes.push(entry),
        }
    }

    pub fn binding_mut(&mut self, id: &str, name: &str) -> &mut DisplayBinding {
        match self.displays.iter().position(|b| b.id == id) {
            Some(i) => &mut self.displays[i],
            None => {
                let b = DisplayBinding {
                    id: id.into(),
                    name: name.into(),
                    inputs: vec![None; PCS],
                    profiles: vec![DisplayMode::Off; MAX_PROFILES],
                    bt_inputs: BTreeMap::new(),
                };
                self.displays.push(b);
                self.displays.last_mut().unwrap()
            }
        }
    }
}

/// The XDG configuration directory (Linux and other Unix): `$XDG_CONFIG_HOME` if it is an absolute path, else
/// `~/.config`. Also where the autostart entry goes.
#[cfg(not(windows))]
pub fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|d| d.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}

pub fn path() -> Option<PathBuf> {
    #[cfg(windows)]
    let dir = std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join("OpenDynKVM"));
    #[cfg(target_os = "macos")]
    let dir = std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/OpenDynKVM"));
    #[cfg(not(any(windows, target_os = "macos")))]
    let dir = config_home().map(|c| c.join("opendyn-kvm"));
    dir.map(|d| d.join("settings.json"))
}

pub fn load() -> Local {
    #[cfg(target_arch = "wasm32")]
    return web::load();
    #[cfg(not(target_arch = "wasm32"))]
    path().map(|p| load_from(&p)).unwrap_or_default()
}

/// Written to a temporary file, flushed, and renamed over the old one (see the module documentation).
pub fn save(l: &Local) -> io::Result<()> {
    #[cfg(target_arch = "wasm32")]
    return web::save(l);
    #[cfg(not(target_arch = "wasm32"))]
    {
        let p = path().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no configuration directory"))?;
        save_to(&p, l)
    }
}

/// In a browser (the web build): the same JSON, in the page's local storage.
#[cfg(target_arch = "wasm32")]
mod web {
    use super::Local;
    use std::io;

    const KEY: &str = "opendyn-kvm-settings";

    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok()?
    }

    pub fn load() -> Local {
        let json = storage().and_then(|s| s.get_item(KEY).ok().flatten());
        json.and_then(|j| serde_json::from_str(&j).ok()).unwrap_or_default()
    }

    pub fn save(l: &Local) -> io::Result<()> {
        let json = serde_json::to_string(l).map_err(io::Error::other)?;
        let s = storage().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no storage in this browser"))?;
        s.set_item(KEY, &json).map_err(|_| io::Error::other("the browser's storage refused the settings"))
    }
}

/// Where a file that doesn't parse is kept.
#[cfg(not(target_arch = "wasm32"))]
fn unreadable_path(p: &Path) -> PathBuf {
    p.with_extension("json.unreadable")
}

#[cfg(not(target_arch = "wasm32"))]
fn load_from(p: &Path) -> Local {
    let bytes = match std::fs::read(p) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Local::default(),
        Err(e) => {
            eprintln!("{}: {e}; using the default settings", p.display());
            return Local::default();
        }
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|e| {
        let keep = unreadable_path(p);
        if std::fs::read(&keep).ok().as_deref() != Some(&bytes[..]) {
            match std::fs::write(&keep, &bytes) {
                Ok(()) => eprintln!(
                    "{}: {e}; using the default settings, the file is kept as {}",
                    p.display(),
                    keep.display()
                ),
                Err(w) => eprintln!("{}: {e}; using the default settings ({}: {w})", p.display(), keep.display()),
            }
        }
        Local::default()
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn save_to(p: &Path, l: &Local) -> io::Result<()> {
    use std::io::Write;
    let dir = p.parent().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no configuration directory"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = p.with_extension("json.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec_pretty(l).map_err(io::Error::other)?)?;
        // On disk before the rename makes it the file: otherwise a power cut can leave the new name on empty data.
        f.sync_all()?;
    }
    replace(&tmp, p)?;
    // The rename itself, on disk too (Unix; Windows has no handle on a directory to flush).
    #[cfg(unix)]
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// Renames `tmp` over `p`. On Windows, a virus scanner or the search indexer that has `p` open can make the rename
/// fail for a moment: tried again for up to half a second.
#[cfg(not(target_arch = "wasm32"))]
fn replace(tmp: &Path, p: &Path) -> io::Result<()> {
    let mut tries = if cfg!(windows) { 10 } else { 1 };
    loop {
        match std::fs::rename(tmp, p) {
            Err(e) if tries > 1 && e.kind() != io::ErrorKind::NotFound => {
                tries -= 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            r => return r,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A directory of its own under the system's temporary directory, removed afterwards.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let d = std::env::temp_dir().join(format!("odkvmctl-local-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            TempDir(d)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_box_on_this_computers_usb_keeps_its_hosts_by_name() {
        use kvm_proto::ctrl::{BoxSetting, Host};
        let uid = [0x42, 0x58, 0, 1, 0, 0, 0, 0, 0, 0, 0, 7];
        let mut l = Local::default();
        let b = BoxSetting { uid, inputs: [Some(Host::Pc3), None, Some(Host::Bt2)], retrain: false };
        l.set_box(&b);
        let text = serde_json::to_string(&l).unwrap();
        assert!(text.contains(r#""uid":"425800010000000000000007","inputs":["pc3",null,"host2"]"#), "{text}");
        let back: Local = serde_json::from_str(&text).unwrap();
        assert_eq!(back.box_settings(), [b]);
        // Set again: the same entry.
        l.set_box(&BoxSetting { retrain: true, ..b });
        assert_eq!(l.boxes.len(), 1);
        assert!(l.box_settings()[0].retrain);
    }

    #[test]
    fn saved_settings_load_back_and_leave_no_temporary_file() {
        let d = TempDir::new("save");
        let p = d.0.join("opendyn-kvm").join("settings.json");
        assert_eq!(load_from(&p), Local::default(), "no file yet: the defaults");
        let mut l = Local { theme: Theme::Dark, language: Some("nb".into()), ..Default::default() };
        l.binding_mut("m", "M").inputs = vec![Some(0x0F), None];
        save_to(&p, &l).unwrap();
        l.theme = Theme::Light;
        save_to(&p, &l).unwrap();
        assert_eq!(load_from(&p), l);
        let names: Vec<_> = std::fs::read_dir(p.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, ["settings.json"]);
    }

    #[test]
    fn a_file_that_does_not_parse_is_kept_before_it_can_be_overwritten() {
        let d = TempDir::new("unreadable");
        let p = d.0.join("settings.json");
        let broken = br#"{"theme": "dark", "displays": [{"id": "m", "name": "M", "inputs": [15, 17],}]}"#;
        std::fs::write(&p, broken).unwrap();
        assert_eq!(load_from(&p), Local::default());
        assert_eq!(std::fs::read(unreadable_path(&p)).unwrap(), broken);
        // The window saves its defaults over it: the original is still there.
        save_to(&p, &Local::default()).unwrap();
        assert_eq!(std::fs::read(unreadable_path(&p)).unwrap(), broken);
    }

    #[test]
    fn a_newer_versions_theme_and_monitor_modes_read_as_the_defaults() {
        let newer = r#"{"theme": "high-contrast", "window": {"width": 900},
                        "displays": [{"id": "m", "name": "M", "inputs": [15, 17],
                                      "profiles": ["follow", "pip", "pc2", "off"]}]}"#;
        let l: Local = serde_json::from_str(newer).unwrap();
        assert_eq!(l.theme, Theme::System);
        assert_eq!(l.displays[0].profiles, [DisplayMode::Follow, DisplayMode::Off, DisplayMode::Pc2, DisplayMode::Off]);
        // Profiles past the list (there are eight) leave the monitor alone.
        assert_eq!(l.displays[0].target(&KvmState { pc: 0, bt: None, profile: 6, ..Default::default() }), None);
        assert_eq!(l.displays[0].inputs, [Some(15), Some(17)], "the binding itself is kept");
        assert_eq!(l.displays[0].input(3), None, "a PC past the list has no input");
    }

    #[test]
    fn json_round_trip_and_defaults() {
        let mut l = Local { theme: Theme::Light, ..Default::default() };
        l.binding_mut("XYZ-1A2B-1", "Monitor 27").inputs = vec![Some(0x0F), Some(0x11), None, Some(0x12)];
        l.binding_mut("XYZ-1A2B-1", "Monitor 27").profiles[1] = DisplayMode::Pc2;
        assert_eq!(l.displays.len(), 1);
        let text = serde_json::to_string(&l).unwrap();
        assert!(text.contains("\"theme\":\"light\""), "{text}");
        assert_eq!(serde_json::from_str::<Local>(&text).unwrap(), l);
        // Missing fields keep their defaults.
        assert_eq!(serde_json::from_str::<Local>("{}").unwrap(), Local::default());
    }

    #[test]
    fn a_following_monitor_shows_a_bluetooth_host_only_where_it_has_an_input() {
        let mut l = Local::default();
        let b = l.binding_mut("m", "M");
        b.inputs = vec![Some(0x0F), Some(0x11)];
        b.profiles = vec![DisplayMode::Follow, DisplayMode::Pc2, DisplayMode::Off, DisplayMode::Follow];
        b.bt_inputs.insert("C4:21:3B:6E:5A:01".into(), 0x12);
        let host = |addr: &str, profile| KvmState { pc: 0, bt: Some(addr.into()), profile, ..Default::default() };
        assert_eq!(b.target(&host("C4:21:3B:6E:5A:01", 0)), Some(0x12));
        assert_eq!(b.target(&host("C4:21:3B:6E:5A:02", 0)), Some(0x0F), "no input of its own: stays on the PC");
        assert_eq!(b.target(&host("C4:21:3B:6E:5A:01", 1)), Some(0x11), "pinned to PC2");
        assert_eq!(b.target(&host("C4:21:3B:6E:5A:01", 2)), None);
        // Saved and read back; a file without hosts doesn't mention them.
        let text = serde_json::to_string(&l).unwrap();
        assert!(text.contains("\"bt_inputs\":{\"C4:21:3B:6E:5A:01\":18}"), "{text}");
        assert_eq!(serde_json::from_str::<Local>(&text).unwrap(), l);
        l.displays[0].bt_inputs.clear();
        assert!(!serde_json::to_string(&l).unwrap().contains("bt_inputs"));
    }
}
