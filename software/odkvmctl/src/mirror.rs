//! Backups of the KVM's own settings (`odkvmctl backup` / `restore`, the Settings page's backup card): a
//! human-readable JSON copy of everything the KVM keeps, next to this computer's own `settings.json`, with dated copies
//! in `backups/` (software.md §9).
//!
//! A backup is **derived data, never written to the KVM as it is**: a restore re-applies the values that differ from
//! the KVM's, through the same requests the window and `odkvmctl config set` use, and the KVM stays the judge of what
//! it accepts. It holds the KVM's values, not its runtime (links, the active host, power), and never Bluetooth
//! pairings: those live in the module's own flash, are readable nowhere, and come back only by pairing again.
//!
//! The files are written atomically (temp file, fsync, rename) and pretty-printed. Unknown keys are ignored and missing
//! keys take their defaults, as the flash decode does; a backup of a newer `format` is refused, never half-restored,
//! while an older one is still read.
//! The browser build keeps no files: it has no backups.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use kvm_map::keymap::Dynamic;
use kvm_proto::ctrl::{
    BT_HOSTS, ConfigValue, Device, ErrorCode, MAX_ARRANGEMENTS, MAX_HOTKEYS, MAX_OVERRIDES, MAX_PROFILES, MAX_SCREENS,
    Port, Screen, caps, status_flags,
};
use serde::{Deserialize, Serialize};

use crate::Client;
use crate::client::{DeviceSlot, Error};
use crate::time::SystemTime;
use crate::{fl, keycodes, names};

/// The backup format's version; a backup of a newer one is refused by a restore, while an older one is still read.
///
/// Version 2 is the config section written as nested key-value stores (hotkeys by number, devices by name, the
/// profiles by number, hosts by slot, layouts by host and hop by setting); version 1 was the flat `name → text` map.
pub const FORMAT: u32 = 2;
/// How many dated copies of each kind are kept: the copies made on request (`kvm-settings-…`) and before firmware
/// updates (`before-flash-…`); the oldest go first. The copies made before a restore are all kept.
pub const BACKUP_KEEP: usize = 10;
/// The file names' prefixes, by [`Reason`].
const PREFIXES: [(Reason, &str); 3] = [
    (Reason::Manual, "kvm-settings"),
    (Reason::BeforeRestore, "before-restore"),
    (Reason::BeforeFlash, "before-flash"),
];

/// Who made the copy: the window or the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Window,
    #[default]
    Cli,
}

/// Why the copy was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reason {
    /// On request (a button, `odkvmctl backup`).
    #[default]
    Manual,
    /// Before a restore.
    BeforeRestore,
    /// Before a firmware update.
    BeforeFlash,
}

impl Reason {
    /// In words, for the window and `odkvmctl restore`.
    pub fn text(self) -> String {
        match self {
            Reason::Manual => fl!("backup-reason-manual"),
            Reason::BeforeRestore => fl!("backup-reason-before-restore"),
            Reason::BeforeFlash => fl!("backup-reason-before-flash"),
        }
    }

    fn prefix(self) -> &'static str {
        PREFIXES.iter().find(|(r, _)| *r == self).map_or("kvm-settings", |(_, p)| p)
    }
}

/// The KVM the copy was made from.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KvmInfo {
    /// Its serial number, as the KVM shows it.
    pub serial: String,
    /// Its firmware version (`0.1.67`).
    pub rp_fw: String,
    /// Its hardware version.
    pub hw: String,
    /// The control protocol its firmware speaks.
    pub proto: u8,
    /// The Bluetooth module's firmware, empty when it runs none of the KVM's.
    pub bt_fw: String,
    /// The Bluetooth module's state, in words (information only).
    pub bt_state: String,
}

impl KvmInfo {
    /// Whether the backup says which KVM it came from (a restore needs it).
    pub fn is_present(&self) -> bool {
        !self.serial.is_empty()
    }

    fn from_info(info: &kvm_proto::ctrl::Info) -> KvmInfo {
        KvmInfo {
            serial: serial(info),
            rp_fw: names::version(info.rp_fw),
            hw: names::version(info.hw),
            proto: info.proto,
            bt_fw: if info.bt_fw == 0 { String::new() } else { names::version(info.bt_fw) },
            bt_state: String::new(),
        }
    }
}

/// The KVM's serial number as text.
pub fn serial(info: &kvm_proto::ctrl::Info) -> String {
    String::from_utf8_lossy(&info.serial).trim_end_matches('\0').to_string()
}

/// One screen slot of an arrangement in use.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenMirror {
    /// The slot (0–7).
    pub slot: u8,
    /// The host, by its name (`pc1`, `pc2`, `bt1`…).
    pub host: String,
    /// Resolution, in the PC's pixels.
    pub w: u16,
    pub h: u16,
    /// The PC's display scaling, in percent.
    pub scale: u16,
    /// Its top-left corner in the PC's display arrangement, in the PC's pixels.
    pub desk: [i16; 2],
    /// Its top-left corner in the arrangement, in logical pixels.
    pub at: [i16; 2],
    /// Screen hop leaves it alone (a monitor cabled to both PCs).
    pub off: bool,
    /// Its place on its PC is the PC's own, not derived from the arrangement.
    pub fixed: bool,
}

impl ScreenMirror {
    fn from_screen(slot: u8, s: &Screen) -> ScreenMirror {
        ScreenMirror {
            slot,
            host: s.host.map_or_else(String::new, |h| h.name().to_string()),
            w: s.w,
            h: s.h,
            scale: s.scale,
            desk: s.desk,
            at: s.at,
            off: s.off,
            fixed: s.fixed,
        }
    }

    /// The screen; None when the host is one this version doesn't know.
    fn screen(&self) -> Option<Screen> {
        let host = kvm_proto::ctrl::Host::ALL.iter().copied().find(|h| h.name() == self.host)?;
        Some(Screen {
            host: Some(host),
            w: self.w,
            h: self.h,
            scale: self.scale.max(1),
            desk: self.desk,
            at: self.at,
            off: self.off,
            fixed: self.fixed,
        })
    }
}

/// One arrangement: its name and the screen slots in use.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ArrangementMirror {
    pub name: String,
    pub screens: Vec<ScreenMirror>,
}

/// One axis rule.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RuleMirror {
    /// The target, in words (`trans`, `none`, `mouse-x`, `pad-x`…, as `odkvmctl keymap axis`).
    pub target: String,
    /// The flags, in words (`invert`, `delta`, `quadratic`, `cubic`).
    pub flags: Vec<String>,
    /// The scale (1.0 = 256 in the KVM's 8.8 fixed point).
    pub scale: f64,
    pub deadzone: u8,
    pub param: u8,
}

impl Default for RuleMirror {
    fn default() -> Self {
        RuleMirror::from_rule(&kvm_map::axes::Rule::TRANSPARENT)
    }
}

impl RuleMirror {
    fn from_rule(r: &kvm_map::axes::Rule) -> RuleMirror {
        use kvm_map::axes::flags;
        let mut names = Vec::new();
        if r.flags & flags::INVERT != 0 {
            names.push("invert".into());
        }
        if r.flags & flags::DELTA != 0 {
            names.push("delta".into());
        }
        match (r.flags & flags::CURVE) >> flags::CURVE_SHIFT {
            1 => names.push("quadratic".into()),
            2 => names.push("cubic".into()),
            _ => {}
        }
        RuleMirror {
            target: keycodes::target_name(r.target),
            flags: names,
            scale: r.scale as f64 / 256.0,
            deadzone: r.deadzone,
            param: r.param,
        }
    }

    /// The rule; None when its words don't parse.
    fn rule(&self) -> Option<kvm_map::axes::Rule> {
        use kvm_map::axes::flags;
        let target = keycodes::parse_target(&self.target).ok()?;
        let mut bits = 0u8;
        for f in &self.flags {
            bits |= match f.as_str() {
                "invert" => flags::INVERT,
                "delta" => flags::DELTA,
                "quadratic" => 1 << flags::CURVE_SHIFT,
                "cubic" => 2 << flags::CURVE_SHIFT,
                _ => return None,
            };
        }
        Some(kvm_map::axes::Rule {
            target,
            flags: bits,
            scale: (self.scale * 256.0).round().clamp(-32768.0, 32767.0) as i16,
            deadzone: self.deadzone,
            param: self.param,
        })
    }
}

/// One keymap.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KeymapMirror {
    /// Every layer's keycodes, one string per layer: four hex digits per position, comma-separated.
    pub layers: Vec<String>,
    /// Every layer's axis rules by input name (`mouse-x`, `x`…, `kvm_map::axes::input`), only those that are not
    /// transparent: an input left out is transparent.
    pub axes: Vec<BTreeMap<String, RuleMirror>>,
}

/// One tap dance (`vial_tap_dance_entry_t`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TapDanceMirror {
    /// Its entry (0–31).
    pub index: u8,
    pub on_tap: String,
    pub on_hold: String,
    pub on_double_tap: String,
    pub on_tap_hold: String,
    /// 0 = the tapping term.
    pub tapping_term_ms: u16,
}

/// One combo.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ComboMirror {
    pub index: u8,
    /// The keys pressed together (up to four).
    pub keys: Vec<String>,
    pub output: String,
}

/// One key override.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KeyOverrideMirror {
    pub index: u8,
    pub trigger: String,
    pub replacement: String,
    /// The layers it applies on (0–7).
    pub layers: Vec<u8>,
    pub trigger_mods: Vec<String>,
    pub negative_mods: Vec<String>,
    pub suppressed_mods: Vec<String>,
    /// Its options, `enabled` among them: a disabled override is kept as it is.
    pub options: Vec<String>,
}

/// One alternate repeat key.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AltRepeatMirror {
    pub index: u8,
    pub keycode: String,
    pub alt_keycode: String,
    pub allowed_mods: Vec<String>,
    pub options: Vec<String>,
}

/// The keymaps and what they share.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct KeymapsMirror {
    /// All four keymaps.
    pub keymaps: Vec<KeymapMirror>,
    /// The macro buffer up to its last byte in use, base64.
    pub macros: String,
    /// The QMK settings by name (`keycodes::SETTINGS`).
    pub settings: BTreeMap<String, serde_json::Value>,
    /// The dynamic entries in use (an entry left out is unused).
    pub tap_dances: Vec<TapDanceMirror>,
    pub combos: Vec<ComboMirror>,
    pub key_overrides: Vec<KeyOverrideMirror>,
    pub alt_repeats: Vec<AltRepeatMirror>,
}

/// One gamepad axis's calibration.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CalibrationMirror {
    /// The axis (`x`, `y`…).
    pub axis: String,
    pub min: i16,
    pub centre: i16,
    pub max: i16,
    pub deadzone: u8,
}

/// One field override.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OverrideMirror {
    /// Its slot (0–7).
    pub slot: u8,
    /// The interface and report ID whose reports carry the field.
    pub interface: u8,
    pub report_id: u8,
    /// Its first bit, counted from the report's first byte after the report ID, and how many bits.
    pub bit: u16,
    pub bits: u8,
    pub signed: bool,
    pub invert: bool,
    /// What it becomes: a pad button (`pad1`…`pad32`) or a gamepad axis (`x`, `y`…).
    pub target: String,
}

