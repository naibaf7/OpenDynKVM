//! `opendyn-kvm`: window and tray icon for the OpenDynKVM (software.md §9).
//!
//! Closing the window keeps the tray icon; *Quit* in the tray menu ends the program. `--tray` starts with the tray
//! icon only (how login starts it, `odkvmctl::autostart`). One copy runs per user: starting another opens the running
//! copy's window. The look follows the Creative App (`look.rs`): a sidebar with the pages and quick controls, the
//! content in cards, dark or light.
#![cfg_attr(windows, windows_subsystem = "windows")]
// In a browser (the web build, `web.rs`) the desktop's parts go unused: the tray, the single copy, the window loop.
#![cfg_attr(target_arch = "wasm32", allow(dead_code, unused_imports, unused_variables))]

mod bluetooth;
mod displays;
mod install;
mod keymaps;
mod look;
mod pages;
mod screens;
mod single;
mod sound;
mod tray;
#[cfg(target_arch = "wasm32")]
mod web;
mod worker;

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, Frame, Margin, RichText};
use kvm_proto::ctrl::{ConfigValue, Device, Host, MAX_PROFILES, PCS, Pc, Rgb, Target, caps, status_flags};
use odkvmctl::client::Snapshot;
use odkvmctl::local::{self, Local};
use odkvmctl::{autostart, fl, icon};

use look::{BAD, GOOD, WARN, chip, ink};
use tray::{Tray, TrayAction, TrayState};
use worker::{Shared, UiCmd, Wake};

#[derive(PartialEq, Eq, Clone, Copy, Debug)]
enum Page {
    Overview,
    Ports,
    Displays,
    Keyboard,
    /// The mapping editor (hid_mapping.md); only with a KVM.
    Keymaps,
    Settings,
    Firmware,
    /// Only for a KVM with the Bluetooth module.
    Bluetooth,
    /// Screen hop; only for firmware that has it.
    Screens,
    /// Only with a USB sound card on a front port, or while the PCs have the KVM's.
    Sound,
}

impl Page {
    const ALL: [Page; 10] = [
        Page::Overview,
        Page::Ports,
        Page::Bluetooth,
        Page::Displays,
        Page::Screens,
        Page::Sound,
        Page::Keyboard,
        Page::Keymaps,
        Page::Settings,
        Page::Firmware,
    ];

    /// Shown in the sidebar: the Bluetooth page only for a KVM with the module fitted (up, or starting, being
    /// updated or failed: then the page says so), the Screens page only with a KVM.
    fn shown(self, s: Option<&Snapshot>) -> bool {
        match self {
            Page::Bluetooth => s.is_some_and(|s| s.status.bt_module != kvm_proto::ctrl::diag::BtModule::Absent),
            Page::Screens | Page::Keymaps => s.is_some(),
            Page::Sound => s.is_some_and(sound::shown),
            _ => true,
        }
    }

    fn title(self) -> String {
        match self {
            Page::Overview => fl!("page-overview"),
            Page::Ports => fl!("page-ports"),
            Page::Displays => fl!("page-displays"),
            Page::Keyboard => fl!("page-keyboard"),
            Page::Keymaps => fl!("page-keymaps"),
            Page::Settings => fl!("page-settings"),
            Page::Firmware => fl!("page-firmware"),
            Page::Bluetooth => fl!("page-wireless"),
            Page::Screens => fl!("page-screens"),
            Page::Sound => fl!("page-sound"),
        }
    }

    /// Icon and its colour, as the Creative App marks its sections.
    fn icon(self) -> (&'static str, Color32) {
        match self {
            Page::Overview => ("🏠", Color32::from_rgb(76, 154, 255)),
            Page::Ports => ("🔌", Color32::from_rgb(245, 166, 35)),
            Page::Displays => ("🖥", Color32::from_rgb(46, 204, 113)),
            Page::Keyboard => ("⌨", Color32::from_rgb(176, 124, 255)),
            Page::Keymaps => ("🎮", Color32::from_rgb(240, 98, 146)),
            Page::Settings => ("⚙", Color32::from_rgb(154, 165, 177)),
            Page::Firmware => ("⬆", Color32::from_rgb(255, 107, 107)),
            Page::Bluetooth => ("📶", bluetooth::violet()),
            Page::Screens => ("🖱", Color32::from_rgb(26, 188, 156)),
            Page::Sound => ("🔊", Color32::from_rgb(38, 198, 218)),
        }
    }
}

struct App {
    shared: Arc<Mutex<Shared>>,
    tx: Sender<UiCmd>,
    tray_rx: Receiver<TrayAction>,
    tray: Option<Tray>,
    tray_state: Option<TrayState>,
    page: Page,
    /// The hotkey list's fields (by entry), their errors, and the hotkey each last showed of the KVM's.
    hotkeys: [String; kvm_proto::ctrl::MAX_HOTKEYS],
    hotkey_error: [Option<String>; kvm_proto::ctrl::MAX_HOTKEYS],
    hotkey_seen: [Option<kvm_proto::ctrl::Hotkey>; kvm_proto::ctrl::MAX_HOTKEYS],
    /// The Bluetooth page: a passkey typed in the window, and the host names being edited.
    bt_passkey: String,
    /// The page that was open when it went away for a moment (`Page::shown`), to go back to.
    hidden_page: Option<Page>,
    /// The page the sidebar last scrolled to: another one is brought into view once.
    nav_page: Option<Page>,
    bt_names: [Option<String>; 4],
    /// "Erase all pairings" pressed once: the second press erases them.
    bt_erase_armed: bool,
    /// The port whose ESP32 board is about to be made the wireless module (its button pressed once).
    adopt_armed: Option<kvm_proto::ctrl::Port>,
    /// The restore window (Settings, backups): the backup picked to restore, and whether restoring one from another KVM is
    /// confirmed.
    mirror_backup: Option<std::path::PathBuf>,
    mirror_confirmed: bool,
    /// The backups folder's copies as the window lists them, read again only when its files change.
    backup_rows: Vec<odkvmctl::mirror::Listed>,
    /// The restore window is open.
    backup_window: bool,
    /// A wireless host's "may control the KVM" just turned on here: the KVM waits for its key until then.
    bt_allow_asked: Option<(u8, odkvmctl::time::Instant)>,
    /// The host slot whose sound is to play here: the KVM is visible as a loudspeaker for it.
    bt_sound_for: Option<u8>,
    hotkeys_loaded: bool,
    /// The hotkey row being learned from the KVM's keyboard, since when; how learning one last ended (Err: not learned).
    learning: Option<(usize, odkvmctl::time::Instant)>,
    learn_note: Option<(usize, Result<String, String>)>,
    /// With the simulator, while learning: the modifiers and keys its keyboard holds, as played in the window.
    sim_keys: Option<(u8, Vec<u8>)>,
    /// Profile names as typed, and the one being edited (the others follow the KVM).
    profile_names: [String; MAX_PROFILES],
    profile_editing: Option<usize>,
    /// The profile the Ports page shows (None: the active one).
    profile_tab: Option<usize>,
    /// A software lock waiting for "are you sure" before it is sent.
    confirm_lock: Option<ConfigValue>,
    /// Allowing software control again: since when the KVM waits for its key, and the status flag that says it's done.
    unlock_wait: Option<(odkvmctl::time::Instant, u8)>,
    unlock_note: Option<String>,
    /// The firmware file the Firmware page installs.
    fw: install::Files,
    /// The Keymaps page's state.
    keymaps: keymaps::Editor,
    /// When the Firmware page last asked for the diagnostics.
    diag_asked: Option<odkvmctl::time::Instant>,
    quitting: bool,
    /// Close this window and open a new one with this activation token (Wayland: the only way to raise it).
    reopen: Option<String>,
    /// Start at login (a setting of this computer); the last error setting it.
    autostart: bool,
    autostart_error: Option<String>,
    /// Appearance and monitor bindings (`odkvmctl::local`), and the last error saving them.
    local: Local,
    local_error: Option<String>,
    displays: displays::Displays,
    /// The Screens page's selection and drag.
    screens: screens::Editor,
    /// Screen hop's cursor placed from here (`odkvmctl::placer`): on per `local.place_cursor`, and what it does.
    placer: Arc<odkvmctl::placer::Shared>,
    wake: Wake,
    /// The accent and theme the window's style was last set for.
    styled: Option<(Color32, local::Theme)>,
    /// The sidebar's icon and wordmark, and the window (context) and display scale they were drawn for: a window opened
    /// again is a new context, without the old one's textures.
    logo: Option<(egui::Context, f32, egui::TextureHandle, egui::TextureHandle)>,
    /// The window's title as last set: whether it says "simulated", in which language.
    titled: Option<(bool, String)>,
}

fn config<T>(s: &Snapshot, f: impl Fn(&ConfigValue) -> Option<T>) -> Option<T> {
    s.config.iter().find_map(f)
}

/// Each PC's colour on the KVM's LEDs, by [`Pc::index`] (PC3 and PC4 share the left and the right PC LED).
pub(crate) fn pc_colors(s: &Snapshot) -> [Rgb; PCS] {
    [
        config(s, |v| if let ConfigValue::ColorPc1(c) = v { Some(*c) } else { None }).unwrap_or_default(),
        config(s, |v| if let ConfigValue::ColorPc2(c) = v { Some(*c) } else { None }).unwrap_or_default(),
        config(s, |v| if let ConfigValue::ColorPc3(c) = v { Some(*c) } else { None }).unwrap_or_default(),
        config(s, |v| if let ConfigValue::ColorPc4(c) = v { Some(*c) } else { None }).unwrap_or_default(),
    ]
}

/// How many PCs share a row, in the sidebar's switch and the Overview's cards: four go on two rows of two (the rear
/// panel's order read row by row, PC1 PC3 / PC4 PC2), or they don't fit the width.
pub(crate) fn pcs_per_row(n: usize) -> usize {
    if n > 2 { 2 } else { n.max(1) }
}

/// PC `pc`'s colour setting.
pub(crate) fn pc_color_value(pc: Pc, rgb: Rgb) -> ConfigValue {
    match pc {
        Pc::Pc1 => ConfigValue::ColorPc1(rgb),
        Pc::Pc2 => ConfigValue::ColorPc2(rgb),
        Pc::Pc3 => ConfigValue::ColorPc3(rgb),
        Pc::Pc4 => ConfigValue::ColorPc4(rgb),
    }
}

