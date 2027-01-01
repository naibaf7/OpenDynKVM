//! The Audio page: the USB sound card (DAC) on a front port that every PC plays to, the mix, and which PCs hear the
//! card's microphone. On the ESP32-S31 port also a Bluetooth headset, which gets the same mix, and a phone or the
//! Bluetooth hosts, which play into it. Shown while there is such a device, or while the PCs have the KVM's sound card
//! or microphone.

use eframe::egui::{self, Color32, Ui};
use kvm_proto::ctrl::{
    ConfigValue, Host, MicRoute, Pc, SoundInfo, SoundQuality, SoundState, SoundVolume, wireless_sound as bt,
};
use odkvmctl::client::Snapshot;
use odkvmctl::{fl, names};

use crate::look::{BAD, GOOD, WARN, card, chip, note};
use crate::worker::UiCmd;
use crate::{App, config, optimistic};

const TEST_SECONDS: u8 = 5;

fn offered(s: &Snapshot) -> bool {
    config(s, |v| if let ConfigValue::SoundCard(b) = v { Some(*b) } else { None }).unwrap_or(false)
}

pub(crate) fn shown(s: &Snapshot) -> bool {
    s.sound.port.is_some()
        || s.sound.wireless != 0
        || !s.sound_hosts().is_empty()
        || offered(s)
        || route(s) != MicRoute::Off
}

fn route(s: &Snapshot) -> MicRoute {
    config(s, |v| if let ConfigValue::MicRoute(r) = v { Some(*r) } else { None }).unwrap_or(MicRoute::Off)
}

fn route_name(r: MicRoute) -> String {
    match r {
        MicRoute::Off => fl!("sound-mic-off"),
        MicRoute::Every => fl!("sound-mic-every"),
        MicRoute::Active => fl!("sound-mic-active"),
        MicRoute::Pc1 => "PC1".into(),
        MicRoute::Pc2 => "PC2".into(),
        MicRoute::Pc3 => "PC3".into(),
        MicRoute::Pc4 => "PC4".into(),
    }
}

fn quality_name(q: SoundQuality) -> String {
    match q {
        SoundQuality::Auto => fl!("sound-quality-auto"),
        SoundQuality::Bits16 => fl!("sound-quality-16"),
        SoundQuality::Bits24 => fl!("sound-quality-24"),
    }
}

/// The routes there are for the PCs the KVM has, every PC first.
fn routes(s: &Snapshot) -> impl Iterator<Item = MicRoute> {
    let missing =
        |r: MicRoute| Pc::PANEL.into_iter().any(|pc| !s.has_pc(pc) && r.listeners(None) == 1 << Host::pc(pc).index());
    let others = MicRoute::ALL.iter().copied().filter(|r| *r != MicRoute::Every);
    core::iter::once(MicRoute::Every).chain(others).filter(move |r| !missing(*r))
}

fn listener_name(s: &Snapshot, h: Host) -> String {
    let host = h.bt_slot().and_then(|n| s.bt.iter().find(|b| b.slot == n));
    host.map_or_else(|| names::host_name(h).to_uppercase(), |b| b.name.clone())
}

fn state(s: &SoundInfo) -> (String, Color32) {
    let port = s.port.map(names::port_title).unwrap_or_default();
    match s.state {
        SoundState::NoCard => (fl!("cli-sound-none"), WARN),
        SoundState::Starting => (fl!("cli-sound-starting", port = port), WARN),
        SoundState::Playing => (fl!("cli-sound-playing", port = port), GOOD),
        SoundState::Failed => (fl!("cli-sound-failed", port = port), BAD),
        SoundState::NoRoom => (fl!("cli-sound-no-room", port = port), BAD),
        SoundState::Class2 => (fl!("cli-sound-class2", port = port), BAD),
        SoundState::Format => (fl!("cli-sound-format", port = port), BAD),
    }
}

