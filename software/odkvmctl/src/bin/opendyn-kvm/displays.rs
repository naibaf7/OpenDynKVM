//! The Displays page: monitors whose input follows the KVM (DDC/CI, `odkvmctl::ddc`). A setting of this computer,
//! saved in `odkvmctl::local` as soon as it changes; the worker applies it on every switch and change of profile the
//! KVM reports.
//!
//! Below them the switch boxes (link-protocol.md §12): those the KVM drives (on a middle rear port, or a front port
//! through an A-to-C cable), whose settings the KVM keeps; and those on this computer's own USB (direct mode,
//! `odkvmctl::direct`), whose settings this computer keeps like the monitors'.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText, Ui};
use kvm_proto::ctrl::{BOX_INPUTS, BoxInfo, BoxSetting, BoxVideo, ChainPort, Host, MAX_PROFILES, PCS, Pc};
use kvm_proto::ext::msg::NO_INPUT;
use odkvmctl::client::Snapshot;
use odkvmctl::ddc::{self, Display, mccs};
use odkvmctl::direct::{self, DirectBox};
use odkvmctl::local::{self, DisplayMode, Local};
use odkvmctl::{fl, names};

use crate::look::{BAD, GOOD, WARN, card, chip, ink, note};
use crate::worker::Wake;

#[derive(Default)]
enum Scan {
    #[default]
    NotYet,
    Running,
    Done(Result<Vec<Display>, String>),
}

#[derive(Default)]
pub struct Displays {
    scan: Arc<Mutex<Scan>>,
    /// Result of the last "Show PCn" test.
    test: Arc<Mutex<Option<Result<String, String>>>>,
    /// Text of the custom-value fields, per monitor and PC.
    custom: Vec<(String, usize, String)>,
}

/// The KVM's profiles as the page lists them: number, name, active.
pub type ProfileRows = Vec<(usize, String, bool)>;

/// The paired Bluetooth hosts as the page lists them: slot, name, address.
pub type HostRows = Vec<(u8, String, String)>;

/// The paired Bluetooth hosts; none without a KVM or without the module.
pub fn host_rows(s: Option<&odkvmctl::client::Snapshot>) -> HostRows {
    s.map(|s| s.bt_bonded().map(|h| (h.slot, h.name.clone(), h.address())).collect()).unwrap_or_default()
}

/// What the page asks of a switch box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxCmd {
    /// One of the KVM's (by its number in the KVM's list): onto an input, blinking, its settings into a slot.
    Select(u8, u8),
    Identify(u8),
    Setting(u8, BoxSetting),
    /// One on this computer's USB.
    Direct(direct::Command),
}

/// What the page shows: the KVM's snapshot (None without a KVM), and the boxes on this computer's USB.
pub struct Context<'a> {
    pub snap: Option<&'a Snapshot>,
    pub direct: &'a [DirectBox],
}

/// One input row of a monitor's card: for a PC, or a Bluetooth host.
struct InputRow {
    /// Index of its "other" field: the PC's index, `PCS` + slot for a host.
    key: usize,
    label: RichText,
    /// The name its "Show" button uses.
    name: String,
    /// The monitor's current input, offered as "Use current" (this computer's own row only).
    current: Option<u16>,
    /// What no input means for it.
    none: String,
}

/// The profiles in use and the active one; without a KVM, every profile by number.
pub fn profile_rows(s: Option<&odkvmctl::client::Snapshot>) -> ProfileRows {
    match s.and_then(|s| s.profiles()) {
        Some((active, count, list)) => {
            list.into_iter().take(count as usize).enumerate().map(|(i, p)| (i, p.name, i == active as usize)).collect()
        }
        None => (0..MAX_PROFILES).map(|i| (i, fl!("profile-n", n = i), false)).collect(),
    }
}

fn mode_label(m: DisplayMode) -> String {
    match m {
        DisplayMode::Follow => fl!("display-follow"),
        DisplayMode::Pc1 => fl!("display-pc1"),
        DisplayMode::Pc2 => fl!("display-pc2"),
        DisplayMode::Pc3 => fl!("display-pc3"),
        DisplayMode::Pc4 => fl!("display-pc4"),
        DisplayMode::Off => fl!("display-off"),
    }
}

fn input_label(v: Option<u16>, none: &str) -> String {
    v.map_or_else(|| none.into(), mccs::input_name)
}