/// A connected device's calibration and field overrides (the KVM keeps them by the device's identity).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DeviceMirror {
    /// Where it was (`keyboard`, `mouse`, `aux1`, `aux2`, `wireless1`…).
    pub name: String,
    /// Its identity, hex: a restore applies only to the same device.
    pub identity: String,
    pub axes: Vec<CalibrationMirror>,
    pub overrides: Vec<OverrideMirror>,
}

// ── the config section in the file ────────────────────────────────────────────────────────────────────────────────
//
// In memory the config section is a flat `name → text` map (the name `odkvmctl config get` shows); in the file it is
// held as nested key-value stores — hotkeys by number, devices by name (a device's mode and routing), the profiles by
// number (name, per-device modes and routings, arrangement, keymap and fallback, plus `count`, `active` and
// `remember-profile`), hosts by slot (name, policy, control and pointer), layouts by host and hop by setting. The
// other scalars keep their flat names. The numbers are written as zero-padded strings (`01`, `00`, `04`) so they
// sort like numbers in the file. The values are text, exactly as `config get` shows them — a profile's modes and
// routings are kept as a device → value map in the file and joined in device order when read back — so a restore reads
// the section back to the same map and restores through the same path.

/// The profile block flat keys, without the `profile{n}-` prefix.
const PROFILE_PARTS: [&str; 6] = ["name", "modes", "routes", "arrangement", "keymap", "fallback"];
/// The Bluetooth host flat keys, without the `host{slot}-` prefix.
const HOST_PARTS: [&str; 4] = ["name", "policy", "control", "pointer"];
/// The host names whose layout and hop mapping/units flat keys are keyed by name.
const HOST_NAMES: [&str; 8] = ["pc1", "pc2", "pc3", "pc4", "host1", "host2", "host3", "host4"];

/// The text a value in the file holds: a string as it is, a number stringified, a bool `on`/`off`, anything else dropped.
fn text_of(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Bool(true) => Some("on".into()),
        serde_json::Value::Bool(false) => Some("off".into()),
        _ => None,
    }
}

/// The device a flat `mode-`/`route-` key names, if it is one.
fn device_name(s: &str) -> Option<&'static str> {
    Device::ALL.iter().copied().find(|d| d.name() == s).map(|d| d.name())
}

/// A profile's `modes`/`routes` flat value as a device → value map (device order). A value that isn't exactly one part
/// per device is kept as the original text instead, so nothing is lost.
fn value_map(text: &str) -> serde_json::Value {
    let parts: Vec<&str> = text.split(',').collect();
    if parts.len() != Device::ALL.len() || parts.iter().any(|p| p.is_empty()) {
        return serde_json::Value::String(text.to_string());
    }
    let mut map = serde_json::Map::new();
    for (part, device) in parts.iter().zip(Device::ALL) {
        map.insert(device.name().into(), (*part).into());
    }
    serde_json::Value::Object(map)
}

/// The nested form of `flat`: what the file holds. A flat key the nested format doesn't know is kept flat.
fn config_to_json(flat: &BTreeMap<String, String>) -> serde_json::Value {
    use serde_json::{Map, Value};
    let mut scalars = Map::new();
    let mut hotkeys = Map::new();
    let mut devices = Map::new();
    let mut hosts = Map::new();
    let mut layouts = Map::new();
    let mut hop = Map::new();
    let mut hop_mapping = Map::new();
    let mut hop_units = Map::new();
    let mut meta = Map::new();
    let mut profiles = Map::new();
    for (name, text) in flat {
        match name.as_str() {
            "profiles" => {
                meta.insert("count".into(), text.clone().into());
                continue;
            }
            "profile" => {
                meta.insert("active".into(), text.clone().into());
                continue;
            }
            "remember-profile" => {
                meta.insert("remember-profile".into(), text.clone().into());
                continue;
            }
            _ => {}
        }
        if let Some(rest) = name.strip_prefix("profile") {
            if let Some((n, part)) = rest.split_once('-') {
                if n.chars().all(|c| c.is_ascii_digit()) && PROFILE_PARTS.contains(&part) {
                    let n: usize = n.parse().unwrap();
                    if n < MAX_PROFILES {
                        let entry = profiles.entry(format!("{n:02}")).or_insert_with(|| Value::Object(Map::new()));
                        let obj = entry.as_object_mut().expect("a profile is an object");
                        if part == "modes" || part == "routes" {
                            obj.insert(part.into(), value_map(text));
                        } else {
                            obj.insert(part.into(), text.clone().into());
                        }
                        continue;
                    }
                }
            }
            scalars.insert(name.clone(), text.clone().into());
            continue;
        }
        if let Some(rest) = name.strip_prefix("hotkey") {
            if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
                let n = rest.parse::<usize>().unwrap();
                if (1..=MAX_HOTKEYS).contains(&n) {
                    hotkeys.insert(format!("{n:02}"), text.clone().into());
                    continue;
                }
            }
            scalars.insert(name.clone(), text.clone().into());
            continue;
        }
        if let Some(rest) = name.strip_prefix("mode-") {
            if let Some(device) = device_name(rest) {
                let entry = devices.entry(device.to_string()).or_insert_with(|| Value::Object(Map::new()));
                entry.as_object_mut().expect("a device is an object").insert("mode".into(), text.clone().into());
                continue;
            }
            scalars.insert(name.clone(), text.clone().into());
            continue;
        }
        if let Some(rest) = name.strip_prefix("route-") {
            if let Some(device) = device_name(rest) {
                let entry = devices.entry(device.to_string()).or_insert_with(|| Value::Object(Map::new()));
                entry.as_object_mut().expect("a device is an object").insert("route".into(), text.clone().into());
                continue;
            }
            scalars.insert(name.clone(), text.clone().into());
            continue;
        }
        if let Some(rest) = name.strip_prefix("host") {
            if let Some((slot, part)) = rest.split_once('-') {
                if slot.chars().all(|c| c.is_ascii_digit()) && HOST_PARTS.contains(&part) {
                    let slot: u8 = slot.parse().unwrap();
                    if (1..=BT_HOSTS as u8).contains(&slot) {
                        let entry = hosts.entry(format!("{slot:02}")).or_insert_with(|| Value::Object(Map::new()));
                        entry.as_object_mut().expect("a host is an object").insert(part.into(), text.clone().into());
                        continue;
                    }
                }
            }
            scalars.insert(name.clone(), text.clone().into());
            continue;
        }
        if let Some(rest) = name.strip_prefix("layout-") {
            if HOST_NAMES.contains(&rest) {
                layouts.insert(rest.into(), text.clone().into());
                continue;
            }
            scalars.insert(name.clone(), text.clone().into());
            continue;
        }
        if let Some(rest) = name.strip_prefix("hop-") {
            if let Some(host) = rest.strip_prefix("mapping-") {
                if HOST_NAMES.contains(&host) {
                    hop_mapping.insert(host.into(), text.clone().into());
                    continue;
                }
            } else if let Some(host) = rest.strip_prefix("units-") {
                if HOST_NAMES.contains(&host) {
                    hop_units.insert(host.into(), text.clone().into());
                    continue;
                }
            } else if matches!(rest, "accel" | "speed" | "resistance" | "corner") {
                hop.insert(rest.into(), text.clone().into());
                continue;
            }
            scalars.insert(name.clone(), text.clone().into());
            continue;
        }
        scalars.insert(name.clone(), text.clone().into());
    }
    let mut out = Map::new();
    for (k, v) in scalars {
        out.insert(k, v);
    }
    if !hotkeys.is_empty() {
        out.insert("hotkeys".into(), Value::Object(hotkeys));
    }
    if !devices.is_empty() {
        out.insert("devices".into(), Value::Object(devices));
    }
    let mut profiles_obj = Map::new();
    for (k, v) in meta {
        profiles_obj.insert(k, v);
    }
    for (k, v) in profiles {
        profiles_obj.insert(k, v);
    }
    if !profiles_obj.is_empty() {
        out.insert("profiles".into(), Value::Object(profiles_obj));
    }
    if !hosts.is_empty() {
        out.insert("hosts".into(), Value::Object(hosts));
    }
    if !layouts.is_empty() {
        out.insert("layouts".into(), Value::Object(layouts));
    }
    if !hop.is_empty() || !hop_mapping.is_empty() || !hop_units.is_empty() {
        let mut hop_obj = Map::new();
        for (k, v) in hop {
            hop_obj.insert(k, v);
        }
        if !hop_mapping.is_empty() {
            hop_obj.insert("mapping".into(), Value::Object(hop_mapping));
        }
        if !hop_units.is_empty() {
            hop_obj.insert("units".into(), Value::Object(hop_units));
        }
        out.insert("hop".into(), Value::Object(hop_obj));
    }
    Value::Object(out)
}

/// One profile's part as flat text: a device → value map read back in device order (missing entries left out), the
/// text itself otherwise.
fn profile_part_value(profile: &serde_json::Map<String, serde_json::Value>, part: &str) -> Option<String> {
    let raw = profile.get(part)?;
    match part {
        "modes" | "routes" => match raw {
            serde_json::Value::Object(map) => {
                let mut parts = Vec::new();
                for device in Device::ALL {
                    parts.push(map.get(device.name()).and_then(text_of).unwrap_or_default());
                }
                Some(parts.join(","))
            }
            serde_json::Value::String(text) => Some(text.clone()),
            _ => None,
        },
        _ => text_of(raw),
    }
}