/// Applies a change to the local copy right away, so the UI doesn't snap back until the next refresh.
pub(crate) fn optimistic(shared: &Mutex<Shared>, v: ConfigValue) {
    fn put(config: &mut [ConfigValue], v: ConfigValue) {
        if let Some(slot) = config.iter_mut().find(|c| c.key() == v.key()) {
            *slot = v;
        }
    }
    let mut sh = shared.lock().unwrap();
    let Some(s) = sh.snap.as_mut() else { return };
    put(&mut s.config, v);
    let Some((active, count, list)) = s.profiles() else {
        if let ConfigValue::Mode(d, m) = v
            && let Some(p) = d.port()
        {
            s.ports[p.index()].mode = m;
        }
        return;
    };
    // The modes and routings in force are the active profile's.
    let (mut modes, mut routes) = (list[active as usize].modes, list[active as usize].routes);
    match v {
        ConfigValue::Mode(d, m) => {
            modes[d.index()] = m;
            put(&mut s.config, ConfigValue::ProfileModes(active, modes));
        }
        ConfigValue::Route(d, r) => {
            routes[d.index()] = r;
            put(&mut s.config, ConfigValue::ProfileRoutes(active, routes));
        }
        _ => {}
    }
    if active >= count {
        put(&mut s.config, ConfigValue::Profile(0));
        (modes, routes) = (list[0].modes, list[0].routes);
    }
    for d in Device::ALL {
        if let Some(p) = d.port() {
            s.ports[p.index()].mode = modes[d.index()];
        }
        put(&mut s.config, ConfigValue::Mode(*d, modes[d.index()]));
        put(&mut s.config, ConfigValue::Route(*d, routes[d.index()]));
    }
}

/// The active target's colour: the active PC's, or violet while a Bluetooth host has the input.
fn accent_of(s: &Snapshot) -> Color32 {
    if s.status.bt_active != 0 { bluetooth::violet() } else { look::color32(pc_colors(s)[s.status.active.index()]) }
}

/// Runs `f` on a thread of its own; in a browser (the web build: one thread) right away.
pub(crate) fn background(f: impl FnOnce() + Send + 'static) {
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::spawn(f);
    #[cfg(target_arch = "wasm32")]
    f();
}

fn switch_target(pc: Pc) -> Target {
    Host::pc(pc).target()
}

/// The sidebar's icon and wordmark, in points: the wordmark's height takes in its descenders.
const LOGO_ICON: f32 = 28.0;
const LOGO_WORDMARK: f32 = 15.0;

/// Windows and macOS keep the tray icon on the window's event-loop thread (the main thread), so the window stays: it
/// starts hidden in the tray, and hides on close (macOS can't make a second event loop anyway). Wayland can't hide
/// windows, so on Linux the tray runs on a thread of its own, the window really closes, and the tray's *Open* makes a
/// new one (see `main`).
const TRAY_IN_WINDOW: bool = cfg!(any(windows, target_os = "macos"));
const HIDE_ON_CLOSE: bool = TRAY_IN_WINDOW;

impl App {
    fn new(shared: Arc<Mutex<Shared>>, tx: Sender<UiCmd>, tray_rx: Receiver<TrayAction>, wake: Wake) -> App {
        App {
            shared,
            tx,
            tray_rx,
            tray: None,
            tray_state: None,
            page: Page::Overview,
            hotkeys: Default::default(),
            hotkey_error: Default::default(),
            hotkey_seen: [None; kvm_proto::ctrl::MAX_HOTKEYS],
            bt_passkey: String::new(),
            hidden_page: None,
            nav_page: None,
            bt_names: Default::default(),
            bt_erase_armed: false,
            adopt_armed: None,
            bt_allow_asked: None,
            bt_sound_for: None,
            hotkeys_loaded: false,
            learning: None,
            learn_note: None,
            sim_keys: None,
            profile_names: Default::default(),
            profile_editing: None,
            profile_tab: None,
            confirm_lock: None,
            unlock_wait: None,
            unlock_note: None,
            mirror_backup: None,
            mirror_confirmed: false,
            backup_rows: Vec::new(),
            backup_window: false,
            fw: install::Files::new(),
            keymaps: keymaps::Editor::default(),
            diag_asked: None,
            quitting: false,
            reopen: None,
            autostart: autostart::is_enabled(),
            autostart_error: None,
            local: local::load(),
            local_error: None,
            displays: displays::Displays::default(),
            screens: screens::Editor::default(),
            placer: Arc::default(),
            wake,
            styled: None,
            logo: None,
            titled: None,
        }
    }

    fn send(&self, cmd: UiCmd) {
        let _ = self.tx.send(cmd);
    }

    fn set(&self, v: ConfigValue) {
        optimistic(&self.shared, v);
        self.send(UiCmd::Config(v));
    }

    /// This computer's settings changed: save them, restyle.
    fn local_changed(&mut self, ctx: &egui::Context) {
        self.local_error = displays::save(&self.local);
        self.styled = None;
        ctx.request_repaint();
    }

    /// Keeps the tray icon in the active target's colour, and its menu's Bluetooth hosts current.
    fn update_tray(&mut self) {
        let Some(t) = self.tray.as_mut() else { return };
        let state = {
            let sh = self.shared.lock().unwrap();
            sh.snap.as_ref().map_or_else(
                || TrayState { language: odkvmctl::i18n::current(), ..Default::default() },
                |s| TrayState {
                    active: Some(s.status.active),
                    pcs: s.panel_pcs().collect(),
                    colors: pc_colors(s),
                    hosts: s.bt_bonded().map(|h| (h.slot, h.name.clone())).collect(),
                    bt_active: s.status.bt_active,
                    language: odkvmctl::i18n::current(),
                },
            )
        };
        if self.tray_state.as_ref() != Some(&state) {
            t.update(&state);
            self.tray_state = Some(state);
        }
    }