fn parse_hex(s: &str) -> Option<u16> {
    let s = s.trim();
    u16::from_str_radix(s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")).unwrap_or(s), 16).ok()
}

impl Displays {
    /// As if a scan had found `list` (tests: no real monitors are asked).
    #[cfg(test)]
    pub fn found(list: Vec<Display>) -> Displays {
        Displays { scan: Arc::new(Mutex::new(Scan::Done(Ok(list)))), ..Displays::default() }
    }

    /// Looks for monitors in the background (a second or so per monitor).
    pub fn start_scan(&self, wake: Wake) {
        *self.scan.lock().unwrap() = Scan::Running;
        let scan = self.scan.clone();
        crate::background(move || {
            let r = ddc::displays(true).map_err(|e| e.to_string());
            *scan.lock().unwrap() = Scan::Done(r);
            wake();
        });
    }

    fn test(&self, id: String, name: String, value: u16, wake: Wake) {
        let test = self.test.clone();
        *test.lock().unwrap() = None;
        crate::background(move || {
            let r = ddc::set_input(&id, value)
                .map(|()| fl!("display-switched", monitor = name.as_str(), input = mccs::input_name(value)))
                .map_err(|e| format!("{name}: {e}"));
            *test.lock().unwrap() = Some(r);
            wake();
        });
    }

    /// Returns whether `local` changed; `act` takes what the boxes' cards ask.
    pub fn ui(
        &mut self,
        ui: &mut Ui,
        local: &mut Local,
        cx: &Context,
        wake: &Wake,
        act: &mut dyn FnMut(BoxCmd),
    ) -> bool {
        let this_pc = cx.snap.and_then(|s| s.status.asking_pc());
        let profiles = &profile_rows(cx.snap);
        let hosts = &host_rows(cx.snap);
        let board_pcs: Option<Vec<Pc>> = cx.snap.map(|s| s.panel_pcs().collect());
        let mut changed = false;
        if matches!(*self.scan.lock().unwrap(), Scan::NotYet) {
            self.start_scan(wake.clone());
        }
        card(ui, &fl!("displays-title"), |ui| {
            note(ui, fl!("displays-note"));
            note(ui, fl!("displays-two-pcs"));
            note(ui, fl!("displays-ddc-on"));
            ui.horizontal(|ui| {
                let running = matches!(*self.scan.lock().unwrap(), Scan::Running);
                if ui.add_enabled(!running, egui::Button::new(fl!("look-again"))).clicked() {
                    self.start_scan(wake.clone());
                }
                if running {
                    ui.spinner();
                    ui.label(fl!("asking-monitors"));
                }
                match cx.snap.and_then(|s| Some(crate::screens::host_label(s, s.this_host()?))) {
                    Some(name) => chip(ui, &fl!("this-computer-is", pc = name), GOOD),
                    None => chip(ui, &fl!("kvm-not-connected"), WARN),
                }
            });
            if let Some(r) = self.test.lock().unwrap().as_ref() {
                match r {
                    Ok(t) => ui.label(RichText::new(t).color(ink(ui, GOOD))),
                    Err(e) => ui.label(RichText::new(e).color(ink(ui, BAD))),
                };
            }
        });
        ui.add_space(8.0);

        let found = match &*self.scan.lock().unwrap() {
            Scan::Done(Ok(list)) => list.clone(),
            Scan::Done(Err(e)) => {
                card(ui, "", |ui| ui.label(RichText::new(e).color(ink(ui, BAD))));
                Vec::new()
            }
            _ => Vec::new(),
        };
        let done = matches!(*self.scan.lock().unwrap(), Scan::Done(_));
        if done && found.is_empty() {
            card(ui, "", |ui| note(ui, fl!("no-monitor")));
        }
        for d in &found {
            // The board's PCs; without a KVM PC1 and PC2, and any other this monitor has an input for.
            let pcs: Vec<Pc> = match &board_pcs {
                Some(p) => p.clone(),
                None => {
                    let b = local.displays.iter().find(|b| b.id == d.id);
                    Pc::PANEL
                        .iter()
                        .copied()
                        .filter(|pc| pc.has_hub() || b.is_some_and(|b| b.input(pc.index()).is_some()))
                        .collect()
                }
            };
            changed |= self.monitor(ui, d, local, this_pc, &pcs, profiles, hosts, wake);
            ui.add_space(8.0);
        }
        // Saved monitors that are not connected now.
        let gone: Vec<(String, String)> = local
            .displays
            .iter()
            .filter(|b| done && !found.iter().any(|d| d.id == b.id))
            .map(|b| (b.id.clone(), b.name.clone()))
            .collect();
        if !gone.is_empty() {
            card(ui, &fl!("saved-not-connected"), |ui| {
                for (id, name) in gone {
                    ui.horizontal(|ui| {
                        ui.label(&name);
                        note(ui, &id);
                        if ui.small_button(fl!("forget")).clicked() {
                            local.displays.retain(|b| b.id != id);
                            changed = true;
                        }
                    });
                }
            });
        }
        changed |= boxes(ui, local, cx, act);
        changed
    }

    /// One input row of a monitor: the input, an "other" field for one it doesn't list, "Use current", "Show".
    /// Returns whether `value` changed.
    fn input_row(
        &mut self,
        ui: &mut Ui,
        d: &Display,
        options: &[u16],
        value: &mut Option<u16>,
        row: InputRow,
        wake: &Wake,
    ) -> bool {
        let before = *value;
        ui.label(row.label);
        egui::ComboBox::from_id_salt(("input", &d.id, row.key))
            .selected_text(input_label(*value, &row.none))
            .width(200.0)
            .show_ui(ui, |ui| {
                ui.selectable_value(value, None, &row.none);
                for v in options {
                    ui.selectable_value(value, Some(*v), mccs::input_name(*v));
                }
            });
        // A value the monitor doesn't list (some list fewer inputs than they have).
        let slot = match self.custom.iter().position(|(id, k, _)| *id == d.id && *k == row.key) {
            Some(i) => i,
            None => {
                self.custom.push((d.id.clone(), row.key, String::new()));
                self.custom.len() - 1
            }
        };
        let field = &mut self.custom[slot].2;
        let r = ui
            .add(egui::TextEdit::singleline(field).hint_text(fl!("input-other")).min_size(egui::vec2(64.0, 0.0)))
            .on_hover_text(fl!("input-other-hover"));
        if r.lost_focus()
            && let Some(v) = parse_hex(field)
        {
            *value = Some(v);
            field.clear();
        }
        ui.horizontal(|ui| {
            if let Some(cur) = row.current
                && ui.button(fl!("use-current")).on_hover_text(fl!("use-current-hover")).clicked()
            {
                *value = Some(cur);
            }
            if let Some(v) = *value
                && ui.button(fl!("show-target", target = row.name.as_str())).clicked()
            {
                self.test(d.id.clone(), d.name.clone(), v, wake.clone());
            }
        });
        ui.end_row();
        *value != before
    }

    #[allow(clippy::too_many_arguments)]
    fn monitor(
        &mut self,
        ui: &mut Ui,
        d: &Display,
        local: &mut Local,
        this_pc: Option<Pc>,
        pcs: &[Pc],
        profiles: &ProfileRows,
        hosts: &HostRows,
        wake: &Wake,
    ) -> bool {
        let mut changed = false;
        card(ui, &d.name, |ui| {
            ui.horizontal(|ui| {
                note(ui, &d.id);
                match (d.current, &d.error) {
                    (Some(v), _) => chip(ui, &fl!("monitor-shows", input = mccs::input_name(v)), GOOD),
                    (None, Some(_)) => chip(ui, &fl!("not-answering"), BAD),
                    _ => {}
                }
            });
            if let Some(e) = &d.error {
                ui.label(RichText::new(e).color(ink(ui, BAD)));
                return;
            }
            let b = local.binding_mut(&d.id, &d.name);
            // The inputs the monitor lists, the one it shows now, and the ones already chosen.
            let mut options = d.inputs.clone();
            let chosen = b.inputs.iter().flatten().chain(b.bt_inputs.values()).copied();
            for v in d.current.into_iter().chain(chosen) {
                if !options.contains(&v) {
                    options.push(v);
                }
            }
            options.sort_unstable();
            egui::Grid::new(("inputs", &d.id)).num_columns(4).spacing([12.0, 8.0]).show(ui, |ui| {
                for pc in pcs.iter().copied() {
                    let name = pc.name().to_uppercase();
                    let row = InputRow {
                        key: pc.index(),
                        label: RichText::new(fl!("target-input", target = name.as_str())).strong(),
                        current: d.current.filter(|_| this_pc == Some(pc)),
                        name,
                        none: fl!("input-none-pc"),
                    };
                    changed |= self.input_row(ui, d, &options, b.input_mut(pc.index()), row, wake);
                }
                // Bluetooth hosts wired to the monitor too (a laptop, a tablet with a video output): optional.
                for (slot, name, addr) in hosts {
                    let mut v = b.bt_inputs.get(addr).copied();
                    let row = InputRow {
                        key: PCS + *slot as usize,
                        label: RichText::new(fl!("target-input", target = name.as_str()))
                            .strong()
                            .color(ink(ui, crate::bluetooth::violet())),
                        name: name.clone(),
                        current: None,
                        none: fl!("input-none-host"),
                    };
                    if self.input_row(ui, d, &options, &mut v, row, wake) {
                        match v {
                            Some(v) => b.bt_inputs.insert(addr.clone(), v),
                            None => b.bt_inputs.remove(addr),
                        };
                        changed = true;
                    }
                }
            });
            if !hosts.is_empty() {
                note(ui, fl!("displays-hosts-note"));
            }
            ui.add_space(4.0);
            note(ui, fl!("in-each-profile"));
            egui::Grid::new(("profiles", &d.id)).num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                for (i, name, active) in profiles {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(name).strong());
                        if *active {
                            chip(ui, &fl!("active"), GOOD);
                        }
                    });
                    if b.profiles.len() <= *i {
                        b.profiles.resize(*i + 1, DisplayMode::Off);
                    }
                    let mode = &mut b.profiles[*i];
                    let before = *mode;
                    egui::ComboBox::from_id_salt(("display-mode", &d.id, *i))
                        .selected_text(mode_label(*mode))
                        .width(200.0)
                        .show_ui(ui, |ui| {
                            for m in DisplayMode::ALL {
                                // Staying on a PC the board doesn't have isn't offered (but shown if set).
                                if m.pc().is_none_or(|pc| pcs.contains(&pc)) || m == before {
                                    ui.selectable_value(mode, m, mode_label(m));
                                }
                            }
                        });
                    changed |= *mode != before;
                    ui.end_row();
                }
            });
            // An input a profile needs but that isn't chosen.
            // Following takes inputs for two PCs at least (a monitor needn't be wired to every PC: it stays where it is
            // for one it has no input for).
            let missing = profiles.iter().any(|(i, ..)| match b.profiles.get(*i).copied().unwrap_or_default() {
                DisplayMode::Follow => pcs.iter().filter(|pc| b.input(pc.index()).is_some()).count() < 2,
                DisplayMode::Off => false,
                m => m.pc().is_some_and(|pc| b.input(pc.index()).is_none()),
            });
            if missing {
                ui.label(RichText::new(fl!("input-missing")).color(ink(ui, WARN)));
            }
        });
        changed
    }
}