impl App {
    pub(crate) fn sound(&mut self, ui: &mut Ui, s: &Snapshot) {
        card(ui, &fl!("sound-output"), |ui| {
            let has = |bit| s.sound.wireless & bit != 0;
            // With a headset there needn't be a card.
            if s.sound.state != SoundState::NoCard || !has(bt::HEADSET) {
                let (text, color) = state(&s.sound);
                chip(ui, &text, color);
            }
            if let Some(text) = names::headset(s.sound.wireless) {
                chip(ui, &text, GOOD);
            }
            if let Some(text) = names::sound_format(&s.sound) {
                note(ui, text);
            }
            note(ui, fl!("sound-output-note"));
            if has(bt::HEADSET_TALKS) {
                note(ui, fl!("sound-headset-talks-note"));
            }
            if matches!(s.sound.state, SoundState::Starting | SoundState::Playing) || has(bt::HEADSET) {
                ui.horizontal(|ui| {
                    if ui.button(fl!("sound-test")).clicked() {
                        self.send(UiCmd::SoundTest(TEST_SECONDS));
                    }
                });
            }
        });
        ui.add_space(8.0);
        let locked = Self::locked_note(ui, s);
        ui.add_enabled_ui(!locked, |ui| {
            card(ui, &fl!("sound-pcs"), |ui| {
                let mut on = offered(s);
                if ui.checkbox(&mut on, fl!("sound-card")).changed() {
                    self.set(ConfigValue::SoundCard(on));
                }
                note(ui, fl!("sound-card-note"));
                if s.has_host_sound() {
                    note(ui, fl!("sound-card-hosts-note"));
                }
            });
            ui.add_space(8.0);
            card(ui, &fl!("sound-mix"), |ui| {
                egui::Grid::new("sound-mix").num_columns(4).spacing([12.0, 8.0]).show(ui, |ui| {
                    let master = config(s, |v| if let ConfigValue::SoundMaster(m) = v { Some(*m) } else { None });
                    self.volume(ui, &fl!("sound-master"), master, ConfigValue::SoundMaster, None);
                    for pc in Pc::PANEL.into_iter().filter(|pc| s.has_pc(*pc)) {
                        let i = pc.index() as u8;
                        let v = config(s, |v| match v {
                            ConfigValue::SoundVolume(n, v) if *n == i => Some(*v),
                            _ => None,
                        });
                        let playing = s.sound.playing & (1 << i) != 0;
                        let name = pc.name().to_uppercase();
                        self.volume(ui, &name, v, |v| ConfigValue::SoundVolume(i, v), Some(playing));
                    }
                    // One at a time of those, so they share a volume.
                    let hosts = s.sound_hosts();
                    if s.lone_phone() || !hosts.is_empty() {
                        let v = config(s, |v| if let ConfigValue::PhoneVolume(v) = v { Some(*v) } else { None });
                        let host_plays = hosts.iter().any(|h| h.plays());
                        let phone_plays = s.lone_phone() && s.sound.wireless & bt::PHONE_PLAYS != 0;
                        let mut names: Vec<String> = hosts.iter().map(|h| h.name.clone()).collect();
                        if s.lone_phone() && !host_plays {
                            if phone_plays {
                                names.clear();
                            }
                            names.push(fl!("sound-phone"));
                        }
                        let playing = host_plays || phone_plays;
                        self.volume(ui, &names.join(", "), v, ConfigValue::PhoneVolume, Some(playing));
                    }
                });
            });
            if s.sound.state != SoundState::NoCard {
                ui.add_space(8.0);
                self.quality(ui, s);
            }
            if s.sound.microphone || route(s) != MicRoute::Off {
                ui.add_space(8.0);
                self.microphone(ui, s);
            }
        });
    }

    /// The formats the sound card is used with.
    fn quality(&mut self, ui: &mut Ui, s: &Snapshot) {
        card(ui, &fl!("sound-quality"), |ui| {
            egui::Grid::new("sound-quality").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                let output = config(s, |v| if let ConfigValue::SoundQuality(q) = v { Some(*q) } else { None });
                self.quality_of(ui, &fl!("sound-quality-output"), output, ConfigValue::SoundQuality);
                let mic = config(s, |v| if let ConfigValue::MicQuality(q) = v { Some(*q) } else { None });
                self.quality_of(ui, &fl!("sound-mic"), mic, ConfigValue::MicQuality);
            });
            note(ui, fl!("sound-quality-note"));
        });
    }

    fn quality_of(
        &mut self,
        ui: &mut Ui,
        name: &str,
        now: Option<SoundQuality>,
        value: impl Fn(SoundQuality) -> ConfigValue,
    ) {
        let Some(now) = now else { return };
        ui.label(name);
        egui::ComboBox::from_id_salt(("sound-quality", name)).selected_text(quality_name(now)).show_ui(ui, |ui| {
            for q in SoundQuality::ALL.iter().copied() {
                if ui.selectable_label(q == now, quality_name(q)).clicked() && q != now {
                    self.set(value(q));
                }
            }
        });
        ui.end_row();
    }

    fn microphone(&mut self, ui: &mut Ui, s: &Snapshot) {
        card(ui, &fl!("sound-mic"), |ui| {
            let (text, color) = match (s.sound.microphone, s.sound.listener()) {
                (false, _) => (fl!("cli-sound-no-mic"), WARN),
                (true, None) if s.sound.listeners != 0 => (fl!("cli-sound-mic-every"), GOOD),
                (true, None) => (fl!("cli-sound-mic-nobody"), WARN),
                (true, Some(h)) => (fl!("cli-sound-mic", pc = listener_name(s, h)), GOOD),
            };
            chip(ui, &text, color);
            let now = route(s);
            egui::Grid::new("sound-mic").num_columns(4).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label(fl!("sound-mic-route"));
                egui::ComboBox::from_id_salt("sound-mic-route").selected_text(route_name(now)).show_ui(ui, |ui| {
                    for r in routes(s) {
                        if ui.selectable_label(r == now, route_name(r)).clicked() && r != now {
                            self.set(ConfigValue::MicRoute(r));
                        }
                    }
                });
                ui.end_row();
                let v = config(s, |v| if let ConfigValue::MicVolume(v) = v { Some(*v) } else { None });
                self.volume(ui, &fl!("sound-mic-volume"), v, ConfigValue::MicVolume, None);
            });
            note(ui, fl!("sound-mic-note"));
        });
    }

    /// One row of the mix. `playing`: a PC's, whose sound is playing or not.
    fn volume(
        &mut self,
        ui: &mut Ui,
        name: &str,
        now: Option<SoundVolume>,
        value: impl Fn(SoundVolume) -> ConfigValue,
        playing: Option<bool>,
    ) {
        let Some(mut v) = now else { return };
        ui.label(name);
        let r = ui.add(egui::Slider::new(&mut v.percent, 0..=100).suffix(" %"));
        if r.drag_stopped() || (r.changed() && !r.dragged()) {
            self.set(value(v));
        } else if r.changed() {
            optimistic(&self.shared, value(v));
        }
        if ui.checkbox(&mut v.muted, fl!("sound-mute")).changed() {
            self.set(value(v));
        }
        if playing == Some(true) {
            chip(ui, &fl!("sound-playing"), GOOD);
        }
        ui.end_row();
    }
}
