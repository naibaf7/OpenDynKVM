//! The pages that show and change the KVM: Overview, Ports, Keyboard, Settings, Firmware.

use odkvmctl::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText, Ui};
use kvm_core::config::{LONG_PRESS_RANGE_MS, TAP_MAX_MS};
use kvm_core::engine::{LEARN_MS, UNLOCK_WAIT_MS};
use kvm_core::hotkey::format_spec;
use kvm_proto::ctrl::{
    ConfigValue, Device, Host, Hotkey, HotkeyAction, HotkeyBinding, HotkeyKind, KeyAction, LearnEnd, LinkState,
    MAX_HOTKEYS, MAX_PROFILES, Pc, Polling, Port, PortMode, PortState, ProfileName, Rgb, Routing, Target, VialMode,
    caps, class, diag, selftest, status_flags,
};
use odkvmctl::client::{DeviceSlot, Snapshot};
use odkvmctl::{autostart, fl, i18n, image, local, names};

use crate::look::{self, BAD, GOOD, WARN, card, chip, ink, note};
use crate::worker::{MirrorInfo, MirrorPick, UiCmd};
use crate::{App, accent_of, config, pc_colors, pcs_per_row, switch_target};

/// How often the Firmware page reads the diagnostics while it is shown.
const DIAG_EVERY: Duration = Duration::from_secs(2);

/// How long ago a backup was made (`secs` ago), in words: no time zone is known here for a clock time, which the
/// list's tooltip gives in UTC.
fn age(secs: u64) -> String {
    let (m, h, d) = (secs / 60, secs / 3600, secs / 86_400);
    if m < 1 {
        fl!("backup-age-now")
    } else if h < 1 {
        fl!("backup-age-minutes", count = m)
    } else if d < 1 {
        fl!("backup-age-hours", count = h)
    } else {
        fl!("backup-age-days", count = d)
    }
}

/// A diagnostics grade's colour (`Info`: the card's weak text).
fn grade_color(g: diag::Grade, weak: Color32) -> Color32 {
    match g {
        diag::Grade::Info => weak,
        diag::Grade::Ok => GOOD,
        diag::Grade::Warn => WARN,
        diag::Grade::Bad => BAD,
    }
}

/// A grade's dot: filled in its colour, or a ring for `Info`.
fn grade_dot(ui: &mut Ui, g: diag::Grade, weak: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    let c = grade_color(g, weak);
    if g == diag::Grade::Info {
        ui.painter().circle_stroke(rect.center(), 3.5, egui::Stroke::new(1.0, c));
    } else {
        ui.painter().circle_filled(rect.center(), 4.5, c);
    }
}

/// Diagnostics groups in one grid, so that their values line up: a heading row per group, then its items.
fn diag_column(ui: &mut Ui, id: &str, groups: &[(Option<diag::Group>, Vec<&diag::Item>)], weak: Color32) {
    egui::Grid::new(id).num_columns(3).spacing([8.0, 5.0]).show(ui, |ui| {
        for (k, (group, list)) in groups.iter().enumerate() {
            if k > 0 {
                ui.end_row();
            }
            ui.label("");
            ui.label(RichText::new(names::diag_group(*group)).strong());
            ui.end_row();
            for i in list {
                grade_dot(ui, i.grade, weak);
                let name = ui.label(names::diag_name(i.id));
                let help = names::diag_help(i.id);
                if !help.is_empty() {
                    name.on_hover_text(help);
                }
                let value = RichText::new(names::diag_value(i));
                ui.label(if matches!(i.grade, diag::Grade::Warn | diag::Grade::Bad) {
                    value.color(ink(ui, grade_color(i.grade, weak))).strong()
                } else {
                    value
                });
                ui.end_row();
            }
        }
    });
}

/// The Ports page's device column: the widest of the front ports' and wireless devices' names in the languages, with
/// the mode and routing dropdowns beside it in a 900 px window.
const DEVICE_COLUMN: f32 = 180.0;
/// The Ports page's mode and routing columns (their dropdowns' widths).
const MODE_COLUMN: f32 = 155.0;
const ROUTE_COLUMN: f32 = 170.0;

/// How a line under a device's row on the Ports page looks.
#[derive(Clone, Copy)]
enum Tone {
    /// Grey, as a note.
    Note,
    /// The text colour.
    Plain,
    /// A status colour (made readable on the card).
    Ink(Color32),
}

/// The button that removes an entry of the hotkey list.
pub(crate) const REMOVE: &str = "×";

/// What a hotkey of the list does, as the Keyboard page names it: with the host's and the profile's own names.
pub(crate) fn action_label(s: &Snapshot, a: HotkeyAction) -> String {
    match a {
        HotkeyAction::None => fl!("key-action-none"),
        HotkeyAction::TogglePc => fl!("hotkey-toggle"),
        HotkeyAction::NextHost => fl!("hotkey-next"),
        HotkeyAction::PrevHost => fl!("hotkey-prev"),
        HotkeyAction::SelectHost(h) => fl!("hotkey-host", host = crate::screens::host_label(s, h)),
        HotkeyAction::NextProfile => fl!("hotkey-next-profile"),
        HotkeyAction::PrevProfile => fl!("hotkey-prev-profile"),
        HotkeyAction::SelectProfile(n) => {
            let name = config(s, |v| match v {
                ConfigValue::ProfileName(i, name) if *i == n && !name.as_str().is_empty() => {
                    Some(name.as_str().to_string())
                }
                _ => None,
            });
            fl!("hotkey-profile", profile = name.unwrap_or_else(|| fl!("profile-n", n = n)))
        }
        HotkeyAction::Aux2PortMode => fl!("hotkey-aux2-port"),
    }
}

/// The hotkey list as the KVM has it.
pub(crate) fn hotkey_list(s: &Snapshot) -> [HotkeyBinding; MAX_HOTKEYS] {
    let mut list = [HotkeyBinding::NONE; MAX_HOTKEYS];
    for v in &s.config {
        if let ConfigValue::Hotkey(i, b) = v
            && let Some(slot) = list.get_mut(*i as usize)
        {
            *slot = *b;
        }
    }
    list
}

/// The actions the Keyboard page offers for an entry doing `now`: the wireless ones only with the module, a profile
/// only while it is in use (and whatever the entry does already).
fn offered_actions(s: &Snapshot, now: HotkeyAction) -> Vec<HotkeyAction> {
    let profiles = config(s, |v| if let ConfigValue::ProfileCount(n) = v { Some(*n) } else { None }).unwrap_or(2);
    HotkeyAction::ALL
        .iter()
        .copied()
        .filter(|a| {
            let wireless = matches!(a, HotkeyAction::NextHost | HotkeyAction::PrevHost)
                || matches!(a, HotkeyAction::SelectHost(h) if h.bt_slot().is_some());
            let unused_profile = matches!(a, HotkeyAction::SelectProfile(n) if *n >= profiles);
            // PC3 and PC4 only on a board that has them.
            let missing_pc = matches!(a, HotkeyAction::SelectHost(h) if h.as_pc().is_some_and(|pc| !s.has_pc(pc)));
            *a == now
                || (*a != HotkeyAction::None && !(wireless && !s.has_bluetooth()) && !unused_profile && !missing_pc)
        })
        .collect()
}

/// The keyboard usage of a key in the window (for the simulated keyboard).
fn hid_usage(k: egui::Key) -> Option<u8> {
    use egui::Key as K;
    Some(match k {
        K::Enter => 0x28,
        K::Escape => 0x29,
        K::Backspace => 0x2A,
        K::Tab => 0x2B,
        K::Space => 0x2C,
        K::Minus => 0x2D,
        K::Equals => 0x2E,
        K::OpenBracket => 0x2F,
        K::CloseBracket => 0x30,
        K::Backslash => 0x31,
        K::Semicolon => 0x33,
        K::Quote => 0x34,
        K::Backtick => 0x35,
        K::Comma => 0x36,
        K::Period => 0x37,
        K::Slash => 0x38,
        K::Insert => 0x49,
        K::Home => 0x4A,
        K::PageUp => 0x4B,
        K::Delete => 0x4C,
        K::End => 0x4D,
        K::PageDown => 0x4E,
        K::ArrowRight => 0x4F,
        K::ArrowLeft => 0x50,
        K::ArrowDown => 0x51,
        K::ArrowUp => 0x52,
        // Letters, digits and F1–F24, by name.
        k => return kvm_hid::keys::usage_of(k.name()).filter(|u| matches!(u, 0x04..=0x27 | 0x3A..=0x45 | 0x68..=0x73)),
    })
}

/// Why a hotkey can't be learned now, if it can't.
fn cant_learn(s: &Snapshot) -> Option<String> {
    // A wireless host reaching the KVM over its module can't: what is typed goes to the active target.
    if s.status.asking_bt().is_some() || s.status.asking_pc().is_some_and(|pc| pc != s.status.active) {
        Some(fl!("cant-learn-not-active"))
    } else if !s.ports.iter().any(|p| p.state == PortState::Hosted && p.classes & class::KEYBOARD != 0) {
        Some(fl!("cant-learn-no-keyboard"))
    } else {
        None
    }
}

/// The long-press duration: a slider whose handle sits right above its mark on a bar from 0 to the longest long press.
/// The bar shows what a press does by how long the key is held: a tap up to [`TAP_MAX_MS`], then nothing, then the long
/// press (which fires while the key is still down). Returns the new duration if it was moved.
fn long_press_slider(ui: &mut Ui, mut ms: u16, accent: Color32) -> Option<u16> {
    let (start, end) = (*LONG_PRESS_RANGE_MS.start() as f32, *LONG_PRESS_RANGE_MS.end() as f32);
    let width = ui.available_width().min(460.0);
    // egui insets the handle's travel by its radius, the slider's thickness / 2.5 (`SliderGeometry::handle_radius`).
    let radius = ui.text_style_height(&egui::TextStyle::Body).max(ui.spacing().interact_size.y) / 2.5;
    let moved = ui
        .horizontal(|ui| {
            ui.add_space(width * start / end - radius);
            ui.spacing_mut().slider_width = width * (end - start) / end + 2.0 * radius;
            ui.add(egui::Slider::new(&mut ms, LONG_PRESS_RANGE_MS).step_by(100.0).suffix(" ms")).changed()
        })
        .inner;
    press_timeline(ui, ms, width, accent);
    moved.then_some(ms)
}