/// The flat map the file holds. A format-1 backup's keys — plain scalars at the top level — are kept flat; the meta
/// keys inside the profiles store read back as `profiles`, `profile` and `remember-profile`.
fn config_from_json(value: &serde_json::Value) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let Some(obj) = value.as_object() else { return out };
    for (key, value) in obj {
        // A format-1 backup's meta keys are plain scalars at the top level.
        if (key == "profiles" || key == "profile" || key == "remember-profile") && !value.is_object() {
            if let Some(text) = text_of(value) {
                out.insert(key.clone(), text);
            }
            continue;
        }
        match key.as_str() {
            "hotkeys" => {
                let Some(map) = value.as_object() else { continue };
                for (number, text) in map {
                    if !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()) {
                        if let Some(text) = text_of(text) {
                            let n: usize = number.parse().unwrap();
                            out.insert(format!("hotkey{n}"), text);
                        }
                    }
                }
            }
            "devices" => {
                let Some(map) = value.as_object() else { continue };
                for (device, device_value) in map {
                    if device_name(device).is_none() {
                        continue;
                    }
                    let Some(device_obj) = device_value.as_object() else { continue };
                    if let Some(mode) = device_obj.get("mode").and_then(text_of) {
                        out.insert(format!("mode-{device}"), mode);
                    }
                    if let Some(route) = device_obj.get("route").and_then(text_of) {
                        out.insert(format!("route-{device}"), route);
                    }
                }
            }
            "profiles" => {
                let Some(map) = value.as_object() else { continue };
                for (number, profile) in map {
                    match number.as_str() {
                        "count" => {
                            if let Some(text) = text_of(profile) {
                                out.insert("profiles".into(), text);
                            }
                        }
                        "active" => {
                            if let Some(text) = text_of(profile) {
                                out.insert("profile".into(), text);
                            }
                        }
                        "remember-profile" => {
                            if let Some(text) = text_of(profile) {
                                out.insert("remember-profile".into(), text);
                            }
                        }
                        n if n.chars().all(|c| c.is_ascii_digit()) && n.parse::<usize>().unwrap() < MAX_PROFILES => {
                            let n: usize = n.parse().unwrap();
                            let Some(profile_obj) = profile.as_object() else { continue };
                            for part in PROFILE_PARTS {
                                if let Some(text) = profile_part_value(profile_obj, part) {
                                    out.insert(format!("profile{n}-{part}"), text);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            "hosts" => {
                let Some(map) = value.as_object() else { continue };
                for (slot, host) in map {
                    if slot.chars().all(|c| c.is_ascii_digit()) {
                        let slot_num: u8 = slot.parse().unwrap();
                        if (1..=BT_HOSTS as u8).contains(&slot_num) {
                            if let Some(host_obj) = host.as_object() {
                                for part in HOST_PARTS {
                                    if let Some(text) = host_obj.get(part).and_then(text_of) {
                                        out.insert(format!("host{slot_num}-{part}"), text);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            "layouts" => {
                let Some(map) = value.as_object() else { continue };
                for (host, text) in map {
                    if HOST_NAMES.contains(&host.as_str()) {
                        if let Some(text) = text_of(text) {
                            out.insert(format!("layout-{host}"), text);
                        }
                    }
                }
            }
            "hop" => {
                let Some(map) = value.as_object() else { continue };
                for (setting, setting_value) in map {
                    match setting.as_str() {
                        "accel" | "speed" | "resistance" | "corner" => {
                            if let Some(text) = text_of(setting_value) {
                                out.insert(format!("hop-{setting}"), text);
                            }
                        }
                        "mapping" | "units" => {
                            let Some(hosts) = setting_value.as_object() else { continue };
                            for (host, host_value) in hosts {
                                if HOST_NAMES.contains(&host.as_str()) {
                                    if let Some(text) = text_of(host_value) {
                                        out.insert(format!("hop-{setting}-{host}"), text);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            _ => {
                if let Some(text) = text_of(value) {
                    out.insert(key.clone(), text);
                }
            }
        }
    }
    out
}

fn serialize_config<S>(flat: &BTreeMap<String, String>, s: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    config_to_json(flat).serialize(s)
}

fn deserialize_config<'de, D>(deserializer: D) -> Result<BTreeMap<String, String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(config_from_json(&value))
}

/// Everything a backup holds.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Every setting but the arrangements, by the names `odkvmctl config get` shows, as it shows them. In memory the
    /// section is the flat map; in the file it is the nested key-value stores above, written and read by serde
    /// through [`serialize_config`] and [`deserialize_config`].
    #[serde(serialize_with = "serialize_config", deserialize_with = "deserialize_config")]
    pub config: BTreeMap<String, String>,
    /// The four arrangements.
    pub arrangements: Vec<ArrangementMirror>,
    /// The keymaps, macros, QMK settings and dynamic entries.
    pub keymaps: Option<KeymapsMirror>,
    /// The devices connected when the copy was made.
    pub devices: Vec<DeviceMirror>,
}

/// A backup: what it was made from, when and why, and the settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Envelope {
    /// The format's version ([`FORMAT`]).
    pub format: u32,
    /// When the copy was made (UTC).
    pub written_at: String,
    pub source: Source,
    pub reason: Reason,
    /// The computer that made it (its host name, best effort).
    pub computer: String,
    pub kvm: KvmInfo,
    pub settings: Settings,
}

impl Default for Envelope {
    fn default() -> Self {
        Envelope {
            format: FORMAT,
            written_at: String::new(),
            source: Source::default(),
            reason: Reason::default(),
            computer: String::new(),
            kvm: KvmInfo::default(),
            settings: Settings::default(),
        }
    }
}

impl Envelope {
    /// Whether this version reads the backup's format; a backup of a newer one is refused, never half-restored, while
    /// an older one is still read (its flat config section is read the same way).
    pub fn format_known(&self) -> bool {
        self.format >= 1 && self.format <= FORMAT
    }

    /// When, with which firmware and board, why and on which computer it was made: two lines.
    pub fn described(&self) -> [String; 2] {
        let computer = if self.computer.is_empty() { "?" } else { self.computer.as_str() };
        let k = &self.kvm;
        [
            fl!("backup-made", date = self.written_at.as_str(), fw = k.rp_fw.as_str(), board = k.hw.as_str()),
            fl!("backup-made-why", reason = self.reason.text(), computer = computer),
        ]
    }
}

// ── base64 and dates (no dependency) ─────────────────────────────────────────────────────────────────────────────────

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (chunk.get(1).copied().unwrap_or(0) as u32) << 8
            | chunk.get(2).copied().unwrap_or(0) as u32;
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            out.push(if i <= chunk.len() { B64[(n >> shift) as usize & 0x3F] as char } else { '=' });
        }
    }
    out
}

/// None when `s` is not base64 (padding only at the end).
pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let bytes = s.as_bytes();
    if !bytes.len().is_multiple_of(4) {
        return None;
    }
    let pad = bytes.iter().rev().take_while(|b| **b == b'=').count();
    if pad > 2 || bytes[..bytes.len() - pad].contains(&b'=') {
        return None;
    }
    let value = |c: u8| B64.iter().position(|b| *b == c).map(|v| v as u32);
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    for chunk in bytes.chunks(4) {
        let mut n = 0u32;
        for &c in chunk {
            n = n << 6 | if c == b'=' { 0 } else { value(c)? };
        }
        out.extend_from_slice(&n.to_be_bytes()[1..]);
    }
    out.truncate(out.len() - pad);
    Some(out)
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(crate::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// `yyyy-mm-ddTHH:MM:SSZ` for `t` seconds since 1970.
pub fn format_utc(t: u64) -> String {
    let (y, mo, d, h, m, s) = civil(t);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:{m:02}:{s:02}Z")
}

/// `yyyy-mm-dd hh:mm UTC`, for people (the window's backup list).
pub fn format_minutes(t: u64) -> String {
    let (y, mo, d, h, m, _) = civil(t);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{m:02} UTC")
}

/// [`timestamp`] back to seconds since 1970; None if `s` isn't one.
pub fn parse_timestamp(s: &str) -> Option<u64> {
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<u64>().ok();
    if s.len() != 15 || s.as_bytes()[8] != b'-' {
        return None;
    }
    let (y, mo, d) = (num(0..4)?, num(4..6)?, num(6..8)?);
    let (h, m, sec) = (num(9..11)?, num(11..13)?, num(13..15)?);
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || m > 59 || sec > 59 {
        return None;
    }
    let days = days_from_civil(y as i64, mo, d);
    u64::try_from(days).ok().map(|days| days * 86_400 + h * 3600 + m * 60 + sec)
}

/// Days since 1970-01-01 (Howard Hinnant's days-from-civil, the inverse of [`civil`]'s).
fn days_from_civil(y: i64, m: u64, d: u64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u64;
    let doy = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// `yyyymmdd-hhmmss`, as in the backups' file names.
pub fn timestamp(t: u64) -> String {
    let (y, mo, d, h, m, s) = civil(t);
    format!("{y:04}{mo:02}{d:02}-{h:02}{m:02}{s:02}")
}

/// Date and time in UTC (Howard Hinnant's civil-from-days).
fn civil(t: u64) -> (i64, u64, u64, u64, u64, u64) {
    let (days, secs) = ((t / 86_400) as i64, t % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let mo = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe as i64 + era * 400 + (mo <= 2) as i64;
    (y, mo, d, secs / 3600, secs % 3600 / 60, secs % 60)
}

/// This computer's name, best effort (empty when unknown).
pub fn computer() -> String {
    ["HOSTNAME", "COMPUTERNAME", "HOST"]
        .into_iter()
        .filter_map(crate::env_var)
        .find(|v| !v.trim().is_empty())
        .or_else(|| std::fs::read_to_string("/etc/hostname").ok().map(|s| s.trim().to_string()))
        .unwrap_or_default()
}

// ── where the backups live ──────────────────────────────────────────────────────────────────────────────────────────

/// The folder of `settings.json`; None in the browser build.
pub fn dir() -> Option<PathBuf> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    crate::local::path().and_then(|p| p.parent().map(Path::to_path_buf))
}

/// The newest copy made on request, next to `settings.json`.
pub fn path() -> Option<PathBuf> {
    dir().map(|d| d.join("kvm-settings.json"))
}

/// The folder of dated copies.
pub fn backups_dir() -> Option<PathBuf> {
    dir().map(|d| d.join("backups"))
}

/// Writes `env` to `p` atomically: a temporary file, flushed to disk, renamed over the old one.
pub fn save_to(p: &Path, env: &Envelope) -> io::Result<()> {
    use std::io::Write;
    let dir = p.parent().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no folder"))?;
    std::fs::create_dir_all(dir)?;
    let tmp = p.with_extension("json.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(&serde_json::to_vec_pretty(env).map_err(io::Error::other)?)?;
        f.sync_all()?;
    }
    // On Windows a virus scanner or search indexer can hold the file for a moment.
    let mut tries = if cfg!(windows) { 10 } else { 1 };
    loop {
        match std::fs::rename(&tmp, p) {
            Err(e) if tries > 1 && e.kind() != io::ErrorKind::NotFound => {
                tries -= 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            r => break r?,
        }
    }
    #[cfg(unix)]
    if let Ok(d) = std::fs::File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// A backup from a file; None when it can't be read or isn't one.
pub fn load_from(p: &Path) -> Option<Envelope> {
    serde_json::from_slice(&std::fs::read(p).ok()?).ok()
}

/// A backup as its file holds it (the browser build offers it as a download).
pub fn to_text(env: &Envelope) -> String {
    serde_json::to_string_pretty(env).unwrap_or_default()
}

/// A backup from its file's text (the browser build reads a file picked in its chooser); None when it isn't one.
pub fn from_text(text: &str) -> Option<Envelope> {
    serde_json::from_str(text).ok()
}

/// The name of a backup's file: why it was made and when, `kvm-settings-20261221-033350.json`.
pub fn file_name(env: &Envelope) -> String {
    format!("{}-{}.json", env.reason.prefix(), timestamp(now_secs()))
}

/// The time in a backup's file name (`yyyymmdd-hhmmss`), for ordering; None for another file.
fn file_time(p: &Path) -> Option<String> {
    let name = p.file_name()?.to_str()?.strip_suffix(".json")?;
    PREFIXES.iter().find_map(|(_, prefix)| name.strip_prefix(prefix)?.strip_prefix('-')).map(str::to_string)
}

/// Every dated copy in the backups folder, newest first, whatever made it.
pub fn list_backups() -> Vec<PathBuf> {
    let mut out: Vec<(String, PathBuf)> = backups_dir()
        .and_then(|d| std::fs::read_dir(d).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .filter_map(|p| Some((file_time(&p)?, p)))
        .collect();
    out.sort_by(|a, b| b.cmp(a));
    out.into_iter().map(|(_, p)| p).collect()
}

/// A dated copy as the window lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct Listed {
    pub path: PathBuf,
    /// Why it was made, and when (seconds since 1970): both from its file name.
    pub reason: Reason,
    pub made: Option<u64>,
    /// The KVM it comes from; None when the file isn't a backup this version can read.
    pub kvm: Option<KvmInfo>,
}

/// The copies `paths` names ([`list_backups`]), each read for its KVM.
pub fn describe(paths: &[PathBuf]) -> Vec<Listed> {
    paths
        .iter()
        .map(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let reason = PREFIXES
                .iter()
                .find(|(_, prefix)| name.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('-')))
                .map_or(Reason::Manual, |(r, _)| *r);
            let made = file_time(p).as_deref().and_then(parse_timestamp);
            let kvm = load_from(p).filter(Envelope::format_known).map(|e| e.kvm);
            Listed { path: p.clone(), reason, made, kvm }
        })
        .collect()
}

/// Keeps the newest [`BACKUP_KEEP`] copies made on request and before firmware updates; those made before a restore
/// stay.
fn rotate(folder: &Path) {
    for reason in [Reason::Manual, Reason::BeforeFlash] {
        let prefix = format!("{}-", reason.prefix());
        let mut copies: Vec<PathBuf> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&prefix)))
            .filter(|p| file_time(p).is_some())
            .collect();
        copies.sort();
        let extra = copies.len().saturating_sub(BACKUP_KEEP);
        for old in &copies[..extra] {
            let _ = std::fs::remove_file(old);
        }
    }
}

/// Writes a dated copy into `folder` (the backups folder when None) and returns its path. In the backups folder the
/// oldest copies of its kind go ([`BACKUP_KEEP`]).
pub fn save_backup(env: &Envelope, folder: Option<&Path>) -> io::Result<PathBuf> {
    let own = backups_dir().ok_or_else(|| io::Error::new(io::ErrorKind::Unsupported, "no folder for backups"))?;
    let folder = folder.map_or(own.clone(), Path::to_path_buf);
    let mut p = folder.join(file_name(env));
    // Two in the same second (a restore right after an export): the second one doesn't overwrite the first.
    let mut n = 1;
    while p.exists() {
        n += 1;
        p = folder.join(format!("{}-{}-{n}.json", env.reason.prefix(), timestamp(now_secs())));
    }
    save_to(&p, env)?;
    if folder == own {
        rotate(&folder);
    }
    Ok(p)
}

// ── reading the KVM ─────────────────────────────────────────────────────────────────────────────────────────────────

/// Reads everything a backup holds from the KVM.
#[maybe_async::maybe_async]
pub async fn capture(c: &mut Client, source: Source, reason: Reason) -> Result<Envelope, Error> {
    let info = c.info().await?;
    let mut kvm = KvmInfo::from_info(&info);
    if let Ok(s) = c.status().await {
        kvm.bt_state = names::bt_module(s.bt_module);
    }
    let config = c.all_config().await?;
    let mut settings = Settings {
        config: config
            .iter()
            .filter(|v| kvm_proto::ctrl::key::arrangement_of(v.key()).is_none())
            .map(|v| (names::config_name(v.key()).to_string(), names::format_value(v)))
            .collect(),
        ..Settings::default()
    };
    for a in 0..MAX_ARRANGEMENTS as u8 {
        let mut arr = ArrangementMirror::default();
        for v in &config {
            match v {
                ConfigValue::ArrangementName(i, n) if *i == a => arr.name = n.as_str().to_string(),
                ConfigValue::Screen(i, slot, s) if *i == a && s.host.is_some() => {
                    arr.screens.push(ScreenMirror::from_screen(*slot, s))
                }
                _ => {}
            }
        }
        arr.screens.sort_by_key(|s| s.slot);
        settings.arrangements.push(arr);
    }
    settings.keymaps = Some(capture_keymaps(c).await?);
    // The devices connected now: the board's front ports, and each Bluetooth device slot with a bond.
    let mut devices: Vec<Device> = Port::ALL
        .iter()
        .filter(|p| **p != Port::Aux1 || info.caps & caps::AUX1 != 0)
        .map(|p| Device::of_port(*p))
        .collect();
    if let Ok(slots) = c.bt_devices().await {
        devices.extend(slots.iter().filter(|d| d.bonded()).filter_map(|d| Device::wireless_slot(d.slot)));
    }
    for d in devices {
        // A port without a device, or a device that left meanwhile, has nothing to keep.
        if let Ok(Some(m)) = capture_device(c, d).await {
            settings.devices.push(m);
        }
    }
    Ok(Envelope {
        format: FORMAT,
        written_at: format_utc(now_secs()),
        source,
        reason,
        computer: computer(),
        kvm,
        settings,
    })
}

#[maybe_async::maybe_async]
async fn capture_keymaps(c: &mut Client) -> Result<KeymapsMirror, Error> {
    let mut out = KeymapsMirror::default();
    for k in 0..kvm_map::KEYMAPS as u8 {
        let mut km = KeymapMirror::default();
        for l in 0..kvm_map::LAYERS as u8 {
            km.layers.push(pack_codes(&c.keycodes(k, l).await?));
            km.axes.push(rules_mirror(&c.axis_rules(k, l).await?));
        }
        out.keymaps.push(km);
    }
    let mut macros = c.macros().await?;
    macros.truncate(macros.iter().rposition(|b| *b != 0).map_or(0, |i| i + 1));
    out.macros = b64_encode(&macros);
    for (name, qsid, is_bool) in keycodes::SETTINGS {
        let v = c.map_setting(qsid).await?;
        out.settings.insert(name.to_string(), if is_bool { (v != 0).into() } else { v.into() });
    }
    for kind in Dynamic::ALL {
        for index in 0..kind.count() as u8 {
            let data = c.map_entry(kind, index).await?;
            if data.iter().all(|b| *b == 0) {
                continue;
            }
            match kind {
                Dynamic::TapDance => out.tap_dances.extend(TapDanceMirror::from_wire(index, &data)),
                Dynamic::Combo => out.combos.extend(ComboMirror::from_wire(index, &data)),
                Dynamic::KeyOverride => out.key_overrides.extend(KeyOverrideMirror::from_wire(index, &data)),
                Dynamic::AltRepeat => out.alt_repeats.extend(AltRepeatMirror::from_wire(index, &data)),
            }
        }
    }
    Ok(out)
}

/// A device's calibration and overrides; None for a port without a device.
#[maybe_async::maybe_async]
async fn capture_device(c: &mut Client, d: Device) -> Result<Option<DeviceMirror>, Error> {
    let controls = c.controls(d).await?;
    if controls.identity == 0 {
        return Ok(None);
    }
    let mut m = DeviceMirror {
        name: d.name().to_string(),
        identity: format!("{:08x}", controls.identity),
        ..Default::default()
    };
    for a in 0..kvm_hid::gamepad::AXES {
        if controls.pad_axes & (1 << a) != 0 {
            let cal = c.calibration(d, a as u8).await?;
            m.axes.push(CalibrationMirror {
                axis: pad_axis_name(a),
                min: cal.min,
                centre: cal.centre,
                max: cal.max,
                deadzone: cal.deadzone,
            });
        }
    }
    for n in 0..MAX_OVERRIDES as u8 {
        if let Some(o) = c.field_override(d, n).await? {
            m.overrides.push(OverrideMirror::from_override(n, &o));
        }
    }
    Ok(Some(m))
}

// ── keycodes, axis rules, dynamic entries and overrides as text ─────────────────────────────────────────────────────

/// A layer's keycodes: `0004,0005,…`.
fn pack_codes(codes: &[u16]) -> String {
    codes.iter().map(|c| format!("{c:04x}")).collect::<Vec<_>>().join(",")
}

/// A layer's keycodes back; None when they don't parse or there aren't `want`.
fn unpack_codes(s: &str, want: usize) -> Option<Vec<u16>> {
    let out = s.split(',').map(|p| u16::from_str_radix(p.trim(), 16).ok()).collect::<Option<Vec<u16>>>()?;
    (out.len() == want).then_some(out)
}

/// A layer's rules by input name, the transparent ones left out.
fn rules_mirror(rules: &[kvm_map::axes::Rule]) -> BTreeMap<String, RuleMirror> {
    rules
        .iter()
        .enumerate()
        .filter(|(_, r)| **r != kvm_map::axes::Rule::TRANSPARENT)
        .filter_map(|(i, r)| Some((keycodes::AXES.get(i)?.to_string(), RuleMirror::from_rule(r))))
        .collect()
}

/// A layer's rules back, every input (those left out transparent); None when one doesn't parse.
fn rules_back(m: &BTreeMap<String, RuleMirror>) -> Option<Vec<kvm_map::axes::Rule>> {
    let mut out = vec![kvm_map::axes::Rule::TRANSPARENT; kvm_map::axes::INPUTS];
    for (name, rule) in m {
        out[keycodes::parse_axis(name).ok()?] = rule.rule()?;
    }
    Some(out)
}

/// The name of gamepad axis `a` (`x`, `y`…).
fn pad_axis_name(a: usize) -> String {
    keycodes::AXES[kvm_map::axes::input::X + a].to_string()
}

const MODS: [(&str, u8); 8] = [
    ("ctrl", 0x01),
    ("shift", 0x02),
    ("alt", 0x04),
    ("gui", 0x08),
    ("rctrl", 0x10),
    ("rshift", 0x20),
    ("ralt", 0x40),
    ("rgui", 0x80),
];
const KO_OPTIONS: [(&str, u8); 7] = {
    use kvm_map::keymap::ko;
    [
        ("trigger-down", ko::ACTIVATION_TRIGGER_DOWN),
        ("required-mod-down", ko::ACTIVATION_REQUIRED_MOD_DOWN),
        ("negative-mod-up", ko::ACTIVATION_NEGATIVE_MOD_UP),
        ("one-mod", ko::ONE_MOD),
        ("no-reregister-trigger", ko::NO_REREGISTER_TRIGGER),
        ("no-unregister-on-other-key", ko::NO_UNREGISTER_ON_OTHER_KEY_DOWN),
        ("enabled", ko::ENABLED),
    ]
};
const AREP_OPTIONS: [(&str, u8); 4] = {
    use kvm_map::keymap::arep;
    [
        ("default-to-this-alt-key", arep::DEFAULT_TO_THIS_ALT_KEY),
        ("bidirectional", arep::BIDIRECTIONAL),
        ("ignore-mod-handedness", arep::IGNORE_MOD_HANDEDNESS),
        ("enabled", arep::ENABLED),
    ]
};

/// Bits as the names of those set.
fn bit_names(table: &[(&str, u8)], bits: u8) -> Vec<String> {
    table.iter().filter(|(_, b)| bits & b != 0).map(|(n, _)| n.to_string()).collect()
}

/// Names back as bits; None for a name the table doesn't have.
fn name_bits(table: &[(&str, u8)], names: &[String]) -> Option<u8> {
    names.iter().try_fold(0, |bits, n| Some(bits | table.iter().find(|(m, _)| m == n)?.1))
}

fn le16(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn keycode_name(k: u16) -> String {
    keycodes::keycode_name(k)
}

fn keycode(s: &str) -> Option<u16> {
    keycodes::parse_keycode(s).ok()
}

/// Little-endian bytes of `words`, then `tail`.
fn entry_bytes(words: &[u16], tail: &[u8]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).chain(tail.iter().copied()).collect()
}

impl TapDanceMirror {
    fn from_wire(index: u8, b: &[u8]) -> Option<TapDanceMirror> {
        (b.len() >= 10).then(|| TapDanceMirror {
            index,
            on_tap: keycode_name(le16(b, 0)),
            on_hold: keycode_name(le16(b, 2)),
            on_double_tap: keycode_name(le16(b, 4)),
            on_tap_hold: keycode_name(le16(b, 6)),
            tapping_term_ms: le16(b, 8),
        })
    }

    fn bytes(&self) -> Option<Vec<u8>> {
        let codes = [
            keycode(&self.on_tap)?,
            keycode(&self.on_hold)?,
            keycode(&self.on_double_tap)?,
            keycode(&self.on_tap_hold)?,
        ];
        Some(entry_bytes(&[codes[0], codes[1], codes[2], codes[3], self.tapping_term_ms], &[]))
    }
}

impl ComboMirror {
    fn from_wire(index: u8, b: &[u8]) -> Option<ComboMirror> {
        (b.len() >= 10).then(|| {
            let mut keys = vec![le16(b, 0), le16(b, 2), le16(b, 4), le16(b, 6)];
            while keys.last() == Some(&0) {
                keys.pop();
            }
            ComboMirror { index, keys: keys.into_iter().map(keycode_name).collect(), output: keycode_name(le16(b, 8)) }
        })
    }

    fn bytes(&self) -> Option<Vec<u8>> {
        if self.keys.len() > 4 {
            return None;
        }
        let mut words = [0u16; 5];
        for (w, k) in words.iter_mut().zip(&self.keys) {
            *w = keycode(k)?;
        }
        words[4] = keycode(&self.output)?;
        Some(entry_bytes(&words, &[]))
    }
}

impl KeyOverrideMirror {
    fn from_wire(index: u8, b: &[u8]) -> Option<KeyOverrideMirror> {
        (b.len() >= 10).then(|| KeyOverrideMirror {
            index,
            trigger: keycode_name(le16(b, 0)),
            replacement: keycode_name(le16(b, 2)),
            layers: (0..16).filter(|l| le16(b, 4) & (1 << l) != 0).collect(),
            trigger_mods: bit_names(&MODS, b[6]),
            negative_mods: bit_names(&MODS, b[7]),
            suppressed_mods: bit_names(&MODS, b[8]),
            options: bit_names(&KO_OPTIONS, b[9]),
        })
    }

    fn bytes(&self) -> Option<Vec<u8>> {
        let layers = self.layers.iter().try_fold(0u16, |m, l| (*l < 16).then(|| m | 1 << l))?;
        let tail = [
            name_bits(&MODS, &self.trigger_mods)?,
            name_bits(&MODS, &self.negative_mods)?,
            name_bits(&MODS, &self.suppressed_mods)?,
            name_bits(&KO_OPTIONS, &self.options)?,
        ];
        Some(entry_bytes(&[keycode(&self.trigger)?, keycode(&self.replacement)?, layers], &tail))
    }
}

impl AltRepeatMirror {
    fn from_wire(index: u8, b: &[u8]) -> Option<AltRepeatMirror> {
        (b.len() >= 6).then(|| AltRepeatMirror {
            index,
            keycode: keycode_name(le16(b, 0)),
            alt_keycode: keycode_name(le16(b, 2)),
            allowed_mods: bit_names(&MODS, b[4]),
            options: bit_names(&AREP_OPTIONS, b[5]),
        })
    }

    fn bytes(&self) -> Option<Vec<u8>> {
        let tail = [name_bits(&MODS, &self.allowed_mods)?, name_bits(&AREP_OPTIONS, &self.options)?];
        Some(entry_bytes(&[keycode(&self.keycode)?, keycode(&self.alt_keycode)?], &tail))
    }
}

/// Every entry of `kind` as the backup has it (an entry left out: unused, all zero); None for one that doesn't parse.
fn entries(km: &KeymapsMirror, kind: Dynamic) -> Vec<(u8, Option<Vec<u8>>)> {
    let mut out: Vec<(u8, Option<Vec<u8>>)> =
        (0..kind.count() as u8).map(|i| (i, Some(vec![0; kind.size()]))).collect();
    let mut put = |index: u8, bytes: Option<Vec<u8>>| {
        if let Some(slot) = out.get_mut(index as usize) {
            slot.1 = bytes;
        }
    };
    match kind {
        Dynamic::TapDance => km.tap_dances.iter().for_each(|e| put(e.index, e.bytes())),
        Dynamic::Combo => km.combos.iter().for_each(|e| put(e.index, e.bytes())),
        Dynamic::KeyOverride => km.key_overrides.iter().for_each(|e| put(e.index, e.bytes())),
        Dynamic::AltRepeat => km.alt_repeats.iter().for_each(|e| put(e.index, e.bytes())),
    }
    out
}

impl OverrideMirror {
    fn from_override(slot: u8, o: &kvm_proto::ctrl::FieldOverride) -> OverrideMirror {
        use kvm_proto::ctrl::field;
        OverrideMirror {
            slot,
            interface: o.iface,
            report_id: o.report_id,
            bit: o.bit,
            bits: o.bits,
            signed: o.flags & field::SIGNED != 0,
            invert: o.flags & field::INVERT != 0,
            target: match o.target.checked_sub(field::AXIS) {
                Some(a) => pad_axis_name(a as usize),
                None => format!("pad{}", o.target + 1),
            },
        }
    }

    /// The override; None when its target doesn't parse.
    fn field_override(&self) -> Option<kvm_proto::ctrl::FieldOverride> {
        use kvm_proto::ctrl::field;
        let t = self.target.trim().to_ascii_lowercase();
        let target = match t.strip_prefix("pad").and_then(|n| n.parse::<u8>().ok()) {
            Some(n @ 1..=32) => n - 1,
            Some(_) => return None,
            None => field::AXIS + keycodes::AXES[kvm_map::axes::input::X..].iter().position(|a| *a == t)? as u8,
        };
        let flags = if self.signed { field::SIGNED } else { 0 } | if self.invert { field::INVERT } else { 0 };
        Some(kvm_proto::ctrl::FieldOverride {
            iface: self.interface,
            report_id: self.report_id,
            bit: self.bit,
            bits: self.bits,
            flags,
            target,
        })
    }
}

// ── the difference between a backup and the KVM ────────────────────────────────────────────────────────────────────

/// One thing a backup and the KVM disagree on.
#[derive(Debug, Clone, PartialEq)]
pub struct DiffEntry {
    /// What: a setting's name, `arrangement2`, `keymap0-layer3`, `macros`…
    pub what: String,
    /// The backup's value, or a summary of it.
    pub backup: String,
    /// The KVM's, or a summary of it.
    pub now: String,
}

impl DiffEntry {
    /// `what: the backup's (now the KVM's)`, or `what: summary` when there is nothing to put next to it.
    pub fn line(&self) -> String {
        let (what, backup) = (self.what.as_str(), self.backup.as_str());
        if self.now.is_empty() {
            fl!("backup-diff-short", what = what, backup = backup)
        } else {
            fl!("backup-diff-line", what = what, backup = backup, now = self.now.as_str())
        }
    }
}

/// What restoring `backup` would change on the KVM whose state is `live`.
pub fn diff(backup: &Envelope, live: &Envelope) -> Vec<DiffEntry> {
    let mut out = Vec::new();
    let mut push = |what: String, backup: String, now: String| out.push(DiffEntry { what, backup, now });
    let absent = || fl!("backup-diff-absent");
    for (name, text) in &backup.settings.config {
        match live.settings.config.get(name) {
            Some(now) if now == text => {}
            now => push(name.clone(), text.clone(), now.cloned().unwrap_or_else(absent)),
        }
    }
    let screens = |a: Option<&ArrangementMirror>| match a {
        Some(a) => fl!("backup-diff-screens", name = a.name.as_str(), count = a.screens.len()),
        None => absent(),
    };
    for (i, a) in backup.settings.arrangements.iter().enumerate() {
        let now = live.settings.arrangements.get(i);
        if now != Some(a) {
            push(format!("arrangement{i}"), screens(Some(a)), screens(now));
        }
    }
    if let (Some(b), Some(l)) = (&backup.settings.keymaps, &live.settings.keymaps) {
        for (k, (bk, lk)) in b.keymaps.iter().zip(&l.keymaps).enumerate() {
            for (layer, (bl, ll)) in bk.layers.iter().zip(&lk.layers).enumerate() {
                let differ = bl.split(',').zip(ll.split(',')).filter(|(x, y)| x != y).count();
                if differ > 0 {
                    push(format!("keymap{k}-layer{layer}"), fl!("backup-diff-keys", count = differ), String::new());
                }
            }
            for (layer, (ba, la)) in bk.axes.iter().zip(&lk.axes).enumerate() {
                if ba != la {
                    let rules = |m: &BTreeMap<String, RuleMirror>| fl!("backup-diff-rules", count = m.len());
                    push(format!("keymap{k}-layer{layer}-axes"), rules(ba), rules(la));
                }
            }
        }
        if b.macros != l.macros {
            let bytes = |s: &str| fl!("backup-diff-bytes", count = b64_decode(s).map_or(0, |m| m.len()));
            push("macros".into(), bytes(&b.macros), bytes(&l.macros));
        }
        for (name, v) in &b.settings {
            if l.settings.get(name) != Some(v) {
                push(
                    format!("setting-{name}"),
                    v.to_string(),
                    l.settings.get(name).map_or_else(absent, |v| v.to_string()),
                );
            }
        }
        let count = |n: usize| fl!("backup-diff-entries", count = n);
        if b.tap_dances != l.tap_dances {
            push("tap-dances".into(), count(b.tap_dances.len()), count(l.tap_dances.len()));
        }
        if b.combos != l.combos {
            push("combos".into(), count(b.combos.len()), count(l.combos.len()));
        }
        if b.key_overrides != l.key_overrides {
            push("key-overrides".into(), count(b.key_overrides.len()), count(l.key_overrides.len()));
        }
        if b.alt_repeats != l.alt_repeats {
            push("alt-repeats".into(), count(b.alt_repeats.len()), count(l.alt_repeats.len()));
        }
    }
    let device = |d: &DeviceMirror| fl!("backup-diff-device", axes = d.axes.len(), overrides = d.overrides.len());
    for d in &backup.settings.devices {
        match live.settings.devices.iter().find(|l| l.name == d.name) {
            Some(l) if l.identity == d.identity && l.axes == d.axes && l.overrides == d.overrides => {}
            Some(l) if l.identity == d.identity => push(d.name.clone(), device(d), device(l)),
            _ => push(d.name.clone(), device(d), fl!("backup-diff-other-device")),
        }
    }
    out
}

// ── making a backup ─────────────────────────────────────────────────────────────────────────────────────────────────

/// `odkvmctl backup` and the window's button: reads the KVM, writes `kvm-settings.json` next to `settings.json` and a
/// dated copy in the backups folder, or with `folder` only the dated copy there. Returns the files written.
#[maybe_async::maybe_async]
pub async fn export(c: &mut Client, source: Source, folder: Option<PathBuf>) -> Result<Vec<PathBuf>, Error> {
    let env = capture(c, source, Reason::Manual).await?;
    let failed = |e: io::Error| Error::Transport(fl!("backup-not-written", reason = e.to_string()));
    let mut out = Vec::new();
    if folder.is_none()
        && let Some(p) = path()
    {
        save_to(&p, &env).map_err(failed)?;
        out.push(p);
    }
    out.push(save_backup(&env, folder.as_deref()).map_err(failed)?);
    Ok(out)
}

/// The copy made before a firmware update, best effort: only from a real KVM that speaks this protocol (another one's
/// settings can't be read). Returns the file written.
#[maybe_async::maybe_async]
pub async fn before_flash(c: &mut Client, source: Source) -> Option<Result<PathBuf, String>> {
    let info = c.info().await.ok()?;
    if info.proto != kvm_proto::ctrl::PROTOCOL_VERSION || info.caps & caps::SIMULATED != 0 {
        return None;
    }
    Some(match capture(c, source, Reason::BeforeFlash).await {
        Ok(env) => save_backup(&env, None).map_err(|e| e.to_string()),
        Err(e) => Err(e.to_string()),
    })
}

// ── restoring a backup ──────────────────────────────────────────────────────────────────────────────────────────────

/// What a restore did: the copy made before it, what changed, and what was left as it was, and why.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RestoreReport {
    /// The copy of the settings before the restore.
    pub before: Option<PathBuf>,
    /// What changed (a setting with its value, `keymap0-layer3`, `arrangement1`…).
    pub restored: Vec<String>,
    /// What wasn't restored, and why.
    pub skipped: Vec<(String, String)>,
}

/// Where the copy made before a restore goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Before {
    /// The backups folder.
    Backups,
    /// Another folder (the tests').
    Folder(PathBuf),
    /// None: the simulated KVM's settings are not worth keeping.
    Skip,
}

fn refused(e: Error) -> String {
    match e {
        Error::Device(code) => fl!("backup-skip-refused", error = names::error(code)),
        e => e.to_string(),
    }
}

/// The settings a restore applies after all others: turning software control or a wireless host's control on waits
/// for the KVM's key, and turning configuration off refuses everything after it.
fn last(name: &str) -> bool {
    matches!(name, "software-switching" | "software-config")
        || name.strip_prefix("host").and_then(|n| n.strip_suffix("-control")).is_some()
}

/// The settings a restore applies first, in this order: how many profiles, then which one is active, then each
/// profile (they name keymaps and arrangements, restored before them).
fn profile_block() -> Vec<String> {
    let mut out = vec!["profiles".to_string(), "profile".to_string(), "remember-profile".to_string()];
    for i in 0..kvm_proto::ctrl::MAX_PROFILES {
        for part in ["name", "modes", "routes", "arrangement", "keymap", "fallback"] {
            out.push(format!("profile{i}-{part}"));
        }
    }
    out
}

/// Restores `backup`: a copy of the KVM's settings first, then whatever differs, in an order that works (keymaps,
/// arrangements, the profiles, the other settings, the devices), one save, and last the settings that may wait for the
/// KVM's key (`waiting` is called while it waits). Configuration from software must be allowed.
#[maybe_async::maybe_async]
pub async fn restore(
    c: &mut Client,
    backup: &Envelope,
    source: Source,
    before: Before,
    mut waiting: impl FnMut(),
) -> Result<RestoreReport, Error> {
    if !backup.format_known() || !backup.kvm.is_present() {
        return Err(Error::Device(ErrorCode::InvalidValue));
    }
    if c.status().await?.flags & status_flags::SW_CONFIG_ALLOWED == 0 {
        return Err(Error::Device(ErrorCode::Locked));
    }
    let live = capture(c, source, Reason::BeforeRestore).await?;
    let failed = |e: io::Error| Error::Transport(fl!("backup-not-written", reason = e.to_string()));
    let before = match &before {
        Before::Backups => Some(save_backup(&live, None).map_err(failed)?),
        Before::Folder(f) => Some(save_backup(&live, Some(f)).map_err(failed)?),
        Before::Skip => None,
    };
    let mut r = RestoreReport { before, ..RestoreReport::default() };
    match (&backup.settings.keymaps, &live.settings.keymaps) {
        (Some(b), Some(l)) => restore_keymaps(c, b, l, &mut r).await?,
        _ => r.skipped.push(("keymaps".into(), fl!("backup-skip-not-in-backup"))),
    }
    restore_arrangements(c, backup, &live, &mut r).await?;
    let block = profile_block();
    // Those that make the PCs enumerate the KVM again come after the others (alphabetical within each).
    let mut rest =
        backup.settings.config.keys().filter(|n| !block.contains(n) && !last(n)).cloned().collect::<Vec<_>>();
    rest.sort_by_key(|n| reenumerates(n));
    let mut moved = false;
    for name in block.iter().chain(&rest) {
        moved |= apply(c, backup, &live, name, &mut r, &mut waiting).await? && reenumerates(name);
    }
    if moved {
        settle(c).await?;
    }
    restore_devices(c, backup, &mut r).await;
    c.save().await?;
    let late = backup.settings.config.keys().filter(|n| last(n)).cloned().collect::<Vec<_>>();
    for name in &late {
        apply(c, backup, &live, name, &mut r, &mut waiting).await?;
    }
    Ok(r)
}

/// A setting whose change can make the PCs enumerate the KVM again, which takes away the handle this program has open
/// to it: the absolute pointer, the virtual gamepad, the polling rate and Vial change its interfaces, and so can a
/// device's mode (mirrored or not), also through the active profile. A restore that went on over the old handle lost
/// every setting after the first of these (2026-12-21: hotkeys, layouts, screen hop's resistance and corner).
fn reenumerates(name: &str) -> bool {
    matches!(name, "abs-pointer" | "abs-separate" | "gamepad" | "polling" | "vial" | "profile")
        || name.starts_with("mode-")
        || name.strip_prefix("profile").is_some_and(|rest| rest.ends_with("-modes"))
}

/// How long [`settle`] waits for the link to drop after a setting that may make the PCs enumerate the KVM again. It
/// went within 0.4 s on the first board (2026-12-21).
const SETTLE: crate::time::Duration = crate::time::Duration::from_millis(1500);

/// After settings that may make the PCs enumerate the KVM again ([`reenumerates`]): waits up to [`SETTLE`] for the
/// link to drop, and opens the KVM again once it has, before the next request finds the handle gone. One that
/// presents the same as before keeps its link: then the wait is all. Over USB only; the wireless module's link stays.
#[maybe_async::maybe_async]
async fn settle(c: &mut Client) -> Result<(), Error> {
    if c.link() != crate::transport::Link::Usb {
        return Ok(());
    }
    let until = crate::time::Instant::now() + SETTLE;
    while crate::time::Instant::now() < until {
        crate::time::pause(crate::time::Duration::from_millis(100)).await;
        match c.status().await {
            Ok(_) => {}
            Err(e) if c.lost(&e) => return c.reopen().await,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// One setting ([`restore_setting`]). If the link was lost before it arrived, the KVM having enumerated again after an
/// earlier one, the KVM is opened again and the setting sent once more. Ok(true): it was set.
#[maybe_async::maybe_async]
async fn apply(
    c: &mut Client,
    backup: &Envelope,
    live: &Envelope,
    name: &str,
    r: &mut RestoreReport,
    waiting: &mut impl FnMut(),
) -> Result<bool, Error> {
    match restore_setting(c, backup, live, name, r, waiting).await {
        Err(lost) => {
            c.reopen().await.map_err(|_| lost)?;
            restore_setting(c, backup, live, name, r, waiting).await
        }
        done => done,
    }
}

/// One setting, if the backup has it and it differs from the KVM's: set, or skipped with the reason (both in `r`).
/// Ok(true): it was set. Err: the link to the KVM was lost ([`Client::lost`]), nothing in `r`.
#[maybe_async::maybe_async]
async fn restore_setting(
    c: &mut Client,
    backup: &Envelope,
    live: &Envelope,
    name: &str,
    r: &mut RestoreReport,
    waiting: &mut impl FnMut(),
) -> Result<bool, Error> {
    let Some(text) = backup.settings.config.get(name) else { return Ok(false) };
    if live.settings.config.get(name) == Some(text) {
        return Ok(false);
    }
    let Some(key) = names::config_key(name) else {
        r.skipped.push((name.to_string(), fl!("backup-skip-unknown-setting")));
        return Ok(false);
    };
    let v = match names::parse_value(key, text) {
        Ok(v) => v,
        Err(why) => {
            r.skipped.push((name.to_string(), why));
            return Ok(false);
        }
    };
    let done = match v {
        ConfigValue::SwSwitchAllowed(true) | ConfigValue::SwConfigAllowed(true) => {
            c.allow_software(v, &mut *waiting).await
        }
        ConfigValue::BtControl(i, true) => c.allow_host(i + 1, true, &mut *waiting).await,
        _ => c.set_config(v).await.map(|_| ()),
    };
    match done {
        Ok(()) => {
            r.restored.push(format!("{name} = {text}"));
            Ok(true)
        }
        Err(e) if c.lost(&e) => Err(e),
        Err(e) => {
            r.skipped.push((name.to_string(), refused(e)));
            Ok(false)
        }
    }
}

#[maybe_async::maybe_async]
async fn restore_keymaps(
    c: &mut Client,
    b: &KeymapsMirror,
    l: &KeymapsMirror,
    r: &mut RestoreReport,
) -> Result<(), Error> {
    for (k, km) in b.keymaps.iter().enumerate().take(kvm_map::KEYMAPS) {
        let now = l.keymaps.get(k);
        for (layer, codes) in km.layers.iter().enumerate().take(kvm_map::LAYERS) {
            let what = format!("keymap{k}-layer{layer}");
            if now.and_then(|n| n.layers.get(layer)) == Some(codes) {
                continue;
            }
            match unpack_codes(codes, kvm_map::POSITIONS) {
                None => r.skipped.push((what, fl!("backup-skip-damaged"))),
                Some(codes) => match c.set_keycodes(k as u8, layer as u8, 0, &codes).await {
                    Ok(()) => r.restored.push(what),
                    Err(e) => r.skipped.push((what, refused(e))),
                },
            }
        }
        for (layer, rules) in km.axes.iter().enumerate().take(kvm_map::LAYERS) {
            let what = format!("keymap{k}-layer{layer}-axes");
            let was = now.and_then(|n| n.axes.get(layer)).and_then(rules_back);
            let Some(want) = rules_back(rules) else {
                r.skipped.push((what, fl!("backup-skip-damaged")));
                continue;
            };
            let mut set = 0;
            for (input, rule) in want.iter().enumerate() {
                if was.as_ref().is_some_and(|w| w[input] == *rule) {
                    continue;
                }
                match c.set_axis_rule(k as u8, layer as u8, input as u8, *rule).await {
                    Ok(()) => set += 1,
                    Err(e) => r.skipped.push((format!("{what}-{}", keycodes::AXES[input]), refused(e))),
                }
            }
            if set > 0 {
                r.restored.push(what);
            }
        }
    }
    if b.macros != l.macros {
        match b64_decode(&b.macros) {
            // A damaged buffer is never written: it would replace every macro.
            None => r.skipped.push(("macros".into(), fl!("backup-skip-damaged"))),
            Some(after) if after.len() > kvm_map::keymap::MACRO_BUFFER => {
                r.skipped.push(("macros".into(), fl!("backup-skip-damaged")))
            }
            Some(after) => {
                let before = c.macros().await?;
                match c.set_macros(&before, &after).await {
                    Ok(()) => r.restored.push("macros".into()),
                    Err(e) => r.skipped.push(("macros".into(), refused(e))),
                }
            }
        }
    }
    for (name, value) in &b.settings {
        let what = format!("setting-{name}");
        if l.settings.get(name) == Some(value) {
            continue;
        }
        let Some((_, qsid, _)) = keycodes::SETTINGS.iter().find(|(n, _, _)| n == name) else {
            r.skipped.push((what, fl!("backup-skip-unknown-setting")));
            continue;
        };
        let v = match value {
            serde_json::Value::Bool(b) => Some(u32::from(*b)),
            serde_json::Value::Number(n) => n.as_u64().and_then(|n| u32::try_from(n).ok()),
            _ => None,
        };
        let Some(v) = v else {
            r.skipped.push((what, fl!("backup-skip-damaged")));
            continue;
        };
        match c.set_map_setting(*qsid, v).await {
            Ok(()) => r.restored.push(format!("{what} = {value}")),
            Err(e) => r.skipped.push((what, refused(e))),
        }
    }
    for kind in Dynamic::ALL {
        let label = match kind {
            Dynamic::TapDance => "tap-dance",
            Dynamic::Combo => "combo",
            Dynamic::KeyOverride => "key-override",
            Dynamic::AltRepeat => "alt-repeat",
        };
        let now = entries(l, kind);
        for (index, bytes) in entries(b, kind) {
            let what = format!("{label}{index}");
            if now.get(index as usize).is_some_and(|(_, n)| *n == bytes) {
                continue;
            }
            let Some(bytes) = bytes else {
                r.skipped.push((what, fl!("backup-skip-damaged")));
                continue;
            };
            match c.set_map_entry(kind, index, &bytes).await {
                Ok(()) => r.restored.push(what),
                Err(e) => r.skipped.push((what, refused(e))),
            }
        }
    }
    Ok(())
}

#[maybe_async::maybe_async]
async fn restore_arrangements(
    c: &mut Client,
    backup: &Envelope,
    live: &Envelope,
    r: &mut RestoreReport,
) -> Result<(), Error> {
    for (a, arr) in backup.settings.arrangements.iter().enumerate().take(MAX_ARRANGEMENTS) {
        let what = format!("arrangement{a}");
        let now = live.settings.arrangements.get(a);
        if now == Some(arr) {
            continue;
        }
        // Every screen slot: the backup's, or free. A screen whose host this version doesn't know leaves the
        // arrangement as it is.
        let mut screens = [Screen::NONE; MAX_SCREENS];
        let mut unknown = false;
        for s in &arr.screens {
            match (screens.get_mut(s.slot as usize), s.screen()) {
                (Some(slot), Some(screen)) => *slot = screen,
                _ => unknown = true,
            }
        }
        if unknown {
            r.skipped.push((what, fl!("backup-skip-damaged")));
            continue;
        }
        let name = kvm_proto::ctrl::ProfileName::new(&arr.name);
        let mut done = c.set_config(ConfigValue::ArrangementName(a as u8, name)).await.map(|_| ());
        for (slot, s) in screens.iter().enumerate() {
            if done.is_err() {
                break;
            }
            done = c.set_config(ConfigValue::Screen(a as u8, slot as u8, *s)).await.map(|_| ());
        }
        match done {
            Ok(()) => r.restored.push(what),
            Err(e) => r.skipped.push((what, refused(e))),
        }
    }
    Ok(())
}

/// The devices' calibrations and field overrides: only onto the same device on the same port (the KVM keeps them by
/// the device's identity), and only those that differ; an override slot the backup doesn't have is cleared.
#[maybe_async::maybe_async]
async fn restore_devices(c: &mut Client, backup: &Envelope, r: &mut RestoreReport) {
    for m in &backup.settings.devices {
        let what = m.name.clone();
        let Some(d) = Device::from_name(&m.name) else {
            r.skipped.push((what, fl!("backup-skip-damaged")));
            continue;
        };
        let now = match capture_device(c, d).await {
            Ok(Some(now)) => now,
            _ => {
                r.skipped.push((what, fl!("backup-skip-device-absent")));
                continue;
            }
        };
        if now.identity != m.identity {
            r.skipped.push((what, fl!("backup-skip-other-device")));
            continue;
        }
        let mut failed = None;
        for a in m.axes.iter().filter(|a| !now.axes.contains(a)) {
            let Some(axis) = (0..kvm_hid::gamepad::AXES).find(|i| pad_axis_name(*i) == a.axis) else {
                failed = Some(fl!("backup-skip-damaged"));
                continue;
            };
            let cal = kvm_proto::ctrl::AxisCal { min: a.min, centre: a.centre, max: a.max, deadzone: a.deadzone };
            if let Err(e) = c.set_calibration(d, axis as u8, cal).await {
                failed = Some(refused(e));
            }
        }
        for slot in 0..MAX_OVERRIDES as u8 {
            let want = m.overrides.iter().find(|o| o.slot == slot);
            if want == now.overrides.iter().find(|o| o.slot == slot) {
                continue;
            }
            let o = match want.map(OverrideMirror::field_override) {
                Some(None) => {
                    failed = Some(fl!("backup-skip-damaged"));
                    continue;
                }
                Some(o) => o,
                None => None,
            };
            if let Err(e) = c.set_field_override(d, slot, o).await {
                failed = Some(refused(e));
            }
        }
        match failed {
            Some(why) => r.skipped.push((what, why)),
            None if now.axes != m.axes || now.overrides != m.overrides => r.restored.push(what),
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kvm_proto::ctrl::{FieldOverride, Host};

    fn sim() -> Client {
        Client::new(Box::new(crate::sim::SimTransport::new()))
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("odkvm-backup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_name_time_reads_back_as_the_time_it_was_written_for() {
        for t in [0, 951_782_400, 1_796_788_002, 4_107_542_399] {
            assert_eq!(parse_timestamp(&timestamp(t)), Some(t), "{}", timestamp(t));
        }
        assert_eq!(format_minutes(1_796_788_002), "2026-12-09 03:46 UTC");
        for bad in ["", "20261209", "20261309-010642", "2026120901-0642", "20261209-250642"] {
            assert_eq!(parse_timestamp(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_list_reads_why_and_when_from_the_name_and_the_kvm_from_the_file() {
        let dir = temp("describe");
        let env = capture(&mut sim(), Source::Cli, Reason::BeforeFlash).unwrap();
        let good = dir.join("before-flash-20261209-010642.json");
        save_to(&good, &env).unwrap();
        let bad = dir.join("kvm-settings-20261208-235900.json");
        std::fs::write(&bad, b"not a backup").unwrap();
        let listed = describe(&[good.clone(), bad.clone()]);
        assert_eq!(listed[0].reason, Reason::BeforeFlash);
        assert_eq!(listed[0].made, parse_timestamp("20261209-010642"));
        assert_eq!(listed[0].kvm.as_ref(), Some(&env.kvm));
        assert_eq!(listed[1].reason, Reason::Manual);
        assert!(listed[1].made.is_some());
        assert_eq!(listed[1].kvm, None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn base64_round_trips_and_refuses_garbage() {
        for data in [&b""[..], b"a", b"ab", b"abc", b"abcd", &[0x00; 17], &[0xFF; 4]] {
            assert_eq!(b64_decode(&b64_encode(data)).unwrap(), data, "{data:?}");
        }
        assert_eq!(b64_encode(b"ab"), "YWI=");
        for bad in ["YW=I", "Y===", "YWI", "YW!=", "=AAA"] {
            assert_eq!(b64_decode(bad), None, "{bad}");
        }
    }

    #[test]
    fn dates_are_civil() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(1_700_000_000), "2023-11-14T22:13:20Z");
        assert_eq!(format_utc(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(timestamp(1_700_000_000), "20231114-221320");
    }

    #[test]
    fn entries_and_rules_round_trip() {
        let codes: Vec<u16> = (0..16).collect();
        assert_eq!(unpack_codes(&pack_codes(&codes), 16).unwrap(), codes);
        assert!(unpack_codes("0001,0002", 16).is_none() && unpack_codes("zz", 1).is_none());
        // A disabled key override is kept as it is, not taken for an unused one.
        let ko = [0x04, 0, 0x05, 0, 0x03, 0, 0x01, 0, 0, kvm_map::keymap::ko::ONE_MOD];
        let m = KeyOverrideMirror::from_wire(3, &ko).unwrap();
        assert!(!m.options.contains(&"enabled".to_string()));
        assert_eq!(m.bytes().unwrap(), ko);
        let combo = [0x04, 0, 0x05, 0, 0, 0, 0, 0, 0x06, 0];
        let m = ComboMirror::from_wire(0, &combo).unwrap();
        assert_eq!((m.keys.len(), m.bytes().unwrap()), (2, combo.to_vec()));
        let mut rules = vec![kvm_map::axes::Rule::TRANSPARENT; kvm_map::axes::INPUTS];
        rules[kvm_map::axes::input::X] = kvm_map::axes::Rule::default_for(kvm_map::axes::input::X);
        let m = rules_mirror(&rules);
        assert_eq!(m.keys().collect::<Vec<_>>(), ["x"], "only the rule that isn't transparent");
        assert_eq!(rules_back(&m).unwrap(), rules);
        let o = FieldOverride {
            iface: 1,
            report_id: 2,
            bit: 17,
            bits: 8,
            flags: kvm_proto::ctrl::field::SIGNED,
            target: 5,
        };
        assert_eq!(OverrideMirror::from_override(0, &o).field_override(), Some(o));
        let s = Screen {
            host: Some(Host::Pc2),
            w: 1920,
            h: 1080,
            scale: 125,
            desk: [0, -1080],
            at: [10, 0],
            off: true,
            fixed: false,
        };
        assert_eq!(ScreenMirror::from_screen(3, &s).screen(), Some(s));
    }

    #[test]
    fn a_backup_restores_what_changed_since() {
        let mut c = sim();
        let backup = capture(&mut c, Source::Cli, Reason::Manual).unwrap();
        assert!(backup.format_known() && backup.kvm.is_present());
        assert_eq!(backup.settings.arrangements.len(), MAX_ARRANGEMENTS);
        let km = backup.settings.keymaps.as_ref().unwrap();
        assert_eq!((km.keymaps.len(), km.keymaps[0].layers.len()), (kvm_map::KEYMAPS, kvm_map::LAYERS));
        assert!(km.settings.contains_key("tapping-term") && backup.settings.config.contains_key("led-brightness"));
        // Nothing changed: nothing to do.
        assert_eq!(diff(&backup, &capture(&mut c, Source::Cli, Reason::Manual).unwrap()), vec![]);
        let r = restore(&mut c, &backup, Source::Cli, Before::Skip, || panic!("no key")).unwrap();
        assert_eq!((r.restored.len(), r.skipped.len(), r.before), (0, 0, None));

        // A setting, a key, a profile's name and a tap dance changed: those come back, and only those.
        c.set_config(ConfigValue::LedBrightness(200)).unwrap();
        c.set_config(ConfigValue::ProfileName(1, kvm_proto::ctrl::ProfileName::new("other"))).unwrap();
        c.set_keycodes(1, 2, 0, &[0x0004; 3]).unwrap();
        c.set_map_entry(Dynamic::TapDance, 4, &[0x04, 0, 0x05, 0, 0, 0, 0, 0, 200, 0]).unwrap();
        let live = capture(&mut c, Source::Cli, Reason::Manual).unwrap();
        let whats: Vec<String> = diff(&backup, &live).into_iter().map(|d| d.what).collect();
        assert_eq!(whats, ["led-brightness", "profile1-name", "keymap1-layer2", "tap-dances"]);
        let dir = temp("restore");
        let r = restore(&mut c, &backup, Source::Cli, Before::Folder(dir.clone()), || panic!("no key")).unwrap();
        assert_eq!(r.skipped, vec![]);
        assert_eq!(r.restored.len(), 4, "{:?}", r.restored);
        let before = r.before.unwrap();
        assert!(file_time(&before).is_some() && load_from(&before).unwrap().settings == live.settings);
        assert_eq!(diff(&backup, &capture(&mut c, Source::Cli, Reason::Manual).unwrap()), vec![]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Setting the absolute pointer or the virtual gamepad makes the PCs enumerate the KVM again, and the handle this
    /// program had open is gone ("No such device"). The restore opens the KVM again and goes on; until 0.1.80 every
    /// setting after the first of these was skipped (2026-12-21: hotkeys, layouts, screen hop's resistance and
    /// corner, a wireless host's pointer).
    #[test]
    fn a_restore_goes_on_after_the_kvm_enumerates_again() {
        use crate::transport::{Link, Report, Transport};
        use kvm_proto::ctrl::{DeviceMsg, Request};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};

        /// The simulator on a PC port, gone after it answers a setting that changes its interfaces, until reopened.
        struct Replugging {
            sim: crate::sim::SimTransport,
            /// Answered a setting that changes the interfaces: gone after the answer is read.
            going: bool,
            gone: bool,
            reopens: Arc<AtomicUsize>,
        }
        impl Transport for Replugging {
            fn write(&mut self, r: &Report) -> Result<(), String> {
                if self.gone {
                    return Err("No such device (os error 19)".into());
                }
                if let Ok((_, Request::SetConfig(v))) = Request::decode(r) {
                    self.going |= matches!(v, ConfigValue::Gamepad(_) | ConfigValue::AbsPointer(_) | ConfigValue::AbsSeparate(_));
                }
                self.sim.write(r)
            }
            fn read(&mut self, timeout: std::time::Duration) -> Result<Option<Report>, String> {
                if self.gone {
                    return Err("No such device (os error 19)".into());
                }
                let r = self.sim.read(timeout)?;
                if r.is_some_and(|r| matches!(DeviceMsg::decode(&r), Ok(DeviceMsg::Response { .. }))) && self.going {
                    self.going = false;
                    self.gone = true;
                }
                Ok(r)
            }
            fn describe(&self) -> String {
                self.sim.describe()
            }
            fn link(&self) -> Link {
                Link::Usb
            }
            fn reopen(&mut self) -> Result<(), String> {
                self.gone = false;
                self.reopens.fetch_add(1, Ordering::SeqCst);
                Ok(())
            }
        }

        let reopens = Arc::new(AtomicUsize::new(0));
        let t =
            Replugging { sim: crate::sim::SimTransport::new(), going: false, gone: false, reopens: reopens.clone() };
        let mut c = Client::new(Box::new(t));
        let mut backup = capture(&mut c, Source::Cli, Reason::Manual).unwrap();
        let config = &mut backup.settings.config;
        let flip = |v: &str, a: &str, b: &str| if v == a { b.to_string() } else { a.to_string() };
        let gamepad = flip(&config["gamepad"], "off", "hid");
        let abs = flip(&config["abs-pointer"], "off", "on");
        config.insert("gamepad".into(), gamepad);
        config.insert("abs-pointer".into(), abs);
        // Alphabetically after both: these were lost.
        config.insert("hop-corner".into(), "77".into());
        config.insert("hop-units-pc2".into(), "logical".into());
        config.insert("hop-mapping-pc1".into(), "main-screen".into());
        config.insert("led-brightness".into(), "5".into());
        let r = restore(&mut c, &backup, Source::Cli, Before::Skip, || panic!("no key")).unwrap();
        assert_eq!(r.skipped, vec![]);
        assert_eq!(r.restored.len(), 6, "{:?}", r.restored);
        // The ones that change the interfaces last, each followed by the KVM coming back.
        assert!(r.restored[4..].iter().all(|x| x.starts_with("abs-pointer") || x.starts_with("gamepad")));
        assert_eq!(reopens.load(Ordering::SeqCst), 2);
        assert_eq!(diff(&backup, &capture(&mut c, Source::Cli, Reason::Manual).unwrap()), vec![]);
    }

    #[test]
    fn configuration_turned_off_in_a_backup_comes_last() {
        let mut c = sim();
        let mut backup = capture(&mut c, Source::Cli, Reason::Manual).unwrap();
        backup.settings.config.insert("software-config".into(), "off".into());
        backup.settings.config.insert("led-brightness".into(), "99".into());
        backup.settings.config.insert("standby-glow".into(), "on".into());
        let r = restore(&mut c, &backup, Source::Cli, Before::Skip, || {}).unwrap();
        assert_eq!(r.skipped, vec![]);
        assert_eq!(r.restored.last().map(String::as_str), Some("software-config = off"));
        // Locked now: a restore is refused as a whole, not half-applied.
        assert!(matches!(
            restore(&mut c, &backup, Source::Cli, Before::Skip, || {}),
            Err(Error::Device(ErrorCode::Locked))
        ));
    }

    #[test]
    fn a_device_s_calibration_goes_only_to_the_same_device() {
        let mut c = sim();
        let mut backup = capture(&mut c, Source::Cli, Reason::Manual).unwrap();
        assert!(!backup.settings.devices.is_empty());
        let o = OverrideMirror {
            slot: 2,
            interface: 0,
            report_id: 0,
            bit: 8,
            bits: 8,
            target: "pad3".into(),
            ..Default::default()
        };
        backup.settings.devices[0].overrides.push(o.clone());
        let mut stranger = backup.clone();
        stranger.settings.devices[0].identity = "00000001".into();
        let r = restore(&mut c, &stranger, Source::Cli, Before::Skip, || {}).unwrap();
        assert_eq!(r.skipped, vec![(stranger.settings.devices[0].name.clone(), fl!("backup-skip-other-device"))]);
        let r = restore(&mut c, &backup, Source::Cli, Before::Skip, || {}).unwrap();
        assert_eq!((r.restored, r.skipped), (vec![backup.settings.devices[0].name.clone()], vec![]));
        let d = Device::from_name(&backup.settings.devices[0].name).unwrap();
        assert_eq!(c.field_override(d, 2).unwrap(), o.field_override());
    }

    #[test]
    fn a_damaged_macro_buffer_is_never_written() {
        let mut c = sim();
        let mut backup = capture(&mut c, Source::Cli, Reason::Manual).unwrap();
        backup.settings.keymaps.as_mut().unwrap().macros = "not base64!".into();
        let r = restore(&mut c, &backup, Source::Cli, Before::Skip, || {}).unwrap();
        assert_eq!(r.skipped, vec![("macros".to_string(), fl!("backup-skip-damaged"))]);
    }

    #[test]
    fn backups_are_listed_newest_first_and_the_oldest_go() {
        let dir = temp("rotate");
        for (prefix, n) in [("kvm-settings", 12), ("before-flash", 11), ("before-restore", 11)] {
            for i in 0..n {
                std::fs::write(dir.join(format!("{prefix}-202611{:02}-000000.json", i + 1)), "{}").unwrap();
            }
        }
        std::fs::write(dir.join("notes.json"), "{}").unwrap();
        rotate(&dir);
        let count = |p: &str| {
            std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .filter(|e| e.file_name().to_string_lossy().starts_with(p))
                .count()
        };
        assert_eq!(
            (count("kvm-settings"), count("before-flash"), count("before-restore"), count("notes")),
            (10, 10, 11, 1)
        );
        let _ = std::fs::remove_dir_all(&dir);
        let names = [
            "before-flash-20261101-000000.json",
            "kvm-settings-20261102-000000.json",
            "before-restore-20261103-000000.json",
        ];
        let mut times: Vec<String> = names.iter().map(|n| file_time(Path::new(n)).unwrap()).collect();
        times.sort_by(|a, b| b.cmp(a));
        assert_eq!(times[0], "20261103-000000");
        assert_eq!(file_time(Path::new("notes.json")), None);
    }
    #[test]
    fn the_config_section_is_written_and_read_as_nested_key_value_stores() {
        let mut c = sim();
        let backup = capture(&mut c, Source::Cli, Reason::Manual).unwrap();
        let flat = backup.settings.config.clone();
        // The file holds the section as nested key-value stores, not as flat keys.
        let value = serde_json::to_value(&backup.settings).unwrap();
        let config = value["config"].as_object().unwrap();
        let profiles = config["profiles"].as_object().unwrap();
        assert_eq!(profiles["count"], "2", "{profiles:?}");
        assert_eq!(profiles["active"], "0");
        assert_eq!(profiles["00"]["modes"]["keyboard"], "auto");
        assert_eq!(profiles["00"]["routes"]["wireless4"], "follow");
        assert_eq!(profiles["00"]["name"], "work");
        assert!(config["hotkeys"].as_object().unwrap().contains_key("01"));
        let devices = config["devices"].as_object().unwrap();
        assert!(devices["keyboard"]["mode"].is_string());
        let hosts = config["hosts"].as_object().unwrap();
        assert!(hosts.contains_key("01"), "{hosts:?}");
        assert!(config["layouts"].as_object().unwrap().contains_key("pc1"));
        let hop = config["hop"].as_object().unwrap();
        assert!(hop.contains_key("accel"));
        assert!(hop["mapping"].as_object().is_some() && hop["units"].as_object().is_some());
        // The flat profile-block keys are gone from the file.
        assert!(!config.contains_key("profile0-modes"), "{config:?}");
        assert!(!config.contains_key("mode-keyboard"));
        // Round-trip: the file reads back to the same flat map, and the dated copy stays the same shape.
        let dir = temp("nested");
        let p = dir.join("kvm-settings.json");
        save_to(&p, &backup).unwrap();
        let loaded = load_from(&p).unwrap();
        assert_eq!(loaded.settings.config, flat);
        assert_eq!(load_from(&p).unwrap().format, FORMAT);
        let p2 = dir.join("dated.json");
        save_to(&p2, &loaded).unwrap();
        assert_eq!(load_from(&p2).unwrap().settings.config, flat);
        let _ = std::fs::remove_dir_all(&dir);
        // A format-1 backup (the flat section) is still read.
        let flat_json = serde_json::json!({
            "format": 1,
            "settings": { "config": {
                "profiles": "2", "profile": "0", "remember-profile": "off",
                "profile0-name": "work", "profile0-modes": "auto,auto,auto,auto,auto,auto,auto,auto",
                "led-brightness": "99",
            } }
        });
        let old: Envelope = serde_json::from_value(flat_json).unwrap();
        assert!(old.format_known());
        assert_eq!(old.settings.config.get("profile0-name").map(String::as_str), Some("work"));
        assert_eq!(old.settings.config.get("led-brightness").map(String::as_str), Some("99"));
        assert_eq!(old.settings.config.get("profiles").map(String::as_str), Some("2"));
    }
}