    /// The active target's colour, or a neutral blue without a KVM.
    fn accent(&self) -> Color32 {
        let sh = self.shared.lock().unwrap();
        sh.snap.as_ref().map_or(look::NEUTRAL, accent_of)
    }

    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(a) = self.tray_rx.try_recv() {
            match a {
                TrayAction::Switch(t) => self.switch_to(t),
                TrayAction::Open(Some(token)) if cfg!(target_os = "linux") => {
                    self.reopen = Some(token);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                TrayAction::Open(_) => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    // Wayland ignores Focus without an activation token; this at least flags the taskbar entry.
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(
                        egui::UserAttentionType::Informational,
                    ));
                }
                TrayAction::Quit => {
                    self.quitting = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
        if HIDE_ON_CLOSE && ctx.input(|i| i.viewport().close_requested()) && self.tray.is_some() && !self.quitting {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }
        self.update_tray();
        let want = (self.accent(), self.local.theme);
        if self.styled != Some(want) {
            look::apply(ctx, want.0);
            ctx.set_theme(look::preference(want.1));
            self.styled = Some(want);
        }
        // The simulator may be chosen, and left, while the window is open.
        let title = (self.shared.lock().unwrap().simulate, odkvmctl::i18n::current());
        if cfg!(not(target_arch = "wasm32")) && self.titled.as_ref() != Some(&title) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(window_title(title.0)));
            self.titled = Some(title);
        }
    }

    /// The logo's icon and wordmark as textures, and the wordmark's aspect ratio; drawn again for a new window and when
    /// the display scale changes.
    fn logo(&mut self, ctx: &egui::Context) -> (egui::TextureId, egui::TextureId, f32) {
        let ppp = ctx.pixels_per_point();
        if self.logo.as_ref().is_none_or(|l| l.0 != *ctx || l.1 != ppp) {
            let texture = |name: &str, (w, h, rgba): (usize, usize, Vec<u8>)| {
                let image = egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba);
                ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
            };
            let px = (LOGO_ICON * ppp).round() as usize;
            let icon = texture("logo-icon", (px, px, icon::icon_rgba(px, true)));
            let word = texture("logo-wordmark", icon::wordmark_rgba((LOGO_WORDMARK * ppp).round() as usize));
            self.logo = Some((ctx.clone(), ppp, icon, word));
        }
        let (_, _, icon, word) = self.logo.as_ref().unwrap();
        (icon.id(), word.id(), word.aspect_ratio())
    }

    fn sidebar(&mut self, ui: &mut egui::Ui, snap: Option<&Snapshot>) {
        let accent = self.accent();
        ui.add_space(6.0);
        let (icon, word, aspect) = self.logo(ui.ctx());
        ui.horizontal(|ui| {
            ui.add(egui::Image::new((icon, egui::vec2(LOGO_ICON, LOGO_ICON))));
            let size = egui::vec2(LOGO_WORDMARK * aspect, LOGO_WORDMARK);
            ui.add(egui::Image::new((word, size)).tint(ui.visuals().strong_text_color()));
        });
        ui.add_space(14.0);
        // A page that goes away for a moment (the wireless module restarting) comes back by itself: the window shows the
        // Overview meanwhile, and doesn't forget where you were.
        if !self.page.shown(snap) {
            self.hidden_page.get_or_insert(self.page);
            self.page = Page::Overview;
        } else if let Some(p) = self.hidden_page.filter(|p| p.shown(snap)) {
            self.page = p;
            self.hidden_page = None;
        }
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
            self.sidebar_foot(ui, snap);
            ui.add_space(6.0);
            // The pages get what is left between the logo and the foot, and scroll where that is too little.
            let rest = ui.available_rect_before_wrap();
            if !rest.is_positive() {
                return;
            }
            let down = egui::UiBuilder::new().max_rect(rest).layout(egui::Layout::top_down(egui::Align::Min));
            ui.scope_builder(down, |ui| {
                // The bar shows also without the pointer on it: cut off between two entries, nothing else says there
                // are more.
                ui.spacing_mut().scroll.dormant_handle_opacity = 0.5;
                ui.spacing_mut().item_spacing.y = 2.0;
                egui::ScrollArea::vertical().id_salt("nav-pages").auto_shrink(false).show(ui, |ui| {
                    for page in Page::ALL.into_iter().filter(|p| p.shown(snap)) {
                        let (glyph, color) = page.icon();
                        let entry = look::nav_item(ui, glyph, color, &page.title(), self.page == page, accent);
                        if entry.clicked() {
                            self.page = page;
                            self.hidden_page = None;
                        }
                        // Also a page opened from elsewhere (a hint that leads to Firmware).
                        if self.page == page && self.nav_page != Some(page) {
                            self.nav_page = Some(page);
                            entry.scroll_to_me(None);
                        }
                    }
                });
            });
        });
    }

    /// Quick controls at the sidebar's foot, as the Creative App keeps its output switch and volume there; `ui` is laid
    /// out bottom-up.
    fn sidebar_foot(&mut self, ui: &mut egui::Ui, snap: Option<&Snapshot>) {
        ui.add_space(4.0);
        let dark = ui.visuals().dark_mode;
        let label = if dark { format!("☀  {}", fl!("light-mode")) } else { format!("🌙  {}", fl!("dark-mode")) };
        if ui.add(egui::Button::new(label).frame(false)).clicked() {
            self.local.theme = if dark { local::Theme::Light } else { local::Theme::Dark };
            self.local_changed(ui.ctx());
        }
        let Some(s) = snap else {
            look::note(ui, fl!("no-kvm-connected"));
            return;
        };
        let locked = s.status.flags & status_flags::SW_CONFIG_ALLOWED == 0;
        let mut b = config(s, |v| if let ConfigValue::LedBrightness(b) = v { Some(*b) } else { None }).unwrap_or(64);
        ui.add_enabled_ui(!locked, |ui| {
            ui.spacing_mut().slider_width = ui.available_width() - 50.0;
            if ui.add(egui::Slider::new(&mut b, 0..=255).show_value(false).text(fl!("leds"))).changed() {
                self.set(ConfigValue::LedBrightness(b));
            }
        });
        ui.add_space(4.0);
        // The paired Bluetooth hosts, small, under PC1 | PC2 (bottom-up: added before what sits above them).
        self.sidebar_bt(ui, s);
        // The PCs in the rear panel's order (PC1 | PC2, or PC1 | PC3 | PC4 | PC2): the switch, coloured like the
        // KVM's LEDs.
        let colors = pc_colors(s);
        let switchable = s.status.flags & status_flags::SW_SWITCH_ALLOWED != 0;
        let pcs: Vec<Pc> = s.panel_pcs().collect();
        // `columns` would lay out downwards from the bottom-up cursor, below the panel.  Four PCs on two rows
        // (`pcs_per_row`), the bottom one added first.
        let per_row = pcs_per_row(pcs.len());
        for row in pcs.chunks(per_row).rev() {
            ui.horizontal(|ui| {
                let n = per_row as f32;
                let width = (ui.available_width() - ui.spacing().item_spacing.x * (n - 1.0)) / n;
                for pc in row.iter().copied() {
                    let active = s.status.active == pc && s.status.bt_active == 0;
                    let c = look::color32(colors[pc.index()]);
                    let ink = if active { Color32::WHITE } else { look::ink_on(c, look::palette(ui).sidebar) };
                    let text = RichText::new(pc.name().to_uppercase()).strong().color(ink);
                    let button = egui::Button::new(text)
                        .fill(if active { c } else { c.gamma_multiply(0.12) })
                        .stroke(egui::Stroke::new(1.0, c))
                        .min_size(egui::vec2(width, 34.0));
                    if ui.add_enabled(switchable || active, button).clicked() && !active {
                        self.switch(pc);
                    }
                }
            });
        }
        ui.label(RichText::new(fl!("active-pc")).strong());
        if let Some((active, count, list)) = s.profiles() {
            ui.add_space(8.0);
            let mut pick = active;
            ui.add_enabled_ui(!locked, |ui| {
                egui::ComboBox::from_id_salt("profile")
                    .selected_text(&list[active as usize].name)
                    .width(ui.available_width())
                    .show_ui(ui, |ui| {
                        for (i, p) in list.iter().enumerate().take(count as usize) {
                            ui.selectable_value(&mut pick, i as u8, &p.name);
                        }
                    });
            });
            if pick != active {
                self.set(ConfigValue::Profile(pick));
            }
            ui.label(RichText::new(fl!("profile")).strong());
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let (snap, device, error, mismatch, not_allowed) = {
            let sh = self.shared.lock().unwrap();
            (sh.snap.clone(), sh.device.clone(), sh.error.clone(), sh.mismatch.is_some(), sh.not_allowed)
        };
        // Off the Keymaps page the controls are no longer watched (nor kept from the hosts).
        if self.page != Page::Keymaps {
            for cmd in self.keymaps.leave() {
                self.send(cmd);
            }
        }
        let palette = look::palette(ui);
        egui::Panel::left("nav")
            .exact_size(212.0)
            .resizable(false)
            .frame(Frame::new().fill(palette.sidebar).inner_margin(Margin::same(12)))
            .show(ui, |ui| self.sidebar(ui, snap.as_ref()));
        let content = Frame::new().fill(ui.visuals().panel_fill).inner_margin(Margin {
            left: 24,
            right: 24,
            top: 18,
            bottom: 12,
        });
        egui::CentralPanel::no_frame().frame(content).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(self.page.title()).size(24.0).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match (&device, &snap) {
                    (Some(d), Some(_)) => chip(ui, &fl!("connected-to", device = d.as_str()), GOOD),
                    (Some(_), None) => chip(ui, &fl!("reading"), WARN),
                    (None, _) => chip(ui, &fl!("not-connected"), WARN),
                });
            });
            if let Some(e) = &error {
                ui.label(RichText::new(e).color(ink(ui, BAD)));
            }
            ui.add_space(8.0);
            if snap.as_ref().is_some_and(|s| s.info.caps & caps::SIMULATED != 0) {
                self.sim_banner(ui);
            }
            #[cfg(target_arch = "wasm32")]
            self.web_banner(ui);
            if snap.as_ref().is_some_and(|s| s.status.bt_passkey != 0) && self.page != Page::Bluetooth {
                self.passkey_banner(ui, snap.as_ref().map(|s| &s.status));
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| match (self.page, snap.as_ref()) {
                (Page::Displays, s) => {
                    let direct = self.shared.lock().unwrap().direct_boxes.clone();
                    let cx = displays::Context { snap: s, direct: &direct };
                    let wake = self.wake.clone();
                    let mut asked = Vec::new();
                    if self.displays.ui(ui, &mut self.local, &cx, &wake, &mut |c| asked.push(c)) {
                        self.local_changed(ui.ctx());
                    }
                    for c in asked {
                        match c {
                            displays::BoxCmd::Select(i, input) => self.send(UiCmd::BoxSelect(i, input)),
                            displays::BoxCmd::Identify(i) => self.send(UiCmd::BoxIdentify(i)),
                            displays::BoxCmd::Setting(slot, b) => self.set(ConfigValue::Box(slot, b)),
                            displays::BoxCmd::Direct(d) => self.shared.lock().unwrap().direct_cmds.push(d),
                        }
                    }
                }
                (Page::Settings, s) => self.settings(ui, s),
                (Page::Firmware, s) => self.firmware(ui, s),
                (_, None) if mismatch => self.mismatch(ui),
                (_, None) if not_allowed.is_some() => self.not_allowed(ui, not_allowed == Some(true)),
                (_, None) => self.no_kvm(ui),
                (Page::Overview, Some(s)) => self.overview(ui, s),
                (Page::Ports, Some(s)) => self.ports(ui, s),
                (Page::Keyboard, Some(s)) => self.keyboard(ui, s),
                (Page::Keymaps, Some(s)) => self.keymaps(ui, s),
                (Page::Bluetooth, Some(s)) => self.bluetooth(ui, s),
                (Page::Screens, Some(s)) => self.screens(ui, s),
                (Page::Sound, Some(s)) => self.sound(ui, s),
            });
        });
        self.backup_window(ui.ctx(), snap.as_ref());
    }
}

/// What eframe runs for one window; the [`App`] outlives it.
struct Window<'a>(&'a mut App);

impl eframe::App for Window<'_> {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.0.logic(ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.0.ui(ui, frame);
    }
}

/// The window's title: the product and this program's version, and whether the KVM is the simulated one.
pub(crate) fn window_title(sim: bool) -> String {
    let version = env!("CARGO_PKG_VERSION");
    if sim { fl!("window-title-sim", version = version) } else { fl!("window-title", version = version) }
}

#[cfg(not(target_arch = "wasm32"))]
fn options(sim: bool, visible: bool) -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(window_title(sim))
            .with_app_id("opendyn-kvm")
            .with_visible(visible)
            .with_icon(egui::IconData { rgba: icon::icon_rgba(64, true), width: 64, height: 64 })
            .with_inner_size([900.0, 680.0])
            .with_min_inner_size([720.0, 480.0]),
        // eframe keeps its event loop, so windows can close and open again in one process.
        run_and_return: true,
        ..Default::default()
    }
}