fn press_timeline(ui: &mut Ui, long_ms: u16, width: f32, accent: Color32) {
    let max = *LONG_PRESS_RANGE_MS.end() as f32;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 32.0), egui::Sense::hover());
    let x = |ms: u16| rect.left() + rect.width() * ms as f32 / max;
    let bar = |from: f32, to: f32| egui::Rect::from_x_y_ranges(from..=to, rect.top() + 4.0..=rect.top() + 12.0);
    let weak = look::palette(ui).weak;
    let (tap_ink, long_ink) = (ink(ui, GOOD), ink(ui, accent));
    let p = ui.painter();
    p.rect_filled(bar(rect.left(), rect.right()), 4.0, weak.gamma_multiply(0.3));
    p.rect_filled(bar(rect.left(), x(TAP_MAX_MS)), 4.0, GOOD);
    p.rect_filled(bar(x(long_ms), rect.right()), 4.0, accent);
    let font = egui::FontId::proportional(12.0);
    let below = rect.top() + 15.0;
    p.text(egui::pos2(rect.left(), below), egui::Align2::LEFT_TOP, fl!("press-tap"), font.clone(), tap_ink);
    let label = fl!("press-long-from", seconds = i18n::decimal(long_ms as f64 / 1000.0, 1));
    // Near the end the label goes left of the mark, so it stays on the bar.
    let anchor = if x(long_ms) > rect.center().x { egui::Align2::RIGHT_TOP } else { egui::Align2::LEFT_TOP };
    p.text(egui::pos2(x(long_ms), below), anchor, label, font, long_ink);
}