/// Saves the local settings; returns the error to show.
pub fn save(local: &Local) -> Option<String> {
    local::save(local).err().map(|e| fl!("could-not-save", error = e.to_string()))
}

/// A host's name on the page: PC1–PC4, or a wireless host's name.
fn host_name(s: Option<&Snapshot>, h: Host) -> String {
    match h.bt_slot() {
        None => h.name().to_uppercase(),
        Some(n) => {
            s.and_then(|s| s.bt.iter().find(|b| b.slot == n)).map_or_else(|| fl!("host-n", n = n), |b| b.name.clone())
        }
    }
}

/// The hosts a box's input can be: the board's PCs and the paired wireless hosts (without a KVM, every PC), and the
/// one it is set to.
fn box_hosts(s: Option<&Snapshot>, now: Option<Host>) -> Vec<Host> {
    Host::PANEL
        .iter()
        .copied()
        .filter(|h| {
            Some(*h) == now
                || match (s, h.as_pc()) {
                    (None, Some(_)) => true,
                    (None, None) => false,
                    (Some(s), Some(pc)) => s.has_pc(pc),
                    (Some(s), None) => s.bt_bonded().any(|b| Some(b.slot) == h.bt_slot()),
                }
        })
        .collect()
}

fn input_letter(i: u8) -> String {
    char::from(b'A' + i.min(25)).to_string()
}