/// In a browser (the web build) the page starts the window in its canvas: `web::start`.
#[cfg(target_arch = "wasm32")]
fn main() {
    web::start();
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    // The language set on this computer (Settings), or the system's.
    odkvmctl::i18n::init(local::load().language.as_deref());
    let sim = std::env::args().any(|a| a == "--sim");
    let in_tray = std::env::args().any(|a| a == autostart::TRAY_ARG);
    // A start at login while a copy already runs just leaves; any other start opens that copy's window.
    let listener = match single::claim(sim, !in_tray) {
        single::Claim::Running => return Ok(()),
        single::Claim::First(l) => l,
    };
    // Installed from a package: the menu entry of a development build would hide the package's (Linux).
    for path in autostart::retire_development_entry() {
        eprintln!("removed the development build's {}", path.display());
    }
    // The worker and the tray outlive windows; the wake-up goes to whichever window is open.
    let window_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::default();
    let wake: Wake = {
        let slot = window_ctx.clone();
        Arc::new(move || {
            if let Some(ctx) = slot.lock().unwrap().as_ref() {
                ctx.request_repaint();
            }
        })
    };
    let shared = Arc::new(Mutex::new(Shared::default()));
    let (tx, rx) = channel();
    worker::spawn(sim, true, shared.clone(), rx, wake.clone());
    worker::spawn_boot_scan(sim, shared.clone(), wake.clone());
    let (tray_tx, tray_rx) = channel();
    let mut app = App::new(shared, tx, tray_rx, wake.clone());
    // Screen hop's cursor placed from here, where the system lets a program (never with the simulator: its pointer
    // isn't this computer's).
    app.placer.enabled.store(app.local.place_cursor, std::sync::atomic::Ordering::Relaxed);
    if !sim {
        let w = wake.clone();
        odkvmctl::placer::spawn(app.placer.clone(), move || w());
    }
    if let Some(l) = listener {
        single::listen(l, tray_tx.clone(), wake.clone());
    }
    // Linux: the tray runs on its own D-Bus thread. Windows and macOS: it must be created on the window's event-loop
    // thread, which happens with the first window below.
    let mut tray_tx = Some(tray_tx);
    if !TRAY_IN_WINDOW {
        app.tray = Tray::new(tray_tx.take().unwrap(), wake.clone());
    }

    // In the tray from the start: on Linux no window until Open; on Windows and macOS the window exists (its event loop
    // runs the tray icon) but stays hidden. Without a tray there is nothing to start into, so the window shows.
    let mut window = !(in_tray && (TRAY_IN_WINDOW || app.tray.is_some()));
    loop {
        if window {
            let (slot, wake_w, tray_tx_w) = (window_ctx.clone(), wake.clone(), tray_tx.take());
            let hidden = in_tray && TRAY_IN_WINDOW && tray_tx_w.is_some();
            let app_ref = &mut app;
            // A new window gets its style and title set on its first frame.
            app_ref.styled = None;
            app_ref.titled = None;
            eframe::run_native(
                "opendyn-kvm",
                options(sim, !hidden),
                Box::new(move |cc| {
                    *slot.lock().unwrap() = Some(cc.egui_ctx.clone());
                    if let Some(t) = tray_tx_w {
                        app_ref.tray = Tray::new(t, wake_w);
                    }
                    if hidden && app_ref.tray.is_none() {
                        cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    }
                    Ok(Box::new(Window(app_ref)))
                }),
            )?;
            *window_ctx.lock().unwrap() = None;
        }
        window = true;
        if app.quitting || app.tray.is_none() {
            return Ok(());
        }
        // The window is closed but the tray stays: wait for Open or Quit, keeping the icon current.
        let token = match app.reopen.take() {
            Some(t) => Some(t),
            None => loop {
                match app.tray_rx.recv_timeout(odkvmctl::time::Duration::from_millis(300)) {
                    Ok(TrayAction::Open(t)) => break t,
                    Ok(TrayAction::Quit) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                    Ok(TrayAction::Switch(t)) => app.switch_to(t),
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                }
                app.update_tray();
            },
        };
        if let Some(t) = token {
            // egui-winit hands XDG_ACTIVATION_TOKEN to the new window (and clears it again).
            // SAFETY: the other threads (worker, D-Bus) don't read the environment after start-up.
            unsafe { std::env::set_var("XDG_ACTIVATION_TOKEN", t) };
        }
        // Fresh window: reload the hotkey fields from the device.
        app.hotkeys_loaded = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window's state against the simulator, with one made-up monitor, once the simulator has answered.
    fn simulated() -> (egui::Context, App, Arc<Mutex<Shared>>) {
        let ctx = egui::Context::default();
        let wake: Wake = Arc::new(|| {});
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (tx, rx) = channel();
        worker::spawn(true, false, shared.clone(), rx, wake.clone());
        let (_tray_tx, tray_rx) = channel();
        let mut app = App::new(shared.clone(), tx, tray_rx, wake);
        // Not this computer's settings file: the tests neither depend on it nor write it.
        app.local = local::Local::default();
        app.displays = displays::Displays::found(vec![odkvmctl::ddc::Display {
            id: "XYZ-1A2B-TEST".into(),
            name: "Monitor 24 (HDMI-A-1)".into(),
            inputs: vec![0x0F, 0x10, 0x11, 0x12],
            current: Some(0x12),
            error: None,
        }]);
        let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(5);
        while shared.lock().unwrap().snap.is_none() {
            assert!(odkvmctl::time::Instant::now() < deadline, "simulator never answered");
            std::thread::sleep(odkvmctl::time::Duration::from_millis(20));
        }
        (ctx, app, shared)
    }

    /// The centres of the buttons labelled `label` in a frame's accessibility tree, top to bottom.
    fn buttons_at(out: &egui::FullOutput, label: &str) -> Vec<egui::Pos2> {
        let Some(update) = out.platform_output.accesskit_update.as_ref() else { return Vec::new() };
        let mut at: Vec<egui::Pos2> = update
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == egui::accesskit::Role::Button && n.label() == Some(label))
            .filter_map(|(_, n)| n.bounds())
            .map(|r| egui::pos2(((r.x0 + r.x1) / 2.0) as f32, ((r.y0 + r.y1) / 2.0) as f32))
            .collect();
        at.sort_by(|a, b| a.y.total_cmp(&b.y));
        at
    }

    /// The Keyboard page's hotkey list, against the simulator: Add puts an entry on the KVM that does something no
    /// entry does yet (Select PC1, the toggle being taken), Apply gives it the hotkey typed, Remove takes it off again.
    /// The default entry stays throughout.
    #[test]
    fn hotkeys_are_added_set_and_removed_on_the_keyboard_page() {
        use kvm_proto::ctrl::{Host, Hotkey, HotkeyAction, HotkeyBinding};
        let (ctx, mut app, shared) = simulated();
        ctx.enable_accesskit();
        app.page = Page::Keyboard;
        let mut frame = eframe::Frame::_new_kittest();
        let mut time = 0.0;
        let mut run = |app: &mut App, events: Vec<egui::Event>| {
            time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 1400.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            app.logic(&ctx, &mut frame);
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear();
            out
        };
        let click = |run: &mut dyn FnMut(&mut App, Vec<egui::Event>) -> egui::FullOutput,
                     app: &mut App,
                     label: &str,
                     nth: usize| {
            let at = buttons_at(&run(app, vec![]), label);
            let at = *at.get(nth).unwrap_or_else(|| panic!("no button {label:?} number {nth} of {}", at.len()));
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            run(app, vec![egui::Event::PointerMoved(at), button(true)]);
            run(app, vec![button(false)]);
        };
        let entry = |i: usize| shared.lock().unwrap().snap.as_ref().map(pages::hotkey_list).map(|l| l[i]);
        let wait = |what: &str, done: &dyn Fn() -> bool| {
            let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(6);
            while !done() {
                assert!(odkvmctl::time::Instant::now() < deadline, "never: {what}");
                std::thread::sleep(odkvmctl::time::Duration::from_millis(20));
            }
        };
        let toggle = HotkeyBinding::new(HotkeyAction::TogglePc, Hotkey::double_tap(0x47, true));
        run(&mut app, vec![]);
        assert_eq!((entry(0), app.hotkeys[0].as_str()), (Some(toggle), "double:scrolllock"));

        click(&mut run, &mut app, &fl!("hotkey-add"), 0);
        let pc1 = HotkeyAction::SelectHost(Host::Pc1);
        wait("an entry added", &|| entry(1) == Some(HotkeyBinding::new(pc1, Hotkey::NONE)));
        run(&mut app, vec![]);
        assert_eq!(app.hotkeys[1], "");

        app.hotkeys[1] = "ctrl+alt+1".into();
        click(&mut run, &mut app, &fl!("apply"), 1);
        wait("its hotkey set", &|| entry(1) == Some(HotkeyBinding::new(pc1, Hotkey::combo(0x05, 0x1E))));

        click(&mut run, &mut app, pages::REMOVE, 1);
        wait("the entry removed", &|| entry(1).is_some_and(|b| !b.is_used()));
        assert_eq!(entry(0), Some(toggle));
        assert_eq!(buttons_at(&run(&mut app, vec![]), pages::REMOVE).len(), 1);
    }

    /// The Audio page's microphone: "every PC" is the first choice of its list, and picking it sets it on the KVM.
    #[test]
    fn every_pc_is_the_first_choice_for_the_microphone() {
        use kvm_proto::ctrl::MicRoute;
        let (ctx, mut app, shared) = simulated();
        ctx.enable_accesskit();
        let route = || {
            let s = shared.lock().unwrap();
            config(s.snap.as_ref()?, |v| if let ConfigValue::MicRoute(r) = v { Some(*r) } else { None })
        };
        let wait = |want: MicRoute| {
            let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(6);
            while route() != Some(want) {
                assert!(odkvmctl::time::Instant::now() < deadline, "never: {want:?}");
                std::thread::sleep(odkvmctl::time::Duration::from_millis(20));
            }
        };
        app.send(UiCmd::Config(ConfigValue::MicRoute(MicRoute::Active)));
        wait(MicRoute::Active);
        app.page = Page::Sound;
        let mut frame = eframe::Frame::_new_kittest();
        let mut time = 0.0;
        let mut run = |app: &mut App, events: Vec<egui::Event>| {
            time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 1400.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            app.logic(&ctx, &mut frame);
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear();
            out
        };
        let mut click = |app: &mut App, at: egui::Pos2| {
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            run(app, vec![egui::Event::PointerMoved(at), button(true)]);
            run(app, vec![button(false)]);
            run(app, vec![]);
            run(app, vec![])
        };
        let out = click(&mut app, egui::Pos2::ZERO);
        let nodes = &out.platform_output.accesskit_update.as_ref().unwrap().nodes;
        let list = nodes.iter().find(|(_, n)| {
            n.role() == egui::accesskit::Role::ComboBox && n.value() == Some(fl!("sound-mic-active").as_str())
        });
        let r = list.and_then(|(_, n)| n.bounds()).expect("no list of who hears it");
        let out = click(&mut app, egui::pos2(((r.x0 + r.x1) / 2.0) as f32, ((r.y0 + r.y1) / 2.0) as f32));
        let every = buttons_at(&out, &fl!("sound-mic-every"))[0];
        assert!(every.y < buttons_at(&out, &fl!("sound-mic-off"))[0].y);
        click(&mut app, every);
        wait(MicRoute::Every);
    }

    /// A KVM whose firmware speaks another protocol: the window reads nothing but its identity, every page says so and
    /// leads to the Firmware page, which offers the update.
    #[test]
    fn firmware_of_another_protocol_gets_only_the_update() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let wake: Wake = Arc::new(|| {});
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (tx, rx) = channel();
        let other = kvm_proto::ctrl::PROTOCOL_VERSION + 1;
        let connect =
            move |_sim: bool| Ok(odkvmctl::Client::new(Box::new(odkvmctl::sim::SimTransport::new().speaking(other))));
        worker::spawn_with(false, shared.clone(), rx, wake.clone(), connect, || false);
        let (_tray_tx, tray_rx) = channel();
        let mut app = App::new(shared.clone(), tx, tray_rx, wake);
        app.local = local::Local::default();
        let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(5);
        while shared.lock().unwrap().mismatch.is_none() {
            assert!(odkvmctl::time::Instant::now() < deadline, "the mismatch never seen");
            std::thread::sleep(odkvmctl::time::Duration::from_millis(20));
        }
        {
            let s = shared.lock().unwrap();
            assert!(s.snap.is_none());
            assert!(s.error.as_deref().is_some_and(|e| e.contains(env!("CARGO_PKG_VERSION"))), "{:?}", s.error);
        }
        let mut frame = eframe::Frame::_new_kittest();
        let mut run = |app: &mut App, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 1400.0))),
                events,
                ..Default::default()
            };
            app.logic(&ctx, &mut frame);
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear();
            out
        };
        let says = |out: &egui::FullOutput, text: &str| {
            out.platform_output
                .accesskit_update
                .as_ref()
                .is_some_and(|u| u.nodes.iter().any(|(_, n)| n.label() == Some(text) || n.value() == Some(text)))
        };
        for page in [Page::Overview, Page::Ports, Page::Keyboard] {
            app.page = page;
            assert!(says(&run(&mut app, vec![]), &fl!("mismatch-title")), "{page:?}");
        }
        app.page = Page::Firmware;
        assert!(button_at(&run(&mut app, vec![]), &fl!("install")).is_some(), "no update offered");
    }

    /// The centre of the button labelled `label` in a frame's accessibility tree.
    fn button_at(out: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
        let nodes = &out.platform_output.accesskit_update.as_ref()?.nodes;
        let (_, n) =
            nodes.iter().find(|(_, n)| n.role() == egui::accesskit::Role::Button && n.label() == Some(label))?;
        let r = n.bounds()?;
        Some(egui::pos2(((r.x0 + r.x1) / 2.0) as f32, ((r.y0 + r.y1) / 2.0) as f32))
    }

    /// The centre of the backup list's row whose label (when, why, firmware) has `part` as one of its parts.
    fn row_at(out: &egui::FullOutput, part: &str) -> Option<egui::Pos2> {
        let nodes = &out.platform_output.accesskit_update.as_ref()?.nodes;
        let (_, n) = nodes.iter().find(|(_, n)| {
            n.role() == egui::accesskit::Role::Button && n.label().is_some_and(|l| l.split(", ").any(|p| p == part))
        })?;
        let r = n.bounds()?;
        Some(egui::pos2(((r.x0 + r.x1) / 2.0) as f32, ((r.y0 + r.y1) / 2.0) as f32))
    }

    /// The restore window (Settings, backups): a backup picked shows what restoring it changes and the restore button, and the
    /// button stays put for the frames after the worker has answered.
    #[test]
    fn the_restore_button_stays_put_after_the_worker_answers() {
        // A temp settings folder, so the backups folder is this test's own.
        let dir = std::env::temp_dir().join(format!("opendyn-kvm-test-restore-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &dir) };
        let backup_path = {
            let mut c = odkvmctl::Client::new(Box::new(odkvmctl::sim::SimTransport::new()));
            let env =
                odkvmctl::mirror::capture(&mut c, odkvmctl::mirror::Source::Cli, odkvmctl::mirror::Reason::Manual)
                    .unwrap();
            odkvmctl::mirror::save_backup(&env, None).unwrap()
        };
        // Its row in the list: "just now, On request, <firmware>".
        let name = odkvmctl::mirror::Reason::Manual.text();
        assert!(backup_path.exists());
        // The live simulator now differs from the backup, so the diff is not empty.
        let (ctx, mut app, shared) = simulated();
        app.page = Page::Settings;
        app.backup_window = true;
        app.send(UiCmd::Config(ConfigValue::LedBrightness(200)));
        let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(10);
        while shared.lock().unwrap().snap.as_ref().is_none_or(|s| {
            config(s, |v| if let ConfigValue::LedBrightness(b) = v { Some(*b) } else { None }).is_none_or(|b| b != 200)
        }) {
            assert!(odkvmctl::time::Instant::now() < deadline, "led-brightness never became 200");
            std::thread::sleep(odkvmctl::time::Duration::from_millis(50));
        }
        ctx.enable_accesskit();
        let mut frame = eframe::Frame::_new_kittest();
        let mut time = 0.0;
        let mut run = |app: &mut App, events: Vec<egui::Event>| {
            time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 1600.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            app.logic(&ctx, &mut frame);
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear();
            out
        };
        // Pick the backup from the list.
        // A window of egui's is laid out unseen in its first frame.
        let at = (0..5)
            .find_map(|_| row_at(&run(&mut app, vec![]), &name))
            .unwrap_or_else(|| panic!("no backup label {name:?}"));
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(&mut app, vec![egui::Event::PointerMoved(at), button(true)]);
        run(&mut app, vec![button(false)]);
        // The worker reads the backup and answers with what it would change.
        let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(10);
        loop {
            if shared.lock().unwrap().mirror_info.as_ref().is_some_and(|r| r.is_ok()) {
                break;
            }
            assert!(odkvmctl::time::Instant::now() < deadline, "the worker never answered");
            std::thread::sleep(odkvmctl::time::Duration::from_millis(20));
        }
        // The button must stay put for the frames after the answer.
        let label = fl!("backup-restore-it");
        let mut hidden = Vec::new();
        for f in 0..60 {
            let out = run(&mut app, vec![]);
            if button_at(&out, &label).is_none() {
                hidden.push(f);
            }
        }
        unsafe { std::env::remove_var("XDG_CONFIG_HOME") };
        let _ = std::fs::remove_dir_all(&dir);
        assert!(hidden.is_empty(), "the restore button vanished in frames {hidden:?}");
    }

    /// Without a KVM the window offers the simulator. Chosen, the worker changes over at once, every page says so at
    /// the top with the way back, which turns into "use it" once a KVM is plugged in; leaving goes back to looking for
    /// the KVM. The window's title follows. (The "KVM" here is never there and the plugged-in one never opened.)
    #[test]
    fn without_a_kvm_the_simulator_can_be_tried_and_left() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let wake: Wake = Arc::new(|| {});
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (tx, rx) = channel();
        let plugged_in = Arc::new(AtomicBool::new(false));
        let connect = |sim: bool| {
            if sim {
                Ok(odkvmctl::Client::new(Box::new(odkvmctl::sim::SimTransport::new())))
            } else {
                Err(odkvmctl::Error::Transport(fl!("no-kvm-found")))
            }
        };
        let present = {
            let p = plugged_in.clone();
            move || p.load(Ordering::Relaxed)
        };
        worker::spawn_with(false, shared.clone(), rx, wake.clone(), connect, present);
        let (_tray_tx, tray_rx) = channel();
        let mut app = App::new(shared.clone(), tx, tray_rx, wake);
        app.local = local::Local::default();
        let mut frame = eframe::Frame::_new_kittest();
        let mut time = 0.0;
        let mut run = |app: &mut App, events: Vec<egui::Event>| {
            time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 1300.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            app.logic(&ctx, &mut frame);
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear();
            out
        };
        let click =
            |run: &mut dyn FnMut(&mut App, Vec<egui::Event>) -> egui::FullOutput, app: &mut App, label: &str| {
                let at = button_at(&run(app, vec![]), label).unwrap_or_else(|| panic!("no button {label:?}"));
                let button = |pressed| egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                };
                run(app, vec![egui::Event::PointerMoved(at), button(true)]);
                run(app, vec![button(false)]);
            };
        let wait = |what: &str, done: &dyn Fn(&Shared) -> bool| {
            let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(6);
            while !done(&shared.lock().unwrap()) {
                assert!(odkvmctl::time::Instant::now() < deadline, "never: {what}");
                std::thread::sleep(odkvmctl::time::Duration::from_millis(20));
            }
        };
        let simulated = |s: &Shared| s.snap.as_ref().is_some_and(|s| s.info.caps & caps::SIMULATED != 0);
        let title = |out: &egui::FullOutput| {
            out.viewport_output.values().flat_map(|v| &v.commands).find_map(|c| match c {
                egui::ViewportCommand::Title(t) => Some(t.clone()),
                _ => None,
            })
        };

        wait("no KVM", &|s| s.error.is_some());
        assert_eq!(title(&run(&mut app, vec![])), Some(window_title(false)));
        assert!(window_title(false).ends_with(env!("CARGO_PKG_VERSION")));
        click(&mut run, &mut app, &fl!("try-sim"));
        assert!(shared.lock().unwrap().simulate);
        wait("the simulator", &simulated);
        let out = run(&mut app, vec![]);
        assert_eq!(title(&out), Some(window_title(true)));
        assert!(button_at(&out, &fl!("sim-leave")).is_some() && button_at(&out, &fl!("sim-use-kvm")).is_none());
        // Every page has the banner.
        for page in Page::ALL {
            app.page = page;
            assert!(button_at(&run(&mut app, vec![]), &fl!("sim-leave")).is_some(), "no way back on {page:?}");
        }
        app.page = Page::Overview;

        plugged_in.store(true, Ordering::Relaxed);
        wait("the KVM seen", &|s| s.kvm_present);
        click(&mut run, &mut app, &fl!("sim-use-kvm"));
        assert!(!shared.lock().unwrap().simulate);
        wait("back to looking for the KVM", &|s| s.snap.is_none() && s.error.is_some() && !s.kvm_present);
        let out = run(&mut app, vec![]);
        assert_eq!(title(&out), Some(window_title(false)));
        assert!(button_at(&out, &fl!("try-sim")).is_some());
    }

    /// Drives every page in both themes headlessly against the simulator: catches panics and checks a switch
    /// round-trips.
    #[test]
    fn every_page_renders_against_the_simulator() {
        let (ctx, mut app, shared) = simulated();
        let mut frame = eframe::Frame::_new_kittest();
        for theme in [local::Theme::Dark, local::Theme::Light] {
            // Not saved: this test must not write the user's settings.
            app.local.theme = theme;
            for page in Page::ALL {
                app.page = page;
                for _ in 0..3 {
                    let input = egui::RawInput::default();
                    app.logic(&ctx, &mut frame);
                    let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
                    // No renderer here: drop the font texture uploads on purpose.
                    out.textures_delta.clear();
                }
            }
            assert_eq!(ctx.theme(), if theme == local::Theme::Dark { egui::Theme::Dark } else { egui::Theme::Light });
        }
        assert_eq!(app.hotkeys[0], "double:scrolllock");
        app.send(UiCmd::Switch(Target::Pc2));
        let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(5);
        loop {
            let active = shared.lock().unwrap().snap.as_ref().map(|s| s.status.active);
            if active == Some(Pc::Pc2) {
                break;
            }
            assert!(odkvmctl::time::Instant::now() < deadline, "switch never showed up");
            std::thread::sleep(odkvmctl::time::Duration::from_millis(20));
        }
    }

    /// In the smallest window the sidebar's pages scroll above the quick controls, which stay: the last page is reached
    /// with the wheel, and a page opened from elsewhere is brought into view.
    #[test]
    fn the_sidebars_pages_scroll_in_a_low_window() {
        let (ctx, mut app, _shared) = simulated();
        ctx.enable_accesskit();
        let mut frame = eframe::Frame::_new_kittest();
        let mut time = 0.0;
        // The first and last entry's places in the sidebar and the foot's top (the profile, 100 above PC1) after `events` and the frames an animation takes.
        let mut run = |app: &mut App, events: Vec<egui::Event>| {
            let mut events = Some(events);
            let mut at = (0.0, 0.0, 0.0);
            for _ in 0..12 {
                time += 0.1;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(720.0, 480.0))),
                    time: Some(time),
                    events: events.take().unwrap_or_default(),
                    ..Default::default()
                };
                app.logic(&ctx, &mut frame);
                let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
                out.textures_delta.clear();
                let y =
                    |label: &str| buttons_at(&out, label).into_iter().find(|p| p.x < 212.0).map_or(f32::NAN, |p| p.y);
                at = (y(&Page::Overview.title()), y(&Page::Firmware.title()), y("PC1") - 100.0);
            }
            at
        };
        let (first, last, foot) = run(&mut app, Vec::new());
        assert!(first > 50.0 && first < foot, "{first} {foot}");
        assert!(last > foot, "the pages fit: {last} {foot}");
        let over = egui::pos2(100.0, first);
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -2000.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        };
        let (_, last, still) = run(&mut app, vec![egui::Event::PointerMoved(over), wheel]);
        assert!(last > 50.0 && last < foot, "{last} {foot}");
        assert_eq!(still, foot, "the quick controls stay");
        let click = |pressed| egui::Event::PointerButton {
            pos: egui::pos2(100.0, last),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        run(&mut app, vec![egui::Event::PointerMoved(egui::pos2(100.0, last))]);
        run(&mut app, vec![click(true), click(false)]);
        assert!(app.page == Page::Firmware);
        app.page = Page::Overview;
        let (first, last, _) = run(&mut app, Vec::new());
        assert!(first > 50.0 && first < foot && last > foot, "{first} {last} {foot}");
    }

    /// A screen dragged on the Screen hop page's canvas stays where it was dropped, in the page's draft: the KVM keeps
    /// its arrangement until Apply, then has the screen there, and the draft goes once the KVM's copy confirms it. The
    /// arrangement is picked on the page (arrangement 2, which no profile uses).
    #[test]
    fn a_screen_dragged_on_the_canvas_stays_where_it_is_dropped() {
        use kvm_proto::ctrl::{Host, Screen};
        let (ctx, mut app, shared) = simulated();
        let mut frame = eframe::Frame::_new_kittest();
        for v in [
            ConfigValue::AbsPointer(true),
            ConfigValue::Screen(2, 0, Screen::new(Host::Pc1, 1920, 1080, [0, 0])),
            ConfigValue::Screen(2, 1, Screen::new(Host::Pc2, 1920, 1080, [1920, 0])),
        ] {
            app.send(UiCmd::Config(v));
        }
        app.screens.pick(2);
        let kvm_at = |shared: &Mutex<Shared>| {
            shared.lock().unwrap().snap.as_ref().map(|s| s.hop()).map(|h| h.arrangements[2].screens[1].at)
        };
        let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(5);
        while kvm_at(&shared) != Some([1920, 0]) {
            assert!(odkvmctl::time::Instant::now() < deadline, "the screens never reached the simulator");
            std::thread::sleep(odkvmctl::time::Duration::from_millis(20));
        }
        app.page = Page::Screens;
        let mut time = 0.0;
        let mut run = |app: &mut App, events: Vec<egui::Event>| {
            time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 1300.0))),
                time: Some(time),
                events,
                ..Default::default()
            };
            app.logic(&ctx, &mut frame);
            ctx.run_ui(input, |ui| app.ui(ui, &mut frame)).textures_delta.clear();
        };
        for _ in 0..4 {
            run(&mut app, vec![]);
        }
        let start = app.screens.drawn(1).expect("PC2's screen is drawn").0.center();
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        run(&mut app, vec![egui::Event::PointerMoved(start), button(start, true)]);
        for k in 1..=10 {
            run(&mut app, vec![egui::Event::PointerMoved(start + egui::vec2(15.0 * k as f32, 0.0))]);
        }
        // Painted where the pointer is, not a frame behind: 150 points right of where it was grabbed.
        let (r, sc) = app.screens.drawn(1).unwrap();
        assert!((r.center().x - (start.x + 150.0)).abs() < 1.0 && sc.at[1] == 0, "dragged to {r:?}, {:?}", sc.at);
        run(&mut app, vec![button(start + egui::vec2(150.0, 0.0), false)]);
        let dropped = app.screens.drawn(1).unwrap().1.at;
        assert_eq!(dropped, sc.at, "dropped where it was dragged to");
        // Not applied: shown where it was dropped, while the KVM keeps it where it was (through refreshes).
        let until = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_millis(1500);
        while odkvmctl::time::Instant::now() < until {
            run(&mut app, vec![]);
            assert_eq!(app.screens.drawn(1).unwrap().1.at, dropped, "snapped back");
            std::thread::sleep(odkvmctl::time::Duration::from_millis(20));
        }
        assert_eq!(kvm_at(&shared), Some([1920, 0]), "sent before Apply");
        assert!(app.screens.has_draft());
        // Applied: every frame still shows it there, the KVM gets it, and the draft goes after its grace.
        let hop = shared.lock().unwrap().snap.as_ref().map(|s| s.hop()).unwrap();
        app.apply(&hop);
        let until = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_millis(3500);
        while odkvmctl::time::Instant::now() < until {
            run(&mut app, vec![]);
            assert_eq!(app.screens.drawn(1).unwrap().1.at, dropped, "snapped back after Apply");
            std::thread::sleep(odkvmctl::time::Duration::from_millis(20));
        }
        assert_eq!(kvm_at(&shared), Some(dropped));
        assert!(!app.screens.has_draft(), "the draft stayed after the KVM had it");
    }

    /// Turning a software lock off asks first; turning it back on waits for the key, which the simulator presses after
    /// 2.5 s.
    #[test]
    fn a_software_lock_asks_first_and_comes_back_with_the_key() {
        let (ctx, mut app, shared) = simulated();
        let mut frame = eframe::Frame::_new_kittest();
        let mut frames = |app: &mut App| {
            for _ in 0..3 {
                app.logic(&ctx, &mut frame);
                ctx.run_ui(egui::RawInput::default(), |ui| app.ui(ui, &mut frame)).textures_delta.clear();
            }
        };
        let switching = |shared: &Mutex<Shared>| {
            shared.lock().unwrap().snap.as_ref().map(|s| s.status.flags & status_flags::SW_SWITCH_ALLOWED != 0)
        };
        let wait_for = |want: bool| {
            let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(8);
            while switching(&shared) != Some(want) {
                assert!(odkvmctl::time::Instant::now() < deadline, "switching from software never became {want}");
                std::thread::sleep(odkvmctl::time::Duration::from_millis(50));
            }
        };
        app.page = Page::Settings;
        app.confirm_lock = Some(ConfigValue::SwSwitchAllowed(false));
        frames(&mut app);
        assert!(app.confirm_lock.is_some(), "the question stays until answered");
        app.confirm_lock = None;
        app.set(ConfigValue::SwSwitchAllowed(false));
        wait_for(false);
        app.unlock_wait = Some((odkvmctl::time::Instant::now(), status_flags::SW_SWITCH_ALLOWED));
        app.send(UiCmd::Config(ConfigValue::SwSwitchAllowed(true)));
        frames(&mut app);
        wait_for(true);
        frames(&mut app);
        assert_eq!(app.unlock_wait, None);
        assert_eq!(shared.lock().unwrap().error, None, "waiting for the key isn't an error");
    }

    /// Learn on the Keyboard page with the simulator: nothing is learned until keys are pressed in the window; Ctrl+Alt+K
    /// pressed there plays the simulated keyboard and goes into the field, where Apply would set it.
    #[test]
    fn a_hotkey_is_learned_into_its_field() {
        let (ctx, mut app, _shared) = simulated();
        let mut frame = eframe::Frame::_new_kittest();
        app.page = Page::Keyboard;
        let mut frame_with = |app: &mut App, events: Vec<egui::Event>| {
            app.logic(&ctx, &mut frame);
            let input = egui::RawInput { events, ..Default::default() };
            ctx.run_ui(input, |ui| app.ui(ui, &mut frame)).textures_delta.clear();
        };
        // An entry with nothing set yet: its field is empty.
        let pc1 = kvm_proto::ctrl::HotkeyAction::SelectHost(kvm_proto::ctrl::Host::Pc1);
        app.set(ConfigValue::Hotkey(1, kvm_proto::ctrl::HotkeyBinding::new(pc1, kvm_proto::ctrl::Hotkey::NONE)));
        frame_with(&mut app, Vec::new());
        assert_eq!(app.hotkeys[1], "");
        app.learn(1);
        // Untouched, it learns nothing.
        for _ in 0..30 {
            frame_with(&mut app, Vec::new());
            std::thread::sleep(odkvmctl::time::Duration::from_millis(50));
        }
        assert!(app.learning.is_some() && app.learn_note.is_none(), "learned without a key pressed");
        let ctrl_alt = egui::Modifiers { ctrl: true, alt: true, command: true, ..Default::default() };
        let k = |pressed| egui::Event::Key {
            key: egui::Key::K,
            physical_key: Some(egui::Key::K),
            pressed,
            repeat: false,
            modifiers: ctrl_alt,
        };
        frame_with(&mut app, vec![egui::Event::ModifiersChanged(ctrl_alt)]);
        frame_with(&mut app, vec![k(true)]);
        frame_with(&mut app, vec![k(false)]);
        frame_with(&mut app, vec![egui::Event::ModifiersChanged(egui::Modifiers::NONE)]);
        let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(5);
        while app.learning.is_some() {
            assert!(odkvmctl::time::Instant::now() < deadline, "nothing learned");
            frame_with(&mut app, Vec::new());
            std::thread::sleep(odkvmctl::time::Duration::from_millis(50));
        }
        assert_eq!(app.hotkeys[1], "ctrl+alt+k");
        assert_eq!(app.learn_note, Some((1, Ok("Learned from the keyboard. Apply uses it.".into()))));
    }

    /// The Firmware page reads the diagnostics while it is shown, and reads them again after `DIAG_EVERY`.
    #[test]
    fn the_firmware_page_reads_the_diagnostics() {
        let (ctx, mut app, shared) = simulated();
        let mut frame = eframe::Frame::_new_kittest();
        app.page = Page::Firmware;
        let diag_at = |shared: &Mutex<Shared>| shared.lock().unwrap().diag.as_ref().map(|d| d.0);
        let mut first = None;
        let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(8);
        loop {
            app.logic(&ctx, &mut frame);
            ctx.run_ui(egui::RawInput::default(), |ui| app.ui(ui, &mut frame)).textures_delta.clear();
            match (first, diag_at(&shared)) {
                (None, Some(t)) => first = Some(t),
                (Some(a), Some(b)) if b > a => break,
                _ => {}
            }
            assert!(odkvmctl::time::Instant::now() < deadline, "the diagnostics were not read twice");
            std::thread::sleep(odkvmctl::time::Duration::from_millis(50));
        }
        let sh = shared.lock().unwrap();
        let items = sh.diag.as_ref().unwrap().1.as_ref().unwrap();
        assert!(items.iter().any(|i| i.id == kvm_proto::ctrl::diag::id::CLK_USB));
    }

    #[test]
    fn a_new_window_gets_the_logo_again() {
        // Closing the window and opening it again (Linux, the tray's Open) gives the same App a new context.
        let (_, mut app, _shared) = simulated();
        for ctx in [egui::Context::default(), egui::Context::default()] {
            let (icon, word, _) = app.logo(&ctx);
            let textures = ctx.tex_manager();
            let textures = textures.read();
            assert_eq!(textures.meta(icon).map(|m| m.name.as_str()), Some("logo-icon"));
            assert_eq!(textures.meta(word).map(|m| m.name.as_str()), Some("logo-wordmark"));
        }
    }

    /// Renders every page in both themes to `<theme>-<page>.ppm` in `$OPENDYN_SHOTS` (default: a temp directory), with
    /// a small software rasteriser, to look at the layout without a display:
    /// `OPENDYN_SHOTS=/some/dir cargo test -p odkvmctl --bin opendyn-kvm -- --ignored screenshots`.
    #[test]
    #[ignore = "writes images; run by hand"]
    fn screenshots() {
        let dir = std::env::var_os("OPENDYN_SHOTS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("opendyn-kvm-shots"));
        std::fs::create_dir_all(&dir).unwrap();
        // OPENDYN_LANG=de (fr, nb): the pages in that language.
        odkvmctl::i18n::init(std::env::var("OPENDYN_LANG").ok().as_deref().or(Some("en")));
        let (ctx, mut app, shared) = simulated();
        let (w, h) = (900, 680);
        // The whole Diagnostics card, at the foot of the Firmware page.
        let tall = 1700;
        let mut canvas = Canvas::new(w, h);
        let mut frame = eframe::Frame::_new_kittest();
        let mut time = 0.0;
        let mut shot = |app: &mut App, name: String, h: usize| {
            canvas.resize(w, h);
            let mut out = None;
            // Enough frames for layout passes and animations to settle.
            for _ in 0..6 {
                time += 1.0;
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32))),
                    time: Some(time),
                    ..Default::default()
                };
                app.logic(&ctx, &mut frame);
                let mut o = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
                canvas.textures(&o.textures_delta);
                o.textures_delta.clear();
                out = Some(o);
            }
            let out = out.unwrap();
            let ppp = out.pixels_per_point;
            canvas.clear();
            for p in ctx.tessellate(out.shapes, ppp) {
                if let egui::epaint::Primitive::Mesh(m) = &p.primitive {
                    canvas.mesh(p.clip_rect, m, ppp);
                }
            }
            canvas.save(&dir.join(name.to_lowercase().replace(' ', "-")));
        };
        for theme in [local::Theme::Dark, local::Theme::Light] {
            app.local.theme = theme;
            let theme_name = if theme == local::Theme::Dark { "dark" } else { "light" };
            for page in Page::ALL {
                app.page = page;
                shot(&mut app, format!("{theme_name}-{page:?}.ppm"), h);
            }
            // The smallest window's height: the sidebar's pages scroll above the quick controls.
            app.page = Page::Overview;
            shot(&mut app, format!("{theme_name}-overview-low.ppm"), 480);
            // Screen hop's whole page (OPENDYN_SIM_HOP=1 sets it up), with a screen selected for its editor.
            app.page = Page::Screens;
            app.screens.select(Some(1));
            shot(&mut app, format!("{theme_name}-screens-full.ppm"), 1300);
            app.screens.select(None);
            // The Ports page down to the Aux 2 port (OPENDYN_SIM_BT=dongle: the wireless module on it).
            app.page = Page::Ports;
            shot(&mut app, format!("{theme_name}-ports-full.ppm"), 1300);
            // The Audio page down to the microphone (OPENDYN_SIM_BT=sound: a sound card that has one).
            app.set(ConfigValue::MicRoute(kvm_proto::ctrl::MicRoute::Every));
            std::thread::sleep(std::time::Duration::from_millis(1500));
            app.page = Page::Sound;
            shot(&mut app, format!("{theme_name}-sound-full.ppm"), 1300);
            // The Settings page down to the backup card.
            app.page = Page::Settings;
            shot(&mut app, format!("{theme_name}-settings-full.ppm"), 1300);
            // The mapping editor, each picture whole, a control selected (OPENDYN_SIM_PAD=1: a gamepad on Aux 2).
            app.page = Page::Keymaps;
            for (kind, name, sel) in [
                (keymaps::Kind::Keyboard, "keyboard", Some(0x39)),
                (keymaps::Kind::Mouse, "mouse", Some(kvm_map::pos::MOUSE + 3)),
                (keymaps::Kind::Gamepad, "gamepad", Some(kvm_map::pos::PAD)),
            ] {
                app.keymaps.show(kind, sel);
                shot(&mut app, format!("{theme_name}-keymaps-{name}.ppm"), 1500);
            }
            // Learning: the banner with its countdown, what is held, how to stop.
            app.keymaps.learning(true);
            app.keymaps.show(keymaps::Kind::Keyboard, Some(0x0F));
            shot(&mut app, format!("{theme_name}-keymaps-learning.ppm"), 1500);
            app.keymaps.learning(false);
            // A German PC's keyboard: ISO, its legends.
            app.set(ConfigValue::HostLayout(kvm_proto::ctrl::Host::Pc1, kvm_hid::layouts::Layout::De as u8));
            std::thread::sleep(std::time::Duration::from_millis(1500));
            app.keymaps.show(keymaps::Kind::Keyboard, Some(0x1C));
            shot(&mut app, format!("{theme_name}-keymaps-keyboard-de.ppm"), 1500);
            app.set(ConfigValue::HostLayout(kvm_proto::ctrl::Host::Pc1, 0));
            app.keymaps.show(keymaps::Kind::Keyboard, None);
            // The other sections, with a combo and a tap dance set; the monitor on the mouse, which the simulator moves.
            let combo = [0x00, 0x74, 0x01, 0x74, 0, 0, 0, 0, 0x29, 0].to_vec();
            app.send(UiCmd::SetEntry(kvm_map::keymap::Dynamic::Combo, 0, combo));
            let dance = [0x04, 0, 0xD2, 0, 0, 0, 0, 0, 0, 0].to_vec();
            app.send(UiCmd::SetEntry(kvm_map::keymap::Dynamic::TapDance, 0, dance));
            app.send(UiCmd::Monitor(kvm_proto::ctrl::Device::Mouse, true));
            for (sec, name) in [
                (keymaps::Section::Macros, "macros"),
                (keymaps::Section::Dances, "dances"),
                (keymaps::Section::Combos, "combos"),
                (keymaps::Section::Overrides, "overrides"),
                (keymaps::Section::Repeats, "repeats"),
                (keymaps::Section::Settings, "settings"),
                (keymaps::Section::Monitor, "monitor"),
                (keymaps::Section::Hosts, "hosts"),
            ] {
                app.keymaps.section(sec, Some(kvm_proto::ctrl::Device::Mouse));
                shot(&mut app, format!("{theme_name}-keymaps-{name}.ppm"), 1300);
                std::thread::sleep(std::time::Duration::from_millis(600));
                shot(&mut app, format!("{theme_name}-keymaps-{name}.ppm"), 1300);
            }
            app.keymaps.section(keymaps::Section::Layers, None);
            // The "are you sure" before a software lock.
            app.page = Page::Settings;
            app.confirm_lock = Some(ConfigValue::SwConfigAllowed(false));
            shot(&mut app, format!("{theme_name}-settings-lock.ppm"), h);
            app.confirm_lock = None;
            // Learning a hotkey: the countdown, then one learned with a warning.
            app.page = Page::Keyboard;
            let pc1 = kvm_proto::ctrl::HotkeyAction::SelectHost(kvm_proto::ctrl::Host::Pc1);
            let entry = kvm_proto::ctrl::HotkeyBinding::new(pc1, kvm_proto::ctrl::Hotkey::NONE);
            app.set(ConfigValue::Hotkey(1, entry));
            app.learning = Some((1, odkvmctl::time::Instant::now()));
            shot(&mut app, format!("{theme_name}-keyboard-learning.ppm"), h);
            app.learning = None;
            app.hotkeys[1] = "f5".into();
            let warning = odkvmctl::names::hotkey_warning(&kvm_proto::ctrl::Hotkey::combo(0, 0x3E), &[]).unwrap();
            app.learn_note = Some((1, Err(format!("{warning} Apply uses it anyway."))));
            shot(&mut app, format!("{theme_name}-keyboard-learned.ppm"), h);
            app.learn_note = None;
            app.hotkeys[1] = String::new();
            app.set(ConfigValue::Hotkey(1, kvm_proto::ctrl::HotkeyBinding::NONE));
            // With the Bluetooth module (OPENDYN_SIM_BT=1): a host with the input, then a host pairing that waits for
            // its passkey (the banner on the Overview, the Bluetooth page).
            let has_bt = shared.lock().unwrap().snap.as_ref().is_some_and(|s| s.has_bluetooth());
            if has_bt {
                let wait = |what: &str, f: &dyn Fn(&Snapshot) -> bool| {
                    let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(8);
                    while !shared.lock().unwrap().snap.as_ref().is_some_and(f) {
                        assert!(odkvmctl::time::Instant::now() < deadline, "the simulator never got to: {what}");
                        std::thread::sleep(odkvmctl::time::Duration::from_millis(50));
                    }
                };
                app.page = Page::Overview;
                app.switch_to(Target::Bt1);
                std::thread::sleep(odkvmctl::time::Duration::from_millis(1200));
                wait("the tablet active", &|s| s.status.bt_active == 1);
                shot(&mut app, format!("{theme_name}-overview-bt-active.ppm"), h);
                app.switch_to(Target::Pc1);
                wait("PC1 active", &|s| s.status.bt_active == 0);
                app.send(UiCmd::BtPair(true));
                wait("a passkey request", &|s| s.status.bt_passkey != 0);
                shot(&mut app, format!("{theme_name}-overview-bt-passkey.ppm"), h);
                app.page = Page::Bluetooth;
                shot(&mut app, format!("{theme_name}-bluetooth-pairing.ppm"), h);
                app.send(UiCmd::BtPair(false));
                wait("pairing closed", &|s| s.status.bt_pairing == 0);
                // Looking for devices: two found; then pairing the keyboard among them, which asks for its passkey.
                app.send(UiCmd::BtScan(true));
                wait("two devices found", &|s| s.status.bt_scan > 0 && s.found.len() >= 2);
                shot(&mut app, format!("{theme_name}-bluetooth-devices.ppm"), 1450);
                let keyboard = shared.lock().unwrap().snap.as_ref().and_then(|s| {
                    s.found.iter().find(|f| f.appearance == kvm_proto::link::bt::appearance::KEYBOARD).map(|f| f.addr)
                });
                app.send(UiCmd::BtPairDevice(keyboard.expect("a keyboard found")));
                wait("the passkey to type", &|s| s.status.bt_device_passkey.is_some());
                shot(&mut app, format!("{theme_name}-bluetooth-device-passkey.ppm"), 1100);
                wait("the keyboard paired", &|s| s.status.bt_device_pairing == kvm_proto::ctrl::DevicePairing::Paired);
                // In the first free slot: behind a host's sound connection with OPENDYN_SIM_BT=sound.
                let last = 7 - shared.lock().unwrap().snap.as_ref().unwrap().status.bt_devices_bonded.leading_zeros();
                app.send(UiCmd::BtForgetDevice(last as u8 + 1));
                wait("the keyboard forgotten", &|s| s.status.bt_devices_bonded & (1 << last) == 0);
            }
            // The diagnostics, scrolled into view, healthy and then with a warning and a fault.
            app.page = Page::Firmware;
            let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(5);
            while shared.lock().unwrap().diag.is_none() {
                assert!(odkvmctl::time::Instant::now() < deadline, "no diagnostics");
                shot(&mut app, format!("{theme_name}-firmware.ppm"), h);
            }
            shot(&mut app, format!("{theme_name}-firmware-diagnostics.ppm"), tall);
            {
                use kvm_proto::ctrl::diag::{Grade, id};
                let mut sh = shared.lock().unwrap();
                if let Some((_, Ok(items))) = sh.diag.as_mut() {
                    for i in items.iter_mut() {
                        match i.id {
                            id::PC2_SPEED => (i.grade, i.value) = (Grade::Warn, kvm_proto::ctrl::Speed::Full as i32),
                            id::HUB0_SPEED => (i.grade, i.value) = (Grade::Bad, kvm_proto::ctrl::Speed::Low as i32),
                            _ => {}
                        }
                    }
                }
            }
            app.diag_asked = Some(odkvmctl::time::Instant::now());
            shot(&mut app, format!("{theme_name}-firmware-diagnostics-faults.ppm"), tall);
            // Boards in the boot ROM's bootloader, as the PWR/SERVICE port shows them (no release folder: the app's).
            for kind in ["kvm", "new", "other", "unknown"] {
                shared.lock().unwrap().boot = vec![odkvmctl::bootsel::simulated(kind).unwrap()];
                shot(&mut app, format!("{theme_name}-firmware-boot-{kind}.ppm"), 1100);
            }
            shared.lock().unwrap().boot.clear();
        }
        eprintln!("screenshots in {}", dir.display());
    }

    /// Just enough of a renderer for egui's meshes: nearest-texel sampling, premultiplied alpha blending.
    struct Canvas {
        w: usize,
        h: usize,
        px: Vec<[f32; 4]>,
        textures: std::collections::HashMap<egui::TextureId, (usize, usize, Vec<egui::Color32>)>,
    }

    impl Canvas {
        fn new(w: usize, h: usize) -> Canvas {
            Canvas { w, h, px: vec![[0.0, 0.0, 0.0, 1.0]; w * h], textures: Default::default() }
        }

        fn clear(&mut self) {
            self.px.fill([0.0, 0.0, 0.0, 1.0]);
        }

        /// A new size; the textures stay.
        fn resize(&mut self, w: usize, h: usize) {
            (self.w, self.h) = (w, h);
            self.px = vec![[0.0, 0.0, 0.0, 1.0]; w * h];
        }

        fn textures(&mut self, delta: &egui::TexturesDelta) {
            for (id, deltas) in &delta.set {
                for d in deltas {
                    let egui::ImageData::Color(img) = &d.image;
                    let [iw, ih] = img.size;
                    match d.pos {
                        None => {
                            self.textures.insert(*id, (iw, ih, img.pixels.clone()));
                        }
                        Some([x0, y0]) => {
                            let (tw, _, t) = self.textures.get_mut(id).expect("patch of an unknown texture");
                            for y in 0..ih {
                                for x in 0..iw {
                                    t[(y0 + y) * *tw + x0 + x] = img.pixels[y * iw + x];
                                }
                            }
                        }
                    }
                }
            }
            for id in &delta.free {
                self.textures.remove(id);
            }
        }

        fn mesh(&mut self, clip: egui::Rect, mesh: &egui::Mesh, ppp: f32) {
            let Some((tw, th, tex)) = self.textures.get(&mesh.texture_id) else { return };
            let (cx0, cy0) = ((clip.min.x * ppp).max(0.0) as usize, (clip.min.y * ppp).max(0.0) as usize);
            let (cx1, cy1) =
                (((clip.max.x * ppp).ceil() as usize).min(self.w), ((clip.max.y * ppp).ceil() as usize).min(self.h));
            let edge =
                |a: egui::Pos2, b: egui::Pos2, c: egui::Pos2| (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            let rgba = |c: egui::Color32| c.to_array().map(|v| f32::from(v) / 255.0);
            for tri in mesh.indices.as_chunks::<3>().0 {
                let v = [0, 1, 2].map(|k| &mesh.vertices[tri[k] as usize]);
                let p = v.map(|v| egui::pos2(v.pos.x * ppp, v.pos.y * ppp));
                let area = edge(p[0], p[1], p[2]);
                if area.abs() < 1e-6 {
                    continue;
                }
                let x0 = (p.iter().map(|p| p.x).fold(f32::MAX, f32::min).floor().max(0.0) as usize).max(cx0);
                let y0 = (p.iter().map(|p| p.y).fold(f32::MAX, f32::min).floor().max(0.0) as usize).max(cy0);
                let x1 = (p.iter().map(|p| p.x).fold(f32::MIN, f32::max).ceil().max(0.0) as usize).min(cx1);
                let y1 = (p.iter().map(|p| p.y).fold(f32::MIN, f32::max).ceil().max(0.0) as usize).min(cy1);
                let col = v.map(|v| rgba(v.color));
                for y in y0..y1 {
                    for x in x0..x1 {
                        let c = egui::pos2(x as f32 + 0.5, y as f32 + 0.5);
                        let b0 = edge(p[1], p[2], c) / area;
                        let b1 = edge(p[2], p[0], c) / area;
                        let b2 = 1.0 - b0 - b1;
                        if b0 < 0.0 || b1 < 0.0 || b2 < 0.0 {
                            continue;
                        }
                        let u = v[0].uv.x * b0 + v[1].uv.x * b1 + v[2].uv.x * b2;
                        let t = v[0].uv.y * b0 + v[1].uv.y * b1 + v[2].uv.y * b2;
                        let tx = ((u * *tw as f32) as usize).min(tw - 1);
                        let ty = ((t * *th as f32) as usize).min(th - 1);
                        let texel = rgba(tex[ty * tw + tx]);
                        let src: [f32; 4] =
                            std::array::from_fn(|k| (col[0][k] * b0 + col[1][k] * b1 + col[2][k] * b2) * texel[k]);
                        let dst = &mut self.px[y * self.w + x];
                        for k in 0..4 {
                            dst[k] = src[k] + dst[k] * (1.0 - src[3]);
                        }
                    }
                }
            }
        }

        fn save(&self, path: &std::path::Path) {
            let mut data = format!("P6\n{} {}\n255\n", self.w, self.h).into_bytes();
            for p in &self.px {
                data.extend(p[..3].iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8));
            }
            std::fs::write(path, data).unwrap();
        }
    }
    /// The restore window with a backup picked: the list, what restoring it changes and the buttons, rendered to an image.
    #[test]
    #[ignore = "writes images; run by hand"]
    fn restore_section_shot() {
        let dir = std::env::temp_dir().join(format!("opendyn-kvm-test-shot-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &dir) };
        odkvmctl::i18n::init(Some("en"));
        let backup_path = {
            let mut c = odkvmctl::Client::new(Box::new(odkvmctl::sim::SimTransport::new()));
            let mut env =
                odkvmctl::mirror::capture(&mut c, odkvmctl::mirror::Source::Cli, odkvmctl::mirror::Reason::Manual)
                    .unwrap();
            let path = odkvmctl::mirror::save_backup(&env, None).unwrap();
            // Older copies of every kind, one from another KVM, and a damaged one.
            let folder = odkvmctl::mirror::backups_dir().unwrap();
            let now = odkvmctl::mirror::now_secs();
            for (prefix, ago) in
                [("before-flash", 3 * 3600), ("before-restore", 26 * 3600), ("before-flash", 4 * 86_400)]
            {
                let name = format!("{prefix}-{}.json", odkvmctl::mirror::timestamp(now - ago));
                odkvmctl::mirror::save_to(&folder.join(name), &env).unwrap();
            }
            env.kvm.serial = "1234ABCD".into();
            let name = format!("kvm-settings-{}.json", odkvmctl::mirror::timestamp(now - 9 * 86_400));
            odkvmctl::mirror::save_to(&folder.join(name), &env).unwrap();
            let name = format!("kvm-settings-{}.json", odkvmctl::mirror::timestamp(now - 20 * 86_400));
            std::fs::write(folder.join(name), b"damaged").unwrap();
            path
        };
        // The one from another KVM: its row says "9 days ago".
        let name = fl!("backup-age-days", count = 9);
        assert!(backup_path.exists());
        let (ctx, mut app, shared) = simulated();
        app.page = Page::Settings;
        app.backup_window = true;
        app.send(UiCmd::Config(ConfigValue::LedBrightness(200)));
        ctx.enable_accesskit();
        let mut frame = eframe::Frame::_new_kittest();
        let mut time = 0.0;
        let (w, h) = (1100, 760);
        let mut canvas = Canvas::new(w, h);
        let mut run = |app: &mut App, events: Vec<egui::Event>| {
            time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w as f32, h as f32))),
                time: Some(time),
                events,
                ..Default::default()
            };
            app.logic(&ctx, &mut frame);
            ctx.run_ui(input, |ui| app.ui(ui, &mut frame))
        };
        let at = {
            (0..5)
                .find_map(|_| {
                    let mut o = run(&mut app, vec![]);
                    canvas.textures(&o.textures_delta);
                    o.textures_delta.clear();
                    row_at(&o, &name)
                })
                .expect("no backup row")
        };
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let mut o = run(&mut app, vec![egui::Event::PointerMoved(at), button(true)]);
        canvas.textures(&o.textures_delta);
        o.textures_delta.clear();
        let mut o = run(&mut app, vec![button(false)]);
        canvas.textures(&o.textures_delta);
        o.textures_delta.clear();
        let deadline = odkvmctl::time::Instant::now() + odkvmctl::time::Duration::from_secs(10);
        loop {
            if shared.lock().unwrap().mirror_info.as_ref().is_some_and(|r| r.is_ok()) {
                break;
            }
            assert!(
                odkvmctl::time::Instant::now() < deadline,
                "the worker never answered: {:?}",
                shared.lock().unwrap().mirror_info
            );
            std::thread::sleep(odkvmctl::time::Duration::from_millis(20));
        }
        // Settle the layout, then paint the last frame.
        let mut out = None;
        for _ in 0..6 {
            let mut o = run(&mut app, vec![]);
            canvas.textures(&o.textures_delta);
            o.textures_delta.clear();
            out = Some(o);
        }
        let out = out.unwrap();
        let ppp = out.pixels_per_point;
        canvas.clear();
        for p in ctx.tessellate(out.shapes, ppp) {
            if let egui::epaint::Primitive::Mesh(m) = &p.primitive {
                canvas.mesh(p.clip_rect, m, ppp);
            }
        }
        let shots = std::env::var_os("OPENDYN_SHOTS")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("opendyn-kvm-shots"));
        std::fs::create_dir_all(&shots).unwrap();
        canvas.save(&shots.join("restore-window.ppm"));
        unsafe { std::env::remove_var("XDG_CONFIG_HOME") };
        let _ = std::fs::remove_dir_all(&dir);
    }
}