impl App {
    fn pc_card(&self, ui: &mut Ui, s: &Snapshot, pc: Pc) {
        let st = &s.status;
        let k = pc.index();
        // While a Bluetooth host has the input, neither PC is active.
        let active = st.active == pc && st.bt_active == 0;
        let color = look::color32(pc_colors(s)[k]);
        let p = look::palette(ui);
        egui::Frame::new()
            .fill(if active { color.gamma_multiply(0.16) } else { p.card })
            .stroke(egui::Stroke::new(if active { 2.0 } else { 1.0 }, if active { color } else { p.card_stroke }))
            .corner_radius(egui::CornerRadius::same(12))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(pc.name().to_uppercase()).size(22.0).color(ink(ui, color)).strong());
                    if active {
                        chip(ui, &fl!("chip-active"), color);
                    }
                    if st.asking_pc() == Some(pc) {
                        chip(ui, &fl!("chip-this-computer"), look::NEUTRAL);
                    }
                });
                let link = st.links[k];
                let link_color = match link {
                    LinkState::Connected => GOOD,
                    LinkState::Suspended | LinkState::Enumerating => WARN,
                    LinkState::LinkDown => BAD,
                    _ => p.weak,
                };
                ui.label(RichText::new(names::link(link)).color(ink(ui, link_color)));
                if let Some(info) = s.pc(pc) {
                    note(ui, names::pc_line(info));
                }
                let switchable = st.flags & status_flags::SW_SWITCH_ALLOWED != 0;
                let button =
                    egui::Button::new(RichText::new(if active { fl!("showing") } else { fl!("switch-here") }).strong())
                        .min_size(egui::vec2(120.0, 30.0));
                if ui.add_enabled(!active && switchable, button).clicked() {
                    self.switch(pc);
                }
            });
    }

    /// Switches right away in the window, then asks the KVM.
    pub(crate) fn switch(&self, pc: Pc) {
        self.switch_to(switch_target(pc));
    }

    /// Switches to `t` right away in the window (a PC, or a Bluetooth host), then asks the KVM.
    pub(crate) fn switch_to(&self, t: Target) {
        if let Some(snap) = self.shared.lock().unwrap().snap.as_mut() {
            let st = &mut snap.status;
            match t.host().and_then(Host::as_pc) {
                Some(pc) => {
                    st.active = pc;
                    // Leaving a Bluetooth host: the PC buttons light up now, not at the next refresh.
                    st.bt_active = 0;
                }
                _ => {
                    if let Some(slot) = t.bt_host() {
                        st.bt_active = slot;
                    }
                }
            }
        }
        self.send(UiCmd::Switch(t));
    }

    pub(crate) fn overview(&self, ui: &mut Ui, s: &Snapshot) {
        // The PCs as the rear panel has them, left to right; four on two rows (PC1 PC3 / PC4 PC2), or the cards
        // run past the page's right edge.
        let pcs: Vec<Pc> = s.panel_pcs().collect();
        let per_row = pcs_per_row(pcs.len());
        for (i, row) in pcs.chunks(per_row).enumerate() {
            if i > 0 {
                ui.add_space(8.0);
            }
            ui.columns(per_row, |cols| {
                for (col, pc) in cols.iter_mut().zip(row.iter().copied()) {
                    self.pc_card(col, s, pc);
                }
            });
        }
        if s.degraded_board() {
            ui.add_space(8.0);
            note(ui, fl!("board-degraded-note"));
        }
        self.overview_bt(ui, s);
        ui.add_space(8.0);
        card(ui, &fl!("front-ports"), |ui| {
            egui::Grid::new("ports-summary").num_columns(3).spacing([16.0, 6.0]).show(ui, |ui| {
                for port in s.front_ports() {
                    let p = &s.ports[port.index()];
                    ui.label(RichText::new(names::port_title(port)).strong());
                    let product = &s.products[port.index()];
                    ui.label(if p.state == PortState::Empty {
                        "—".to_string()
                    } else if product.is_empty() {
                        fl!("unnamed-device")
                    } else {
                        product.clone()
                    });
                    // The wireless module on this port (an ESP32-C3 board): it serves the wireless hosts, not the PCs.
                    note(
                        ui,
                        if p.state == PortState::Module {
                            fl!("port-module-summary")
                        } else {
                            names::mode(p.effective)
                        },
                    );
                    ui.end_row();
                }
            });
            // A Bluetooth host gets what the normalized and mirrored ports type; passthrough can't go over Bluetooth.
            if let Some(h) = s.bt.iter().find(|h| h.slot == s.status.bt_active) {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(fl!(
                        "host-has-input",
                        host = h.name.as_str(),
                        pc = s.status.active.name().to_uppercase()
                    ))
                    .color(ink(ui, crate::bluetooth::violet())),
                );
            }
        });
        ui.add_space(8.0);
        let st = &s.status;
        card(ui, &fl!("power"), |ui| {
            ui.label(names::power_line(st));
            if let Some((text, bad)) = names::power_warning(st, false) {
                ui.label(RichText::new(text).color(ink(ui, if bad { BAD } else { WARN })));
            } else if let Some(note) = names::power_note(st) {
                look::note(ui, note);
            }
            if st.flags & status_flags::SELFTEST_FAILED != 0 {
                ui.label(
                    RichText::new(fl!("selftest-line", result = names::selftest(st.selftest))).color(ink(ui, BAD)),
                );
            }
        });
        let events = self.shared.lock().unwrap().events.clone();
        if !events.is_empty() {
            ui.add_space(8.0);
            card(ui, &fl!("recent"), |ui| {
                for e in events.iter().take(6) {
                    note(ui, e);
                }
            });
        }
    }

    /// What a device is and how it is doing, for its row: a front port's device, or a Bluetooth device.
    fn device_line(s: &Snapshot, d: Device) -> (String, Color32, String) {
        match (d.port(), d.wireless()) {
            (Some(port), _) => {
                let p = &s.ports[port.index()];
                let color = match p.state {
                    PortState::Empty => Color32::GRAY,
                    PortState::Module => crate::bluetooth::violet(),
                    PortState::Fault | PortState::Unpowered => BAD,
                    _ => GOOD,
                };
                let product = &s.products[port.index()];
                let what = match p.state {
                    PortState::Empty => fl!("no-device"),
                    PortState::Module => fl!("port-module-short"),
                    _ if product.is_empty() => fl!("unnamed-device"),
                    _ => product.clone(),
                };
                (names::port_state(p.state), color, what)
            }
            (None, Some(n)) => {
                let Some(i) = s.device(n) else { return (String::new(), Color32::GRAY, String::new()) };
                let (state, color) = crate::bluetooth::device_state_text(i);
                let kind = names::device_kind(i.appearance);
                let what = if i.name.is_empty() { kind } else { format!("{} · {kind}", i.name) };
                (state, color, what)
            }
            (None, None) => (String::new(), Color32::GRAY, String::new()),
        }
    }

    /// What the old port cards said of a device, under its row (software.md §9): a front port's IDs and speed, the
    /// mode it runs in and why, its kinds, report rate and power, and over-current faults; a wireless device's battery
    /// and signal. Each line with how it looks.
    /// An ESP32 board on `port` that the KVM left alone (it runs other firmware), on a KVM without a module: it may
    /// become the module (`Request::AdoptModule`).
    fn adoptable(s: &Snapshot, port: Port) -> bool {
        let p = &s.ports[port.index()];
        s.status.bt_module == kvm_proto::ctrl::diag::BtModule::Absent
            && !matches!(p.state, PortState::Empty | PortState::Module)
            && kvm_core::bt::dongle_ids(p.vid, p.pid)
    }

    /// Making the board on `port` the module: two presses, as it replaces the board's firmware.
    fn adopt_row(&mut self, ui: &mut Ui, port: Port) {
        let weak = look::palette(ui).weak;
        ui.add(egui::Label::new(RichText::new(fl!("module-adopt-note")).color(weak)).wrap());
        if self.adopt_armed != Some(port) {
            if ui.button(fl!("module-adopt")).clicked() {
                self.adopt_armed = Some(port);
            }
            return;
        }
        ui.label(RichText::new(fl!("module-adopt-really")).color(ink(ui, BAD)));
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new(RichText::new(fl!("module-adopt-confirm")).color(ink(ui, BAD)))).clicked() {
                self.send(UiCmd::AdoptModule(port));
                self.adopt_armed = None;
            }
            if ui.button(fl!("cancel")).clicked() {
                self.adopt_armed = None;
            }
        });
    }

    fn device_details(s: &Snapshot, d: Device) -> Vec<(String, Tone)> {
        let mut lines = Vec::new();
        match (d.port(), d.wireless()) {
            (Some(port), _) => {
                let p = &s.ports[port.index()];
                if p.state == PortState::Empty {
                    return lines;
                }
                lines.push((format!("{:04x}:{:04x} · {}", p.vid, p.pid, names::speed(p.speed)), Tone::Note));
                if p.state == PortState::Module {
                    // Not a device for the PCs: say so, and how to get the port back (software.md §4.13).
                    lines.push((fl!("port-module-note"), Tone::Ink(crate::bluetooth::violet())));
                    return lines;
                }
                let mut running = fl!("running-mode", mode = names::mode(p.effective));
                if p.mode == PortMode::Auto || p.mode != p.effective {
                    running += &format!(" ({})", names::reason(p.reason));
                }
                lines.push((running, Tone::Plain));
                let mut kinds = names::classes(p.classes);
                if p.report_rate_hz > 0 {
                    kinds += &format!(" · {} Hz", p.report_rate_hz);
                }
                if p.max_power_ma > 0 {
                    kinds += &format!(" · {}", fl!("up-to-ma", milliamps = p.max_power_ma));
                }
                lines.push((kinds, Tone::Note));
                if p.faults > 0 {
                    lines.push((fl!("over-current-faults", count = p.faults), Tone::Ink(BAD)));
                }
                if p.no_slot > 0 {
                    lines.push((fl!("port-no-slot", count = p.no_slot), Tone::Ink(WARN)));
                }
            }
            (None, Some(n)) => {
                let Some(i) = s.device(n) else { return lines };
                let mut parts = Vec::new();
                if i.battery <= 100 {
                    parts.push(fl!("battery", percent = i.battery));
                }
                if i.connected() && i.rssi != 0 {
                    parts.push(fl!("link-signal", dbm = i.rssi));
                }
                if !parts.is_empty() {
                    lines.push((parts.join(" · "), Tone::Note));
                }
            }
            (None, None) => {}
        }
        lines
    }

    /// The routings a device in `mode` can have: following, or pinned to a PC, or (but in passthrough, which is a PC's
    /// USB) to a wireless host that is paired; the one it has always.
    fn offered_routes(s: &Snapshot, mode: PortMode, now: Routing) -> Vec<Routing> {
        Routing::ALL
            .iter()
            .copied()
            .filter(|r| match r.pinned().and_then(|h| h.bt_slot()) {
                None => true,
                Some(n) => {
                    *r == now || (mode != PortMode::Passthrough && s.bt.iter().any(|h| h.slot == n && h.bonded()))
                }
            })
            .collect()
    }

    /// The profiles: a tab each (the active one marked), and in the tab every device's mode and routing, with its
    /// name and hop arrangement; then how many are in use.
    fn profiles_card(&mut self, ui: &mut Ui, s: &Snapshot) {
        let Some((active, count, list)) = s.profiles() else { return };
        let locked = s.status.flags & status_flags::SW_CONFIG_ALLOWED == 0;
        let tab = self.profile_tab.filter(|t| *t < count as usize).unwrap_or(active as usize);
        card(ui, &fl!("profiles"), |ui| {
            note(ui, fl!("profiles-note"));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let accent = accent_of(s);
                for (i, p) in list.iter().enumerate().take(count as usize) {
                    let text = if i == active as usize {
                        RichText::new(&p.name).strong().color(ink(ui, accent))
                    } else {
                        RichText::new(&p.name)
                    };
                    if ui.selectable_label(i == tab, text).clicked() {
                        self.profile_tab = Some(i);
                    }
                }
            });
            ui.separator();
            let p = &list[tab];
            let n = tab as u8;
            ui.add_enabled_ui(!locked, |ui| {
                ui.horizontal(|ui| {
                    ui.label(fl!("name"));
                    // The name follows the KVM except while it is being edited.
                    if self.profile_editing != Some(tab) {
                        self.profile_names[tab] = p.name.clone();
                    }
                    let r = ui
                        .add(egui::TextEdit::singleline(&mut self.profile_names[tab]).min_size(egui::vec2(130.0, 0.0)));
                    if r.has_focus() {
                        self.profile_editing = Some(tab);
                    } else if r.lost_focus() {
                        self.profile_editing = None;
                        let name = self.profile_names[tab].trim();
                        if !name.is_empty() && name != p.name {
                            self.set(ConfigValue::ProfileName(n, ProfileName::new(name)));
                        }
                    }
                    ui.add_space(12.0);
                    ui.label(fl!("profile-hop"));
                    // Screen hop's arrangement in this profile (none: off).
                    let hop = s.hop();
                    if let Some(a) = crate::screens::arrangement_picker(
                        ui,
                        egui::IdSalt::new(("profile-hop", tab)),
                        p.arrangement,
                        &hop,
                    ) {
                        self.set(ConfigValue::ProfileArrangement(n, a));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if n == active {
                            chip(ui, &fl!("chip-active"), GOOD);
                        } else if ui.button(fl!("make-active")).clicked() {
                            self.set(ConfigValue::Profile(n));
                        }
                    });
                });
                ui.add_space(6.0);
                let (mut modes, mut routes) = (p.modes, p.routes);
                // A block per device: its row (name, state and product; mode; routing; re-detect), and under it
                // across the card what the old port cards said of it. Fixed columns keep the dropdowns in line.
                const GAP: f32 = 12.0;
                let margin = egui::Margin::symmetric(6, 5);
                let column = |ui: &mut Ui, width: f32, height: f32, add: &mut dyn FnMut(&mut Ui)| {
                    let size = egui::vec2(width, height);
                    ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.set_min_size(size);
                        add(ui);
                    });
                };
                egui::Frame::new().inner_margin(margin).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = GAP;
                        let h = ui.spacing().interact_size.y;
                        column(ui, DEVICE_COLUMN, h, &mut |ui| note(ui, fl!("device")));
                        column(ui, MODE_COLUMN, h, &mut |ui| note(ui, fl!("mode")));
                        column(ui, ROUTE_COLUMN, h, &mut |ui| note(ui, fl!("routing")));
                    });
                });
                let stripe = ui.visuals().faint_bg_color;
                for (row, d) in s.routed_devices().into_iter().enumerate() {
                    let (state, color, what) = Self::device_line(s, d);
                    let fill = if row % 2 == 0 { stripe } else { Color32::TRANSPARENT };
                    egui::Frame::new().fill(fill).corner_radius(4.0).inner_margin(margin).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = GAP;
                            // The device, how it is doing, and what it is on a line of its own (wrapped, never cut).
                            let block = ui
                                .vertical(|ui| {
                                    ui.set_width(DEVICE_COLUMN);
                                    let title = RichText::new(names::device_title(d)).strong();
                                    ui.add(egui::Label::new(title).truncate());
                                    ui.label(RichText::new(&state).color(ink(ui, color)));
                                    ui.add(egui::Label::new(&what).wrap());
                                })
                                .response;
                            let h = block.rect.height();
                            let m = &mut modes[d.index()];
                            column(ui, MODE_COLUMN, h, &mut |ui| {
                                egui::ComboBox::from_id_salt(("mode", tab, d.index()))
                                    .selected_text(names::mode(*m))
                                    .width(MODE_COLUMN)
                                    .show_ui(ui, |ui| {
                                        for mode in d.modes() {
                                            ui.selectable_value(m, *mode, names::mode(*mode));
                                        }
                                    });
                            });
                            let route = &mut routes[d.index()];
                            // A device in passthrough goes to a PC: a wireless host pin makes it follow.
                            if *m == PortMode::Passthrough && route.pinned().is_some_and(|h| h.bt_slot().is_some()) {
                                *route = Routing::Follow;
                            }
                            let mode = *m;
                            column(ui, ROUTE_COLUMN, h, &mut |ui| {
                                ui.add_enabled_ui(mode != PortMode::Off, |ui| {
                                    let host = |h| crate::screens::host_label(s, h);
                                    egui::ComboBox::from_id_salt(("route", tab, d.index()))
                                        .selected_text(names::route(*route, host))
                                        .width(ROUTE_COLUMN)
                                        .show_ui(ui, |ui| {
                                            for r in Self::offered_routes(s, mode, *route) {
                                                ui.selectable_value(route, r, names::route(r, host));
                                            }
                                        });
                                });
                            });
                            if let Some(port) = d.port().filter(|p| s.ports[p.index()].state != PortState::Empty) {
                                column(ui, 0.0, h, &mut |ui| {
                                    if ui.small_button("↻").on_hover_text(fl!("redetect")).clicked() {
                                        self.send(UiCmd::Redetect(port));
                                    }
                                });
                            }
                        });
                        for (text, tone) in Self::device_details(s, d) {
                            let text = RichText::new(text);
                            let text = match tone {
                                Tone::Note => text.color(look::palette(ui).weak),
                                Tone::Plain => text,
                                Tone::Ink(c) => text.color(ink(ui, c)),
                            };
                            ui.add(egui::Label::new(text).wrap());
                        }
                        if let Some(port) = d.port().filter(|p| Self::adoptable(s, *p)) {
                            self.adopt_row(ui, port);
                        }
                    });
                }
                if routes != p.routes {
                    self.set(ConfigValue::ProfileRoutes(n, routes));
                }
                if modes != p.modes {
                    self.set(ConfigValue::ProfileModes(n, modes));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(fl!("profiles-in-use"));
                    let mut k = count;
                    for c in 1..=MAX_PROFILES as u8 {
                        ui.selectable_value(&mut k, c, c.to_string());
                    }
                    if k != count {
                        self.set(ConfigValue::ProfileCount(k));
                    }
                });
                let remember = config(s, |v| if let ConfigValue::RememberProfile(b) = v { Some(*b) } else { None });
                if let Some(mut r) = remember
                    && ui.checkbox(&mut r, fl!("remember-profile")).changed()
                {
                    self.set(ConfigValue::RememberProfile(r));
                }
            });
        });
        ui.add_space(8.0);
    }

    pub(crate) fn ports(&mut self, ui: &mut Ui, s: &Snapshot) {
        self.profiles_card(ui, s);
    }

    pub(crate) fn locked_note(ui: &mut Ui, s: &Snapshot) -> bool {
        let locked = s.status.flags & status_flags::SW_CONFIG_ALLOWED == 0;
        if locked {
            card(ui, "", |ui| {
                ui.label(RichText::new(fl!("config-locked")).color(ink(ui, BAD)));
                note(ui, fl!("config-locked-how"));
            });
            ui.add_space(8.0);
        }
        locked
    }

    /// Has the KVM learn hotkey row `i` from its keyboard.
    pub(crate) fn learn(&mut self, i: usize) {
        self.shared.lock().unwrap().learn = None;
        self.learning = Some((i, Instant::now()));
        self.learn_note = None;
        self.hotkey_error[i] = None;
        self.send(UiCmd::Learn(true));
    }

    /// With the simulator, while a hotkey is learned: the keys pressed in the window are what its keyboard types (as a
    /// boot-protocol report each time they change), since this computer's keyboard isn't on the simulated KVM.
    fn play_sim_keyboard(&mut self, ui: &mut Ui, kb: &std::sync::mpsc::Sender<[u8; 8]>) {
        if self.learning.is_none() {
            // Let go of anything still held when learning ended.
            if self.sim_keys.take().is_some_and(|(m, k)| m != 0 || !k.is_empty()) {
                let _ = kb.send([0; 8]);
            }
            return;
        }
        // The keys mustn't type into a field meanwhile.
        ui.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        let (mut modifiers, mut keys) = self.sim_keys.clone().unwrap_or_default();
        let before = (modifiers, keys.clone());
        ui.input(|i| {
            let m = i.modifiers;
            modifiers = u8::from(m.ctrl) | u8::from(m.shift) << 1 | u8::from(m.alt) << 2 | u8::from(m.mac_cmd) << 3;
            for e in &i.events {
                if let egui::Event::Key { key, physical_key, pressed, repeat: false, .. } = e
                    && let Some(u) = hid_usage(physical_key.unwrap_or(*key))
                {
                    keys.retain(|k| *k != u);
                    if *pressed && keys.len() < 6 {
                        keys.push(u);
                    }
                }
            }
        });
        if (modifiers, keys.clone()) != before || self.sim_keys.is_none() {
            let mut r = [modifiers, 0, 0, 0, 0, 0, 0, 0];
            r[2..2 + keys.len()].copy_from_slice(&keys);
            let _ = kb.send(r);
        }
        self.sim_keys = Some((modifiers, keys));
    }

    /// The KVM's answer to learning: a hotkey goes into its field, to be applied.
    fn learn_outcome(&mut self, s: &Snapshot) {
        let outcome = self.shared.lock().unwrap().learn.take();
        let Some((i, since)) = self.learning else { return };
        let note = match outcome {
            Some(Ok((LearnEnd::Learned, h))) => {
                self.hotkeys[i] = format_spec(&h).to_string();
                // The other entries' hotkeys, by what they do.
                let list = hotkey_list(s);
                let labelled: Vec<(String, Hotkey)> = list
                    .iter()
                    .enumerate()
                    .filter(|(j, b)| *j != i && b.is_used())
                    .map(|(_, b)| (action_label(s, b.action), b.hotkey))
                    .collect();
                let others: Vec<(&str, Hotkey)> = labelled.iter().map(|(l, h)| (l.as_str(), *h)).collect();
                match names::hotkey_warning(&h, &others) {
                    Some(w) => Err(fl!("learned-with-warning", warning = w)),
                    None => Ok(fl!("learned")),
                }
            }
            Some(Ok((end, _))) => Err(fl!("not-learned", why = names::learn_end(end))),
            Some(Err(why)) => Err(why),
            None if since.elapsed() > Duration::from_millis(LEARN_MS as u64 + 2000) => Err(fl!("kvm-no-answer")),
            None => return,
        };
        self.learning = None;
        self.learn_note = Some((i, note));
    }

    pub(crate) fn keyboard(&mut self, ui: &mut Ui, s: &Snapshot) {
        let locked = Self::locked_note(ui, s);
        // A field takes its entry's hotkey whenever that changes on the KVM (and all of them in a fresh window); a
        // hotkey learned or typed, not applied yet, stays until then.
        if !self.hotkeys_loaded {
            self.hotkey_seen = [None; MAX_HOTKEYS];
            self.hotkeys_loaded = true;
        }
        for (i, b) in hotkey_list(s).iter().enumerate() {
            if self.hotkey_seen[i] != Some(b.hotkey) {
                self.hotkey_seen[i] = Some(b.hotkey);
                self.hotkeys[i] =
                    if b.hotkey.kind == HotkeyKind::None { String::new() } else { format_spec(&b.hotkey).to_string() };
            }
        }
        self.learn_outcome(s);
        let sim_keyboard = self.shared.lock().unwrap().sim_keyboard.clone();
        let sim = sim_keyboard.is_some();
        if let Some(kb) = sim_keyboard {
            self.play_sim_keyboard(ui, &kb);
        }
        let cant_learn = cant_learn(s);
        ui.add_enabled_ui(!locked, |ui| {
            card(ui, &fl!("hotkeys"), |ui| {
                let list = hotkey_list(s);
                note(ui, "double:scrolllock · double:rctrl:noswallow · ctrl+alt+1 · f13");
                note(ui, if sim { fl!("learn-hint-sim") } else { fl!("learn-hint") });
                let used: Vec<usize> = (0..MAX_HOTKEYS).filter(|i| list[*i].is_used()).collect();
                if used.is_empty() {
                    note(ui, fl!("hotkeys-none"));
                }
                // Notes go below the rows: in the grid they would widen the field's column and move the buttons.
                let mut notes = Vec::new();
                egui::Grid::new("hotkeys").num_columns(5).spacing([8.0, 8.0]).show(ui, |ui| {
                    for i in used.iter().copied() {
                        let b = list[i];
                        let label = action_label(s, b.action);
                        let mut action = b.action;
                        egui::ComboBox::from_id_salt(("hotkey-action", i))
                            .selected_text(&label)
                            .width(180.0)
                            .show_ui(ui, |ui| {
                                for a in offered_actions(s, b.action) {
                                    ui.selectable_value(&mut action, a, action_label(s, a));
                                }
                            })
                            .response
                            .on_hover_text(fl!("hotkey-action-hover"));
                        if action != b.action {
                            self.set(ConfigValue::Hotkey(i as u8, HotkeyBinding::new(action, b.hotkey)));
                        }
                        let field = egui::vec2(180.0, 0.0);
                        let learning = self.learning.map(|(row, since)| (row == i, since));
                        if let Some((true, since)) = learning {
                            // The countdown fills the field.
                            let left = (LEARN_MS as u64 / 1000).saturating_sub(since.elapsed().as_secs());
                            ui.ctx().request_repaint_after(Duration::from_millis(250));
                            let mut countdown = fl!("press-the-hotkey", seconds = left);
                            ui.add(egui::TextEdit::singleline(&mut countdown).interactive(false).min_size(field));
                            ui.add_enabled(false, egui::Button::new(fl!("apply")));
                            if ui.button(fl!("cancel")).clicked() {
                                self.learning = None;
                                self.send(UiCmd::Learn(false));
                            }
                        } else {
                            let edit = egui::TextEdit::singleline(&mut self.hotkeys[i]).hint_text("ctrl+alt+1");
                            let r = ui.add(edit.min_size(field));
                            let apply = ui.button(fl!("apply")).clicked()
                                || (r.lost_focus() && ui.input(|inp| inp.key_pressed(egui::Key::Enter)));
                            if apply {
                                let text = self.hotkeys[i].trim().to_string();
                                let parsed = if text.is_empty() {
                                    Ok(Hotkey::NONE)
                                } else {
                                    kvm_core::hotkey::parse_spec(&text).map_err(|e| {
                                        fl!("parse-hotkey", value = text.as_str(), error = format!("{e:?}"))
                                    })
                                };
                                match parsed {
                                    Ok(h) => {
                                        self.hotkey_error[i] = None;
                                        self.learn_note = None;
                                        self.set(ConfigValue::Hotkey(i as u8, HotkeyBinding::new(b.action, h)));
                                    }
                                    Err(e) => self.hotkey_error[i] = Some(e),
                                }
                            }
                            let learn = ui
                                .add_enabled(
                                    cant_learn.is_none() && learning.is_none(),
                                    egui::Button::new(fl!("learn")),
                                )
                                .on_hover_text(fl!("learn-hover"));
                            let why = cant_learn.clone().unwrap_or_else(|| fl!("learning-another"));
                            if learn.on_disabled_hover_text(why).clicked() {
                                self.learn(i);
                            }
                        }
                        // A narrow "×", so that the row fits in every language.
                        if ui.button(REMOVE).on_hover_text(fl!("hotkey-remove")).clicked() {
                            if self.learning.is_some_and(|(row, _)| row == i) {
                                self.learning = None;
                                self.send(UiCmd::Learn(false));
                            }
                            if self.learn_note.as_ref().is_some_and(|(row, _)| *row == i) {
                                self.learn_note = None;
                            }
                            self.hotkey_error[i] = None;
                            self.set(ConfigValue::Hotkey(i as u8, HotkeyBinding::NONE));
                        }
                        ui.end_row();
                        let row_note = match &self.learn_note {
                            Some((row, Ok(text))) if *row == i => Some((text.clone(), GOOD)),
                            Some((row, Err(text))) if *row == i => Some((text.clone(), WARN)),
                            _ => self.hotkey_error[i].clone().map(|e| (e, BAD)),
                        };
                        if let Some((text, color)) = row_note {
                            notes.push((format!("{label}: {text}"), color));
                        }
                    }
                });
                for (text, color) in notes {
                    ui.label(RichText::new(text).color(ink(ui, color)));
                }
                // A new entry: after the last one in use, else in the first free one; doing something no entry does
                // yet.
                let after = list.iter().rposition(HotkeyBinding::is_used).map_or(0, |j| j + 1);
                let free = (after..MAX_HOTKEYS).chain(0..after).find(|j| !list[*j].is_used());
                let add = ui
                    .add_enabled(free.is_some(), egui::Button::new(fl!("hotkey-add")))
                    .on_disabled_hover_text(fl!("hotkeys-full", max = MAX_HOTKEYS));
                if add.clicked()
                    && let Some(i) = free
                {
                    let action = offered_actions(s, HotkeyAction::None)
                        .into_iter()
                        .find(|a| *a != HotkeyAction::None && !list.iter().any(|b| b.action == *a))
                        .unwrap_or(HotkeyAction::TogglePc);
                    self.hotkeys[i] = String::new();
                    self.hotkey_error[i] = None;
                    self.set(ConfigValue::Hotkey(i as u8, HotkeyBinding::new(action, Hotkey::NONE)));
                }
                if s.ports.iter().any(|p| p.state == PortState::Passthrough && p.classes & class::KEYBOARD != 0) {
                    note(ui, fl!("passthrough-keyboard-note"));
                }
                let mut tap =
                    config(s, |v| if let ConfigValue::DoubleTapMs(m) = v { Some(*m) } else { None }).unwrap_or(300);
                if ui.add(egui::Slider::new(&mut tap, 100..=1000).text(fl!("double-tap-window"))).changed() {
                    self.set(ConfigValue::DoubleTapMs(tap));
                }
            });
            let tap = config(s, |v| if let ConfigValue::KeyTap(a) = v { Some(*a) } else { None });
            let long = config(s, |v| if let ConfigValue::KeyLong(a) = v { Some(*a) } else { None });
            if let (Some(tap), Some(long)) = (tap, long) {
                ui.add_space(8.0);
                card(ui, &fl!("kvm-key"), |ui| {
                    egui::Grid::new("key-actions").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        let rows = [
                            (fl!("tap"), tap, ConfigValue::KeyTap as fn(KeyAction) -> ConfigValue),
                            (fl!("long-press"), long, ConfigValue::KeyLong),
                        ];
                        for (k, (label, now, wrap)) in rows.into_iter().enumerate() {
                            ui.label(label);
                            let mut a = now;
                            egui::ComboBox::from_id_salt(("key-action", k))
                                .selected_text(names::key_action(a))
                                .width(230.0)
                                .show_ui(ui, |ui| {
                                    for k in KeyAction::ALL {
                                        ui.selectable_value(&mut a, *k, names::key_action(*k));
                                    }
                                });
                            if a != now {
                                self.set(wrap(a));
                            }
                            ui.end_row();
                        }
                    });
                    let held = config(s, |v| if let ConfigValue::LongPressMs(ms) = v { Some(*ms) } else { None });
                    if let Some(ms) = held {
                        ui.add_space(4.0);
                        ui.label(fl!("held-for-long-press"));
                        let accent = accent_of(s);
                        if let Some(ms) = long_press_slider(ui, ms, accent) {
                            self.set(ConfigValue::LongPressMs(ms));
                        }
                    }
                    note(ui, fl!("kvm-key-note"));
                });
            }
            if s.info.caps & caps::VIAL != 0 {
                ui.add_space(8.0);
                card(ui, &fl!("keymap-vial"), |ui| {
                    note(ui, fl!("keymap-note"));
                    let mut mode = config(s, |v| if let ConfigValue::Vial(m) = v { Some(*m) } else { None })
                        .unwrap_or(VialMode::Off);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(fl!("vial-interface"));
                        let before = mode;
                        ui.radio_value(&mut mode, VialMode::Off, fl!("vial-off"));
                        ui.radio_value(&mut mode, VialMode::Auto, fl!("vial-auto"));
                        ui.radio_value(&mut mode, VialMode::On, fl!("vial-always"));
                        if mode != before {
                            self.set(ConfigValue::Vial(mode));
                        }
                    });
                });
            }
        });
    }

    /// Settings of this computer, not of the KVM: shown even without a KVM, and never locked by it.
    pub(crate) fn this_computer(&mut self, ui: &mut Ui) {
        card(ui, &fl!("this-computer"), |ui| {
            if autostart::supported() {
                let mut on = self.autostart;
                if ui.checkbox(&mut on, fl!("autostart")).changed() {
                    match autostart::set(on) {
                        Ok(()) => {
                            self.autostart = on;
                            self.autostart_error = None;
                        }
                        Err(e) => self.autostart_error = Some(fl!("could-not-change", error = e.to_string())),
                    }
                }
                if let Some(e) = &self.autostart_error {
                    ui.label(RichText::new(e).color(ink(ui, BAD)));
                }
            }
            ui.horizontal(|ui| {
                ui.label(fl!("appearance"));
                let before = self.local.theme;
                ui.selectable_value(&mut self.local.theme, local::Theme::System, fl!("theme-system"));
                ui.selectable_value(&mut self.local.theme, local::Theme::Dark, fl!("theme-dark"));
                ui.selectable_value(&mut self.local.theme, local::Theme::Light, fl!("theme-light"));
                if self.local.theme != before {
                    self.local_changed(ui.ctx());
                }
            });
            // The language of the window and of odkvmctl; "System" follows the system's.
            ui.horizontal(|ui| {
                ui.label(fl!("language"));
                let before = self.local.language.clone();
                let shown = |code: &Option<String>| match code {
                    None => fl!("language-system"),
                    Some(c) => i18n::LANGUAGES.iter().find(|(l, _)| l == c).map_or(c.clone(), |(_, n)| n.to_string()),
                };
                egui::ComboBox::from_id_salt("language").selected_text(shown(&self.local.language)).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.local.language, None, fl!("language-system"));
                    for (code, name) in i18n::LANGUAGES {
                        ui.selectable_value(&mut self.local.language, Some(code.to_string()), *name);
                    }
                });
                if self.local.language != before {
                    i18n::init(self.local.language.as_deref());
                    self.local_changed(ui.ctx());
                }
            });
            if let Some(e) = &self.local_error {
                ui.label(RichText::new(e).color(ink(ui, BAD)));
            }
        });
    }

    pub(crate) fn settings(&mut self, ui: &mut Ui, s: Option<&Snapshot>) {
        self.this_computer(ui);
        let Some(s) = s else { return };
        ui.add_space(8.0);
        let locked = Self::locked_note(ui, s);
        let flags = s.status.flags;
        ui.add_enabled_ui(!locked, |ui| {
            card(ui, &fl!("leds"), |ui| {
                let mut b =
                    config(s, |v| if let ConfigValue::LedBrightness(b) = v { Some(*b) } else { None }).unwrap_or(64);
                if ui.add(egui::Slider::new(&mut b, 0..=255).text(fl!("brightness"))).changed() {
                    self.set(ConfigValue::LedBrightness(b));
                }
                ui.horizontal(|ui| {
                    let colors = pc_colors(s);
                    for pc in s.panel_pcs() {
                        let k = pc.index();
                        ui.label(fl!("pc-colour", pc = pc.name().to_uppercase()));
                        let mut c = [colors[k].r, colors[k].g, colors[k].b];
                        if ui.color_edit_button_srgb(&mut c).changed() {
                            self.set(crate::pc_color_value(pc, Rgb::new(c[0], c[1], c[2])));
                        }
                        ui.add_space(12.0);
                    }
                });
            });
            ui.add_space(8.0);
            card(ui, &fl!("pc-side"), |ui| {
                let mut polling = config(s, |v| if let ConfigValue::PcPolling(p) = v { Some(*p) } else { None })
                    .unwrap_or(Polling::Us125);
                ui.horizontal(|ui| {
                    ui.label(fl!("polling"));
                    let before = polling;
                    ui.radio_value(&mut polling, Polling::Us125, fl!("polling-125us"));
                    ui.radio_value(&mut polling, Polling::Ms1, fl!("polling-1ms"));
                    if polling != before {
                        self.set(ConfigValue::PcPolling(polling));
                    }
                });
                let mut pc = config(s, |v| if let ConfigValue::PowerCycleOnSwitch(b) = v { Some(*b) } else { None })
                    .unwrap_or(false);
                if ui.checkbox(&mut pc, fl!("power-cycle")).changed() {
                    self.set(ConfigValue::PowerCycleOnSwitch(pc));
                }
            });
            ui.add_space(8.0);
            card(ui, &fl!("standby"), |ui| {
                note(ui, fl!("standby-note"));
                let mut auto =
                    config(s, |v| if let ConfigValue::AutoSelect(b) = v { Some(*b) } else { None }).unwrap_or(true);
                if ui.checkbox(&mut auto, fl!("auto-select")).changed() {
                    self.set(ConfigValue::AutoSelect(auto));
                }
                let mut wake =
                    config(s, |v| if let ConfigValue::StandbyWake(b) = v { Some(*b) } else { None }).unwrap_or(true);
                if ui.checkbox(&mut wake, fl!("standby-wake")).changed() {
                    self.set(ConfigValue::StandbyWake(wake));
                }
                let mut glow =
                    config(s, |v| if let ConfigValue::StandbyGlow(b) = v { Some(*b) } else { None }).unwrap_or(false);
                if ui.checkbox(&mut glow, fl!("standby-glow")).changed() {
                    self.set(ConfigValue::StandbyGlow(glow));
                }
            });
        });
        // The KVM writes a change 5 s after the last one (software.md §"What is written, when"): no button for it.
        if flags & status_flags::CONFIG_DIRTY != 0 {
            note(ui, fl!("unsaved-changes"));
        }
        ui.add_space(8.0);
        // Outside the locked part: turning configuration back on is asked for from here.
        self.software_control(ui, flags);
        ui.add_space(8.0);
        self.backup_card(ui, s);
        ui.add_space(8.0);
        // Last, after the backups: the one button here that throws settings away.
        ui.add_enabled_ui(!locked, |ui| {
            if ui.button(fl!("factory-settings")).clicked() {
                self.hotkeys_loaded = false;
                self.send(UiCmd::FactoryReset);
            }
        });
    }

    /// Backups of the KVM's settings (software.md §9): make one here; restoring one goes through its own window
    /// ([`Self::backup_window`]). In a browser, which keeps no files, a backup is a download.
    fn backup_card(&mut self, ui: &mut Ui, s: &Snapshot) {
        let (exported, report, picking, busy) = {
            let sh = self.shared.lock().unwrap();
            (sh.mirror_export.clone(), sh.mirror_report.clone(), sh.mirror_picking, sh.mirror_busy)
        };
        let web = cfg!(target_arch = "wasm32");
        let simulated = s.info.caps & caps::SIMULATED != 0;
        card(ui, &fl!("backup-title"), |ui| {
            note(ui, fl!("backup-note"));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy, egui::Button::new(RichText::new(fl!("backup-now")).strong())).clicked() {
                    self.send(UiCmd::MirrorExport(None));
                }
                if !web && ui.add_enabled(!busy && !picking, egui::Button::new(fl!("backup-to-folder"))).clicked() {
                    self.backup_dialog(false);
                }
                if ui.button(fl!("backup-choose")).clicked() {
                    self.backup_window = true;
                }
            });
            match &exported {
                Some(Ok(files)) if files.is_empty() && simulated => note(ui, fl!("backup-sim-not-written")),
                Some(Ok(files)) => {
                    let names = files
                        .iter()
                        .map(|f| f.file_name().map_or_else(|| f.display().to_string(), |n| n.to_string_lossy().into()))
                        .collect::<Vec<_>>()
                        .join(", ");
                    let full = files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join("\n");
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(fl!("backup-done")).color(ink(ui, GOOD)).strong());
                        let weak = look::palette(ui).weak;
                        ui.label(RichText::new(fl!("backup-written", files = names)).color(weak)).on_hover_text(full);
                    });
                }
                Some(Err(why)) => {
                    ui.label(RichText::new(why).color(ink(ui, BAD)));
                }
                None => {}
            }
            note(ui, if web { fl!("backup-auto-web") } else { fl!("backup-auto") });
            // The last restore's outcome stays here once its window is closed.
            if !self.backup_window {
                Self::restore_report(ui, report.as_ref());
            }
        });
    }

    /// What the last restore did: how many settings changed, the way back, and what was left out.
    fn restore_report(ui: &mut Ui, report: Option<&Result<odkvmctl::mirror::RestoreReport, String>>) {
        match report {
            Some(Ok(r)) => {
                ui.add_space(6.0);
                let (n, skipped) = (r.restored.len(), r.skipped.len());
                ui.label(
                    RichText::new(fl!("backup-restored", count = n, skipped = skipped)).color(ink(ui, GOOD)).strong(),
                );
                match &r.before {
                    Some(file) if cfg!(target_arch = "wasm32") => {
                        note(ui, fl!("backup-undo-web", file = file.display().to_string()))
                    }
                    Some(_) => note(ui, fl!("backup-undo", why = odkvmctl::mirror::Reason::BeforeRestore.text())),
                    None => {}
                }
                for (what, why) in &r.skipped {
                    note(ui, fl!("backup-skipped", what = what.as_str(), why = why.as_str()));
                }
            }
            Some(Err(why)) => {
                ui.add_space(6.0);
                ui.label(RichText::new(fl!("backup-restore-failed", reason = why.as_str())).color(ink(ui, BAD)));
            }
            None => {}
        }
    }

    /// Called every frame, whatever the page: takes a file picked in a chooser and, while it is open, shows the
    /// restore window. That is a window of its own on a desktop, and one drawn inside the page in a browser (a
    /// canvas has no second window: egui falls back to its own there). The backups are on the left, what the one
    /// picked would change on the right, Restore and Close at the bottom.
    pub(crate) fn backup_window(&mut self, ctx: &egui::Context, s: Option<&Snapshot>) {
        let picked = self.shared.lock().unwrap().mirror_picked.take();
        match picked {
            Some(MirrorPick::Folder(f)) => self.send(UiCmd::MirrorExport(Some(f))),
            Some(MirrorPick::Backup(f)) => self.pick_backup(f),
            Some(MirrorPick::Text(name, text)) => {
                self.mirror_backup = Some(name.clone());
                self.mirror_confirmed = false;
                self.send(UiCmd::MirrorInfoText(name, text));
            }
            None => {}
        }
        if !self.backup_window {
            return;
        }
        // The folder is listed every frame while the window is open (cheap); its files are read only when they
        // change.
        #[cfg(not(target_arch = "wasm32"))]
        {
            let paths = odkvmctl::mirror::list_backups();
            if !self.backup_rows.iter().map(|r| &r.path).eq(paths.iter()) {
                self.backup_rows = odkvmctl::mirror::describe(&paths);
            }
        }
        let builder = egui::ViewportBuilder::default()
            .with_title(fl!("backup-restore"))
            .with_inner_size([920.0, 600.0])
            .with_min_inner_size([640.0, 420.0])
            .with_minimize_button(false);
        let mut open = true;
        ctx.show_viewport_immediate(egui::ViewportId::from_hash_of("backups"), builder, |ui, class| {
            if class != egui::ViewportClass::EmbeddedWindow {
                if ui.input(|i| i.viewport().close_requested()) {
                    open = false;
                }
                // Its own window: the page's background, and the margin a page has.
                let fill = ui.visuals().panel_fill;
                egui::CentralPanel::no_frame()
                    .frame(egui::Frame::new().fill(fill).inner_margin(egui::Margin::same(16)))
                    .show(ui, |ui| open &= self.backup_window_body(ui, s));
            } else {
                // Inside the page: a window of egui's, kept to the size the builder asks for.
                ui.set_min_size(egui::vec2(820.0, 520.0));
                open &= self.backup_window_body(ui, s);
            }
        });
        if !open {
            self.backup_window = false;
            self.mirror_backup = None;
            self.mirror_confirmed = false;
        }
    }

    /// The restore window's content. Returns false once Close is pressed.
    fn backup_window_body(&mut self, ui: &mut Ui, s: Option<&Snapshot>) -> bool {
        let (info, report, picking, busy, waiting) = {
            let sh = self.shared.lock().unwrap();
            (sh.mirror_info.clone(), sh.mirror_report.clone(), sh.mirror_picking, sh.mirror_busy, sh.mirror_waiting)
        };
        let web = cfg!(target_arch = "wasm32");
        let locked = s.is_none_or(|s| s.status.flags & status_flags::SW_CONFIG_ALLOWED == 0);
        let this_kvm = s.map(|s| odkvmctl::mirror::serial(&s.info)).unwrap_or_default();
        // The backup picked, once the worker has read it and compared it with the KVM.
        let shown = match &info {
            Some(Ok(i)) if self.mirror_backup.as_ref() == Some(&i.path) => Some(i.clone()),
            _ => None,
        };
        let mut open = true;
        // Bottom: what restoring does, Restore and Close.
        egui::Panel::bottom("backup-buttons").resizable(false).show_separator_line(true).show(ui, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(fl!("backup-close")).clicked() {
                        open = false;
                    }
                    let ready = !busy
                        && !locked
                        && shown
                            .as_ref()
                            .is_some_and(|i| !i.diff.is_empty() && (!i.other_kvm || self.mirror_confirmed));
                    if ui
                        .add_enabled(ready, egui::Button::new(RichText::new(fl!("backup-restore-it")).strong()))
                        .clicked()
                        && let Some(i) = &shown
                    {
                        self.mirror_confirmed = false;
                        self.mirror_backup = None;
                        self.send(UiCmd::MirrorRestore(i.path.clone()));
                    }
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        if s.is_none() {
                            note(ui, fl!("not-connected"));
                        } else if locked {
                            note(ui, fl!("backup-locked"));
                        } else if shown.as_ref().is_some_and(|i| !i.diff.is_empty()) {
                            note(ui, fl!("backup-restore-first"));
                        }
                    });
                });
            });
        });
        // Left: the backups folder's copies (none in a browser) and a file from elsewhere.
        egui::Panel::left("backup-list")
            .resizable(true)
            .default_size(if web { 220.0 } else { 500.0 })
            .size_range(200.0..=700.0)
            .show(ui, |ui| {
                ui.add_space(4.0);
                let enabled = !busy && !picking;
                let button = ui.add_enabled(enabled, egui::Button::new(fl!("backup-open")));
                if button.clicked() {
                    self.backup_dialog(true);
                }
                ui.add_space(6.0);
                if !web && self.backup_rows.is_empty() {
                    note(ui, fl!("backup-none"));
                } else if !web {
                    let rows = std::mem::take(&mut self.backup_rows);
                    let height = ui.available_height() - 4.0;
                    if let Some(p) = self.backup_list(ui, &rows, &this_kvm, !busy, height) {
                        self.pick_backup(p);
                    }
                    self.backup_rows = rows;
                }
            });
        // Right: the one picked and what restoring it changes; while restoring, how it goes; then what it did.
        egui::CentralPanel::no_frame().frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 4))).show(
            ui,
            |ui| {
                egui::ScrollArea::vertical().id_salt("backup-diff").auto_shrink(false).show(ui, |ui| {
                    if busy {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(if waiting { fl!("backup-waiting") } else { fl!("backup-restoring") });
                        });
                    } else if self.mirror_backup.is_some() {
                        match (&info, &shown) {
                            (_, Some(i)) => self.backup_picked(ui, i),
                            (Some(Err(why)), None) => {
                                ui.label(RichText::new(why).color(ink(ui, BAD)));
                            }
                            // Until the worker has read it and compared it with the KVM.
                            _ => {
                                ui.spinner();
                            }
                        }
                    } else if report.is_some() {
                        Self::restore_report(ui, report.as_ref());
                    } else {
                        note(ui, if web { fl!("backup-pick-web") } else { fl!("backup-pick") });
                    }
                });
            },
        );
        open
    }

    /// The backups folder's copies, newest first: when, why, the firmware, and a mark on those from another KVM or
    /// unreadable, in a list `height` high. Returns the one clicked.
    fn backup_list(
        &self,
        ui: &mut Ui,
        rows: &[odkvmctl::mirror::Listed],
        this_kvm: &str,
        enabled: bool,
        height: f32,
    ) -> Option<std::path::PathBuf> {
        let now = odkvmctl::mirror::now_secs();
        let (weak, text) = (look::palette(ui).weak, ui.visuals().text_color());
        let accent = ui.visuals().selection.bg_fill;
        let mut clicked = None;
        let width = ui.available_width();
        // Columns: when, why, firmware, the mark; each as wide as its widest text (rows and heading) and a gap.
        let measure = |t: String, size: f32| {
            ui.fonts_mut(|f| f.layout_no_wrap(t, egui::FontId::proportional(size), text).size().x)
        };
        let widest = |texts: Vec<String>, heading: String| {
            texts.into_iter().map(|t| measure(t, 14.0)).fold(measure(heading, 12.0), f32::max)
        };
        let whens =
            rows.iter().map(|r| r.made.map_or_else(|| fl!("backup-age-unknown"), |t| age(now.saturating_sub(t))));
        let whys = rows.iter().map(|r| r.reason.text());
        let fws = rows.iter().map(|r| r.kvm.as_ref().map_or(String::new(), |k| k.rp_fw.clone()));
        let gap = 16.0;
        let mut cols = [10.0; 4];
        cols[1] = cols[0] + widest(whens.collect(), fl!("backup-col-made")) + gap;
        cols[2] = cols[1] + widest(whys.collect(), fl!("backup-col-why")) + gap;
        cols[3] = cols[2] + widest(fws.collect(), fl!("backup-col-firmware")) + gap;
        let header = |ui: &mut Ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 20.0), egui::Sense::hover());
            for (x, t) in cols.iter().zip([fl!("backup-col-made"), fl!("backup-col-why"), fl!("backup-col-firmware")]) {
                ui.painter().text(
                    egui::pos2(rect.left() + x, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    t,
                    egui::FontId::proportional(12.0),
                    weak,
                );
            }
        };
        header(ui);
        egui::ScrollArea::vertical().id_salt("backup-rows").max_height(height).auto_shrink([false, true]).show(
            ui,
            |ui| {
                for r in rows {
                    let when = r.made.map_or_else(|| fl!("backup-age-unknown"), |t| age(now.saturating_sub(t)));
                    let why = r.reason.text();
                    let fw = r.kvm.as_ref().map_or(String::new(), |k| k.rp_fw.clone());
                    let mark = match &r.kvm {
                        None => Some((fl!("backup-unreadable-short"), BAD)),
                        Some(k) if k.serial != this_kvm => Some((fl!("backup-other-kvm-short"), WARN)),
                        Some(_) => None,
                    };
                    let selected = self.mirror_backup.as_ref() == Some(&r.path);
                    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 26.0), sense);
                    let label = [when.as_str(), why.as_str(), fw.as_str()].join(", ");
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, &label));
                    let p = ui.painter();
                    if selected {
                        p.rect_filled(rect, egui::CornerRadius::same(6), accent.gamma_multiply(0.35));
                    } else if resp.hovered() && enabled {
                        p.rect_filled(rect, egui::CornerRadius::same(6), ui.visuals().widgets.hovered.weak_bg_fill);
                    }
                    let font = egui::FontId::proportional(14.0);
                    let y = rect.center().y;
                    for (x, t, c) in [(cols[0], &when, text), (cols[1], &why, text), (cols[2], &fw, weak)] {
                        p.text(egui::pos2(rect.left() + x, y), egui::Align2::LEFT_CENTER, t, font.clone(), c);
                    }
                    if let Some((m, c)) = &mark {
                        p.text(
                            egui::pos2(rect.left() + cols[3], y),
                            egui::Align2::LEFT_CENTER,
                            m,
                            egui::FontId::proportional(12.5),
                            ink(ui, *c),
                        );
                    }
                    let file = r.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let exact = r.made.map(odkvmctl::mirror::format_minutes).unwrap_or_default();
                    let resp = resp.on_hover_text(format!("{exact}\n{file}").trim().to_string());
                    if resp.clicked() {
                        clicked = Some(r.path.clone());
                    }
                }
            },
        );
        clicked
    }

    /// A backup picked: the worker reads it and compares it with the KVM.
    fn pick_backup(&mut self, path: std::path::PathBuf) {
        self.mirror_backup = Some(path.clone());
        self.mirror_confirmed = false;
        self.send(UiCmd::MirrorInfo(path));
    }

    /// The backup picked, on the right of the restore window: what it is, and what restoring it changes.
    fn backup_picked(&mut self, ui: &mut Ui, info: &MirrorInfo) {
        let b = &info.backup;
        // When: as the list has it (the file name's time); a file picked elsewhere by what it says inside.
        let listed = self.backup_rows.iter().find(|r| r.path == info.path).and_then(|r| r.made);
        let (when, made) = match listed {
            Some(t) => (age(odkvmctl::mirror::now_secs().saturating_sub(t)), odkvmctl::mirror::format_minutes(t)),
            None => (b.written_at.clone(), b.written_at.clone()),
        };
        ui.label(RichText::new(fl!("backup-picked", why = b.reason.text(), when = when)).strong().size(16.0));
        let computer = if b.computer.is_empty() { "?" } else { b.computer.as_str() };
        note(
            ui,
            fl!(
                "backup-picked-made",
                date = made,
                computer = computer,
                fw = b.kvm.rp_fw.as_str(),
                board = b.kvm.hw.as_str()
            ),
        );
        let file = info.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        note(ui, file);
        if info.other_kvm {
            ui.add_space(6.0);
            ui.label(RichText::new(fl!("backup-other-kvm", serial = b.kvm.serial.as_str())).color(ink(ui, WARN)));
            ui.checkbox(&mut self.mirror_confirmed, fl!("backup-confirm"));
        }
        ui.add_space(8.0);
        if info.diff.is_empty() {
            note(ui, fl!("backup-nothing"));
        } else {
            ui.label(RichText::new(fl!("backup-diff", count = info.diff.len())).strong());
            ui.add_space(2.0);
            for d in &info.diff {
                note(ui, format!("• {}", d.line()));
            }
        }
    }

    /// The browser's file chooser: a backup to restore (the web build has no folders to back up into).
    #[cfg(target_arch = "wasm32")]
    fn backup_dialog(&mut self, _restore: bool) {
        self.shared.lock().unwrap().mirror_picking = true;
        let (shared, wake) = (self.shared.clone(), self.wake.clone());
        wasm_bindgen_futures::spawn_local(async move {
            let picked = odkvmctl::webio::pick_file().await;
            let mut sh = shared.lock().unwrap();
            sh.mirror_picking = false;
            sh.mirror_picked = picked.map(|(name, text)| MirrorPick::Text(name.into(), text));
            drop(sh);
            wake();
        });
    }

    /// The file dialog: a folder to back up into, or a backup to restore.
    #[cfg(not(target_arch = "wasm32"))]
    fn backup_dialog(&mut self, restore: bool) {
        self.shared.lock().unwrap().mirror_picking = true;
        let (shared, wake) = (self.shared.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new();
            if let Some(dir) = odkvmctl::mirror::dir() {
                dialog = dialog.set_directory(dir);
            }
            let picked = if restore {
                dialog.set_title(fl!("backup-open")).add_filter("JSON", &["json"]).pick_file().map(MirrorPick::Backup)
            } else {
                dialog.set_title(fl!("backup-to-folder")).pick_folder().map(MirrorPick::Folder)
            };
            let mut sh = shared.lock().unwrap();
            sh.mirror_picking = false;
            sh.mirror_picked = picked;
            drop(sh);
            wake();
        });
    }

    /// The two software locks. Off goes through an "are you sure"; on asks the KVM, which waits for its key.
    fn software_control(&mut self, ui: &mut Ui, flags: u8) {
        let locked = flags & status_flags::SW_CONFIG_ALLOWED == 0;
        card(ui, &fl!("software-control"), |ui| {
            let seconds = UNLOCK_WAIT_MS / 1000;
            ui.label(RichText::new(fl!("software-control-note", seconds = seconds)).color(ink(ui, WARN)));
            let rows = [
                (
                    fl!("allow-switching"),
                    status_flags::SW_SWITCH_ALLOWED,
                    ConfigValue::SwSwitchAllowed as fn(bool) -> ConfigValue,
                ),
                (fl!("allow-config"), status_flags::SW_CONFIG_ALLOWED, ConfigValue::SwConfigAllowed),
            ];
            for (label, flag, value) in rows {
                let was = flags & flag != 0;
                let mut on = was;
                // With configuration locked, nothing else can be turned off either.
                let changeable = !was || !locked;
                if ui.add_enabled(changeable, egui::Checkbox::new(&mut on, label)).changed() {
                    self.unlock_note = None;
                    if on {
                        self.unlock_wait = Some((Instant::now(), flag));
                        self.send(UiCmd::Config(value(true)));
                    } else {
                        self.confirm_lock = Some(value(false));
                    }
                }
            }
            if let Some((since, flag)) = self.unlock_wait {
                let wait = Duration::from_millis(UNLOCK_WAIT_MS as u64);
                if flags & flag != 0 {
                    self.unlock_wait = None;
                } else if since.elapsed() > wait + Duration::from_secs(1) {
                    self.unlock_wait = None;
                    self.unlock_note = Some(fl!("not-turned-on"));
                } else {
                    let left = wait.saturating_sub(since.elapsed()).as_secs();
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(fl!("press-key-to-confirm", seconds = left)).strong());
                    });
                    ui.ctx().request_repaint_after(Duration::from_millis(250));
                }
            }
            if let Some(n) = &self.unlock_note {
                ui.label(RichText::new(n).color(ink(ui, BAD)));
            }
        });
        if let Some(v) = self.confirm_lock {
            let switching = matches!(v, ConfigValue::SwSwitchAllowed(_));
            let title = if switching { fl!("confirm-lock-switching") } else { fl!("confirm-lock-config") };
            let modal = egui::Modal::new(egui::Id::unique("confirm-lock")).show(ui.ctx(), |ui| {
                ui.set_max_width(440.0);
                ui.label(RichText::new(title).size(17.0).strong());
                ui.add_space(6.0);
                ui.label(names::lock_warning(switching));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let off =
                        egui::Button::new(RichText::new(fl!("turn-off")).color(Color32::WHITE).strong()).fill(BAD);
                    if ui.add(off).clicked() {
                        Some(true)
                    } else if ui.button(fl!("cancel")).clicked() {
                        Some(false)
                    } else {
                        None
                    }
                })
                .inner
            });
            match modal.inner {
                Some(true) => {
                    self.confirm_lock = None;
                    self.set(v);
                }
                Some(false) => self.confirm_lock = None,
                None if modal.should_close() => self.confirm_lock = None,
                None => {}
            }
        }
    }

    /// Without a KVM on a PC port the page still installs firmware: onto a board in its bootloader (`install`).
    pub(crate) fn firmware(&mut self, ui: &mut Ui, s: Option<&Snapshot>) {
        // This program's version always; the KVM's, once one answers.
        let mut rows = vec![(fl!("app-version"), env!("CARGO_PKG_VERSION").to_string())];
        if let Some(s) = s {
            // The Bluetooth module, only where one is fitted: its firmware, or what it is doing instead.
            let bt_fw = match s.status.bt_module {
                diag::BtModule::Absent => None,
                diag::BtModule::Up => Some(names::version(s.info.bt_fw)),
                m => Some(names::bt_module(m).to_string()),
            };
            rows.extend(
                [
                    Some((image::chip(image::image_major(s.info.hw)).to_string(), names::version(s.info.rp_fw))),
                    Some((
                        "AT32F405 #1 / #2".to_string(),
                        format!("{} / {}", names::version(s.info.at_fw[0]), names::version(s.info.at_fw[1])),
                    )),
                    bt_fw.map(|v| (fl!("wireless-module"), v)),
                    Some((fl!("hardware"), names::version(s.info.hw))),
                    Some((fl!("serial"), String::from_utf8_lossy(&s.info.serial).trim_end_matches('\0').to_string())),
                    Some((fl!("uptime"), names::duration(s.status.uptime_s))),
                ]
                .into_iter()
                .flatten(),
            );
        }
        card(ui, &fl!("versions"), |ui| {
            egui::Grid::new("versions").num_columns(2).spacing([24.0, 6.0]).show(ui, |ui| {
                for (k, v) in rows {
                    note(ui, k);
                    ui.label(v);
                    ui.end_row();
                }
            });
        });
        if s.is_none() {
            ui.add_space(8.0);
        }
        if let Some(s) = s {
            let gave_up = s.status.selftest & (selftest::AT32_GAVE_UP1 | selftest::AT32_GAVE_UP2);
            if gave_up != 0 {
                ui.add_space(8.0);
                card(ui, &fl!("diag-group-pc-chips"), |ui| {
                    ui.label(RichText::new(names::selftest(gave_up)).color(ink(ui, BAD)));
                    note(ui, fl!("gave-up-note-chip"));
                    if ui.button(fl!("try-again")).clicked() {
                        self.send(UiCmd::RetryAt32);
                    }
                });
            }
            self.bt_module_card(ui, s);
            ui.add_space(8.0);
        }
        // Over the wireless module the KVM takes no firmware: the module that carries it is what an update replaces.
        let link = self.shared.lock().unwrap().link;
        if link == Some(odkvmctl::transport::Link::Bluetooth) {
            card(ui, &fl!("page-firmware"), |ui| note(ui, fl!("fw-over-wireless")));
        } else {
            self.install_cards(ui, s);
        }
        if s.is_some() {
            ui.add_space(8.0);
            if ui.button(fl!("identify")).clicked() {
                self.send(UiCmd::Identify);
            }
            ui.add_space(8.0);
            self.diagnostics(ui);
        }
    }

    /// The KVM's measurements, each with its grade's colour; read again every [`DIAG_EVERY`] while shown.
    fn diagnostics(&mut self, ui: &mut Ui) {
        if self.diag_asked.is_none_or(|t| t.elapsed() >= DIAG_EVERY) {
            self.diag_asked = Some(Instant::now());
            self.send(UiCmd::Diagnose);
        }
        ui.ctx().request_repaint_after(DIAG_EVERY);
        let diag = self.shared.lock().unwrap().diag.clone();
        let weak = look::palette(ui).weak;
        card(ui, &fl!("diagnostics"), |ui| {
            let items = match &diag {
                None => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        note(ui, fl!("measuring"));
                    });
                    return;
                }
                Some((_, Err(e))) => {
                    ui.label(RichText::new(e).color(ink(ui, WARN)));
                    return;
                }
                Some((at, Ok(items))) => {
                    let count = |g| items.iter().filter(|i| i.grade == g).count();
                    ui.horizontal(|ui| {
                        let (warn, bad) = (count(diag::Grade::Warn), count(diag::Grade::Bad));
                        if bad != 0 {
                            chip(ui, &fl!("diag-bad", count = bad), BAD);
                        }
                        if warn != 0 {
                            chip(ui, &fl!("diag-warnings", count = warn), WARN);
                        }
                        if bad == 0 && warn == 0 {
                            chip(ui, &fl!("diag-all-good"), GOOD);
                        }
                        note(ui, fl!("diag-readings", count = items.len(), seconds = at.elapsed().as_secs()));
                        if ui.small_button(fl!("copy")).on_hover_text(fl!("copy-hover")).clicked() {
                            ui.ctx().copy_text(names::diag_text(items));
                        }
                    });
                    items
                }
            };
            ui.add_space(4.0);
            // System, clocks, the PC-side chips and Bluetooth on the left; USB and power on the right.
            let (left, right): (Vec<_>, Vec<_>) = names::diag_groups(items)
                .into_iter()
                .partition(|(g, _)| !matches!(g, Some(diag::Group::Usb | diag::Group::Power)));
            ui.columns(2, |cols| {
                diag_column(&mut cols[0], "diag-left", &left, weak);
                diag_column(&mut cols[1], "diag-right", &right, weak);
            });
        });
    }

    /// Over the wireless module, before the KVM's key let this computer control it (software.md §8.1 "Over
    /// Bluetooth"): how to ask, and, once asked (`waiting`), that the KVM waits for its key.
    pub(crate) fn not_allowed(&mut self, ui: &mut Ui, waiting: bool) {
        card(ui, &fl!("not-allowed-title"), |ui| {
            note(ui, fl!("not-allowed-note"));
            if waiting {
                ui.horizontal(|ui| {
                    ui.spinner();
                    let seconds = kvm_core::engine::UNLOCK_WAIT_MS / 1000;
                    ui.label(RichText::new(fl!("cli-press-key-within", seconds = seconds)).strong());
                });
            } else if ui.button(fl!("not-allowed-ask")).clicked() {
                self.send(crate::worker::UiCmd::AskControl);
            }
        });
    }

    /// What the KVM pages show while no KVM answers; and where to go when one waits in its bootloader.
    /// The KVM's firmware speaks another protocol: nothing but its update, on the Firmware page.
    pub(crate) fn mismatch(&mut self, ui: &mut Ui) {
        card(ui, &fl!("mismatch-title"), |ui| {
            note(ui, fl!("mismatch-note"));
            if ui.button(fl!("page-firmware")).clicked() {
                self.page = crate::Page::Firmware;
            }
        });
    }

    pub(crate) fn no_kvm(&mut self, ui: &mut Ui) {
        card(ui, &fl!("looking-for-kvm"), |ui| {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(fl!("plug-in-kvm"));
            });
            if cfg!(target_os = "linux") {
                note(ui, fl!("udev-hint"));
            }
        });
        // Without a KVM (yet): the window against the simulator, with this computer's monitors and screens real. (A
        // browser has the simulator only.)
        if cfg!(not(target_arch = "wasm32")) {
            ui.add_space(8.0);
            card(ui, &fl!("try-sim-title"), |ui| {
                note(ui, fl!("try-sim-note"));
                if ui.button(fl!("try-sim")).clicked() {
                    self.shared.lock().unwrap().simulate = true;
                }
            });
        }
        if !self.shared.lock().unwrap().boot.is_empty() {
            ui.add_space(8.0);
            card(ui, &fl!("boot-title"), |ui| {
                ui.label(fl!("boot-found-hint"));
                if ui.button(fl!("open-firmware-page")).clicked() {
                    self.page = crate::Page::Firmware;
                }
            });
        }
    }

    /// While the KVM is the simulator, at the top of every page: what is made up and what is real, and the way back to
    /// a real KVM (straight away once one is plugged in). Not in a browser, which has only the simulator.
    /// In a browser: the simulator, or a KVM the page was given; how to connect one (WebHID, Web Bluetooth: Chromium-
    /// based browsers), or go back to the simulator.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn web_banner(&mut self, ui: &mut Ui) {
        use odkvmctl::transport::Link;
        use odkvmctl::webio;
        let link = self.shared.lock().unwrap().link;
        let simulated = link.is_none_or(|l| l == Link::Simulated);
        let c = if simulated { look::NEUTRAL } else { GOOD };
        egui::Frame::new()
            .fill(c.gamma_multiply(0.14))
            .stroke(egui::Stroke::new(1.0, c))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                if !simulated {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(fl!("web-connected")).strong().color(ink(ui, c)));
                        if ui.button(fl!("web-back-to-sim")).clicked() {
                            self.send(UiCmd::WebSimulator);
                        }
                    });
                    return;
                }
                ui.label(RichText::new(fl!("sim-banner-title")).strong().color(ink(ui, c)));
                let (usb, wireless) = (webio::usb_supported(), webio::wireless_supported());
                if !usb && !wireless {
                    note(ui, fl!("web-no-api"));
                    return;
                }
                ui.label(fl!("web-connect-note"));
                ui.horizontal_wrapped(|ui| {
                    // The browser's chooser needs the click: it opens while the click still counts.
                    if usb && ui.button(fl!("web-connect-usb")).clicked() {
                        self.send(UiCmd::WebConnect(Link::Usb));
                    }
                    if wireless && ui.button(fl!("web-connect-wireless")).clicked() {
                        self.send(UiCmd::WebConnect(Link::Bluetooth));
                    }
                });
            });
        ui.add_space(8.0);
    }

    pub(crate) fn sim_banner(&mut self, ui: &mut Ui) {
        if cfg!(target_arch = "wasm32") {
            return;
        }
        let kvm_present = self.shared.lock().unwrap().kvm_present;
        let c = if kvm_present { GOOD } else { look::NEUTRAL };
        egui::Frame::new()
            .fill(c.gamma_multiply(0.14))
            .stroke(egui::Stroke::new(1.0, c))
            .corner_radius(egui::CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new(fl!("sim-banner-title")).strong().color(ink(ui, c)));
                ui.label(fl!("sim-banner"));
                ui.horizontal_wrapped(|ui| {
                    let leave = if kvm_present {
                        ui.label(RichText::new(fl!("sim-kvm-found")).strong());
                        ui.button(fl!("sim-use-kvm"))
                    } else {
                        ui.button(fl!("sim-leave"))
                    };
                    if leave.clicked() {
                        self.shared.lock().unwrap().simulate = false;
                    }
                });
            });
        ui.add_space(8.0);
    }
}