/// The switch boxes' cards; returns whether `local` changed (a box on this computer's USB set up).
fn boxes(ui: &mut Ui, local: &mut Local, cx: &Context, act: &mut dyn FnMut(BoxCmd)) -> bool {
    let kvm: &[BoxInfo] = cx.snap.map_or(&[], |s| &s.boxes);
    if kvm.is_empty() && cx.direct.is_empty() {
        card(ui, &fl!("boxes-title"), |ui| note(ui, fl!("boxes-none")));
        return false;
    }
    let mut changed = false;
    for b in kvm {
        let Some(s) = cx.snap else { break };
        let (slot, mut setting) = s.box_setting(&b.uid);
        let place = match b.at {
            ChainPort::Pc3 => fl!("box-at-rear", pc = "PC3"),
            ChainPort::Pc4 => fl!("box-at-rear", pc = "PC4"),
            c => c.port().map_or_else(String::new, |p| fl!("box-at-front", port = names::port_title(p))),
        };
        let before = setting;
        let mut cmd = None;
        box_card(ui, cx.snap, &place, &b.uid, b.fw, b.video.as_ref(), &mut setting, &mut cmd);
        match cmd {
            Some(BoxCardCmd::Select(i)) => act(BoxCmd::Select(b.index, i)),
            Some(BoxCardCmd::Identify) => act(BoxCmd::Identify(b.index)),
            None => {}
        }
        if setting != before {
            match slot.or_else(|| s.free_box_slot()) {
                Some(slot) => act(BoxCmd::Setting(slot, setting)),
                None => {
                    ui.label(RichText::new(fl!("boxes-slots-full")).color(ink(ui, WARN)));
                }
            }
        }
        ui.add_space(8.0);
    }
    let settings = local.box_settings();
    for d in cx.direct {
        let mut setting = kvm_core::boxes::setting_of(&settings, &d.uid);
        let before = setting;
        let mut cmd = None;
        let place = fl!("box-at-usb", hop = u32::from(d.hop));
        box_card(ui, cx.snap, &place, &d.uid, d.fw, d.video.as_ref(), &mut setting, &mut cmd);
        match cmd {
            Some(BoxCardCmd::Select(input)) => act(BoxCmd::Direct(direct::Command::Select {
                chain: d.chain,
                hop: d.hop,
                input,
                retrain: setting.retrain,
            })),
            Some(BoxCardCmd::Identify) => {
                act(BoxCmd::Direct(direct::Command::Identify { chain: d.chain, hop: d.hop, seconds: 5 }))
            }
            None => {}
        }
        if setting != before {
            local.set_box(&setting);
            changed = true;
        }
        ui.add_space(8.0);
    }
    changed
}

enum BoxCardCmd {
    Select(u8),
    Identify,
}

/// One box: where it is, what it shows, a button per input, which host each input is, retraining.
#[allow(clippy::too_many_arguments)]
fn box_card(
    ui: &mut Ui,
    s: Option<&Snapshot>,
    place: &str,
    uid: &kvm_proto::ext::Uid,
    fw: u32,
    video: Option<&BoxVideo>,
    setting: &mut BoxSetting,
    cmd: &mut Option<BoxCardCmd>,
) {
    let uid_text: String = uid.iter().map(|b| format!("{b:02x}")).collect();
    card(ui, &fl!("box-title"), |ui| {
        ui.horizontal(|ui| {
            chip(ui, place, GOOD);
            note(ui, &uid_text);
            note(ui, fl!("box-firmware", version = names::version(fw)));
            if ui.small_button(fl!("box-identify")).clicked() {
                *cmd = Some(BoxCardCmd::Identify);
            }
        });
        let Some(v) = video else {
            note(ui, fl!("box-no-video"));
            return;
        };
        ui.horizontal(|ui| {
            ui.label(if v.monitor { fl!("box-monitor-on") } else { fl!("box-monitor-off") });
            for i in 0..v.inputs {
                let label = if v.inputs_hpd & (1 << i) != 0 {
                    fl!("box-input-driven", input = input_letter(i))
                } else {
                    fl!("box-input", input = input_letter(i))
                };
                let shown = v.input == i;
                if ui.add_enabled(!shown, egui::Button::new(label).selected(shown)).clicked() {
                    *cmd = Some(BoxCardCmd::Select(i));
                }
            }
            if v.input == NO_INPUT {
                note(ui, fl!("box-no-input"));
            }
        });
        egui::Grid::new(("box-inputs", &uid_text)).num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            for i in 0..v.inputs.min(BOX_INPUTS as u8) {
                let slot = &mut setting.inputs[i as usize];
                ui.label(RichText::new(fl!("box-input-is", input = input_letter(i))).strong());
                egui::ComboBox::from_id_salt(("box-input", &uid_text, i))
                    .selected_text(slot.map_or_else(|| fl!("box-input-unused"), |h| host_name(s, h)))
                    .width(200.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(slot, None, fl!("box-input-unused"));
                        for h in box_hosts(s, *slot) {
                            ui.selectable_value(slot, Some(h), host_name(s, h));
                        }
                    });
                ui.end_row();
            }
        });
        ui.checkbox(&mut setting.retrain, fl!("box-retrain")).on_hover_text(fl!("box-retrain-hover"));
    });
}
