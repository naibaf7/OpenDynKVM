//! Persistent configuration (software.md §8.3) and its flash item (§4.8).
//!
//! Item ([`ITEM`] in [`crate::store`], which adds the CRC): a list of entries `key u16 | len u8 | value`; an entry
//! that doesn't parse keeps its default.
//!
//! The screen-hop arrangements are items of their own ([`ARRANGEMENT_ITEM`] + n, the same entries: the arrangement's
//! name and its screens), so that editing one writes only it, and switching profiles writes nothing.

use core::ops::RangeInclusive;

use kvm_proto::ctrl::{
    Accel, BT_HOSTS, BoxSetting, BtPointer, BtPolicy, ConfigValue, DEVICES, Device, ErrorCode, GamepadOut,
    HOP_CORNER_MAX, HOP_RESISTANCE_MAX, HOP_SPEED, HOSTS, Host, Hotkey, HotkeyAction, HotkeyBinding, KEYMAPS,
    KeyAction, MAX_ARRANGEMENTS, MAX_BOXES, MAX_HOTKEYS, MAX_PROFILES, MAX_SCREENS, Mapping, MicRoute, PCS, PORTS,
    PROFILE_NAME_MAX, Pc, Polling, Port, PortMode, ProfileName, Rgb, Routing, Screen, SoundQuality, SoundVolume, Units,
    VialMode, key,
};
use kvm_proto::wire::{Reader, Writer};

pub use crate::hop::Layout;

/// Store key of the config.
pub const ITEM: u16 = 0x0001;
/// Room for every key with margin (`item_roundtrip` keeps the item at its longest 24 bytes short of it), and the most
/// that still packs five config items into a 4 KB store sector ([`crate::store`]: (4096 − 16) / 5 − 8).
pub const ITEM_MAX: usize = 808;
/// Store key of the box settings ([`Config::boxes`]): an item of their own, as eight of them would not fit in
/// [`ITEM_MAX`].
pub const BOX_ITEM: u16 = 0x0003;
/// The box item at its longest: every slot in use (key, length, 16 bytes).
pub const BOX_ITEM_MAX: usize = MAX_BOXES * (3 + 16);
/// Store key of each host's settings ([`host_key`]: the PCs' colours, the keyboard layouts, how screen hop maps each
/// host): an item of their own since the board had four PCs, which made the config item too long.
pub const HOST_ITEM: u16 = 0x0004;
/// Room for the host item at its longest (`item_roundtrip` checks it).
pub const HOST_ITEM_MAX: usize = 192;
/// Store key of arrangement 0's item; arrangement n's is this + n.
pub const ARRANGEMENT_ITEM: u16 = 0x0010;
/// An arrangement's item at its longest: its name (key, length, then the name with its own length) and every screen
/// slot used (key, length, 15 bytes).
pub const ARRANGEMENT_ITEM_MAX: usize = (4 + PROFILE_NAME_MAX) + MAX_SCREENS * (3 + 15);
/// The longest value of an entry (a screen: 15 bytes).
const VALUE_MAX: usize = 22;
/// A press on the KVM's key released before this is a tap.
pub const TAP_MAX_MS: u16 = 600;
/// Long-press durations the config accepts: clear of a tap, short of a wait.
pub const LONG_PRESS_RANGE_MS: RangeInclusive<u16> = 800..=3000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Config {
    /// The hotkey list: what each entry does and its hotkey (unused entries have no action).
    pub hotkeys: [HotkeyBinding; MAX_HOTKEYS],
    pub double_tap_ms: u16,
    pub led_brightness: u8,
    /// Each PC's colour (`Pc::index`). PC3 and PC4 (boards from 0.21.0) share the left and the right PC LED with PC1 and
    /// PC2.
    pub pc_colors: [Rgb; PCS],
    /// The rear port the KVM prefers to run from (boards from 0.21.0); None: whichever the power mux picks.
    pub power_prefer: Option<Pc>,
    /// What the KVM does with each switch box it has seen, by UID (link-protocol.md §12); a free slot has no UID.
    pub boxes: [BoxSetting; MAX_BOXES],
    pub polling: Polling,
    pub power_cycle_on_switch: bool,
    pub sw_switch_allowed: bool,
    pub sw_config_allowed: bool,
    pub vial: VialMode,
    /// The virtual gamepad the PCs get (hid_mapping.md §6.1).
    pub gamepad: GamepadOut,
    /// Each host's keyboard layout (`Host::index`; `kvm_hid::layouts::Layout` as its number): macro text is typed
    /// through it.
    pub layouts: [u8; HOSTS],
    pub auto_select: bool,
    pub standby_wake: bool,
    pub standby_glow: bool,
    pub key_tap: KeyAction,
    pub key_long: KeyAction,
    pub long_press_ms: u16,
    /// The active profile, one of the first `profile_count`; its modes and routings are the ones in force.
    pub profile: u8,
    pub profile_count: u8,
    /// Power up in the profile last active; otherwise (the default) in profile 0, and choosing a profile writes nothing
    /// to flash. The KVM loses power only when both PCs are off (or it is unplugged), so starting over in the first
    /// profile is what one expects, and it saves a flash write per profile change.
    pub remember_profile: bool,
    pub profiles: [Profile; MAX_PROFILES],
    /// Names of the Bluetooth host slots 1–4 (empty: "BT n").
    pub bt_names: [ProfileName; BT_HOSTS],
    /// What the Bluetooth module does with each host slot while another target is active.
    pub bt_policies: [BtPolicy; BT_HOSTS],
    /// Each Bluetooth host slot may control the KVM over the module's control service (software.md §8.1).
    pub bt_control: [bool; BT_HOSTS],
    /// The KVM's mouse interface also has an absolute pointer (screen hop needs it).
    pub abs_pointer: bool,
    /// It is on a USB interface of its own (for Macs).
    pub abs_separate: bool,
    pub sound_card: bool,
    pub sound_master: SoundVolume,
    pub sound_volumes: [SoundVolume; PCS],
    pub mic_route: MicRoute,
    pub mic_volume: SoundVolume,
    pub phone_volume: SoundVolume,
    pub sound_quality: SoundQuality,
    pub mic_quality: SoundQuality,
    pub hop: HopConfig,
    /// The screen-hop arrangements; each profile uses one of them or none.
    pub arrangements: [Arrangement; MAX_ARRANGEMENTS],
}

/// A screen-hop arrangement: a name (empty: the hosts call it "Arrangement n") and its screens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Arrangement {
    pub name: ProfileName,
    pub screens: Layout,
}

impl Arrangement {
    pub const EMPTY: Arrangement = Arrangement { name: ProfileName::new(""), screens: [Screen::NONE; MAX_SCREENS] };
}

/// How screen hop moves the pointer (software.md §4.14); each profile turns it on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct HopConfig {
    pub accel: Accel,
    pub speed: i8,
    pub resistance: u16,
    pub corner: u16,
    /// How each host (`Host::index`) maps the absolute pointer onto its screens.
    pub mapping: [Mapping; HOSTS],
    /// What each host's desktop coordinates count.
    pub units: [Units; HOSTS],
    /// How screen hop moves each Bluetooth host's pointer.
    pub bt_pointer: [BtPointer; BT_HOSTS],
}

/// A set of modes and routings to switch between with the key, e.g. emulated for work and passthrough for games.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Profile {
    pub name: ProfileName,
    /// Each device's mode and routing ([`Device`] order: the front ports, then the Bluetooth device slots).
    pub modes: [PortMode; DEVICES],
    pub routes: [Routing; DEVICES],
    /// The arrangement screen hop moves the pointer across in this profile; None: screen hop is off.
    pub arrangement: Option<u8>,
    /// The keymap (`kvm_map`) the profile's normalized devices go through; None: none, the short path.
    pub keymap: Option<u8>,
    /// The keymap used instead while the input's host can't take the virtual gamepad; None: the profile's own.
    pub fallback: Option<u8>,
}

impl Profile {
    /// Every front port in `ports` (Aux 1 in Auto where `ports` is Passthrough, which it can't take), the Bluetooth
    /// devices in Auto, everything following the active target.
    const fn new(name: &str, ports: PortMode) -> Profile {
        let mut modes = [PortMode::Auto; DEVICES];
        let mut i = 0;
        while i < PORTS {
            let routed = match Port::from_index(i) {
                Some(p) => p.has_router(),
                None => false,
            };
            if routed || !ports.is_passthrough() {
                modes[i] = ports;
            }
            i += 1;
        }
        Profile {
            name: ProfileName::new(name),
            modes,
            routes: [Routing::Follow; DEVICES],
            arrangement: None,
            keymap: None,
            fallback: None,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A key of the host item ([`HOST_ITEM`]).
pub fn host_key(k: u16) -> bool {
    (key::COLOR_PC1..=key::COLOR_PC4).contains(&k)
        || Host::ALL.iter().any(|h| k == key::layout(*h) || k == key::hop_mapping(*h) || k == key::hop_units(*h))
}

impl Config {
    pub const DEFAULT: Config = Config {
        // One entry: double Scroll Lock toggles the PC.
        hotkeys: {
            let mut list = [HotkeyBinding::NONE; MAX_HOTKEYS];
            list[0] =
                HotkeyBinding::new(HotkeyAction::TogglePc, Hotkey::double_tap(kvm_hid::usage::key::SCROLL_LOCK, true));
            list
        },
        double_tap_ms: 300,
        // Dim: at full brightness the six LEDs can draw 0.22 A of a PC port's budget (analysis.md finding 6).
        led_brightness: 32,
        // Blue, orange, lime and turquoise (Pc::index order).
        pc_colors: [Rgb::new(0, 90, 255), Rgb::new(255, 110, 0), Rgb::new(150, 255, 0), Rgb::new(0, 255, 170)],
        power_prefer: None,
        boxes: [BoxSetting::free(); MAX_BOXES],
        polling: Polling::Us125,
        power_cycle_on_switch: false,
        sw_switch_allowed: true,
        sw_config_allowed: true,
        // Opt-in: the interface costs a mirror endpoint and changes the serial number.
        vial: VialMode::Off,
        gamepad: GamepadOut::Off,
        layouts: [0; HOSTS],
        // Standby (software.md §4.12): the keyboard follows the PC that is on, can wake a sleeping one, and the LEDs
        // go dark.
        auto_select: true,
        standby_wake: true,
        standby_glow: false,
        // A tap switches PCs, a long press goes from the emulated devices to passthrough and back.
        key_tap: KeyAction::NextTarget,
        key_long: KeyAction::NextProfile,
        long_press_ms: 1000,
        profile: 0,
        profile_count: 2,
        remember_profile: false,
        profiles: [
            Profile::new("work", PortMode::Auto),
            Profile::new("gaming", PortMode::Passthrough),
            Profile::new("profile 2", PortMode::Auto),
            Profile::new("profile 3", PortMode::Auto),
            Profile::new("profile 4", PortMode::Auto),
            Profile::new("profile 5", PortMode::Auto),
            Profile::new("profile 6", PortMode::Auto),
            Profile::new("profile 7", PortMode::Auto),
        ],
        bt_names: [ProfileName::new(""); BT_HOSTS],
        bt_policies: [BtPolicy::StayConnected; BT_HOSTS],
        bt_control: [false; BT_HOSTS],
        // Opt-in: it changes the KVM's mouse interface, so both PCs reconnect it once.
        abs_pointer: false,
        abs_separate: false,
        sound_card: false,
        sound_master: SoundVolume::HALF,
        sound_volumes: [SoundVolume::FULL; PCS],
        mic_route: MicRoute::Off,
        mic_volume: SoundVolume::FULL,
        phone_volume: SoundVolume::FULL,
        sound_quality: SoundQuality::Auto,
        mic_quality: SoundQuality::Auto,
        hop: HopConfig {
            accel: Accel::Precision,
            speed: 0,
            // A deliberate push, and the corners left for the Start button and window controls.
            resistance: 100,
            corner: 20,
            mapping: [Mapping::Desktop; HOSTS],
            units: [Units::Physical; HOSTS],
            bt_pointer: [BtPointer::Absolute; BT_HOSTS],
        },
        arrangements: [Arrangement::EMPTY; MAX_ARRANGEMENTS],
    };

    /// The modes in force: the active profile's.
    pub fn modes(&self) -> [PortMode; DEVICES] {
        self.profiles[self.profile as usize].modes
    }

    /// The mode in force of `d`.
    pub fn mode(&self, d: Device) -> PortMode {
        self.modes()[d.index()]
    }

    /// The routing in force of `d`.
    pub fn route(&self, d: Device) -> Routing {
        self.profiles[self.profile as usize].routes[d.index()]
    }

    /// The profile after the active one, among those in use.
    pub fn next_profile(&self) -> u8 {
        (self.profile + 1) % self.profile_count
    }

    /// The keymap of the active profile (None: no keymap, the short path), for a host that takes the virtual gamepad
    /// or not (then its fallback, if it has one).
    pub fn keymap(&self, takes_gamepad: bool) -> Option<u8> {
        let p = &self.profiles[self.profile as usize];
        if takes_gamepad { p.keymap } else { p.fallback.or(p.keymap) }
    }

    /// The keyboard layout of host `h`.
    pub fn keyboard_layout(&self, h: Host) -> kvm_hid::layouts::Layout {
        kvm_hid::layouts::Layout::from_u8(self.layouts[h.index()]).unwrap_or_default()
    }

    /// The arrangement of the active profile (None: screen hop is off in it).
    pub fn arrangement(&self) -> Option<u8> {
        self.profiles[self.profile as usize].arrangement
    }

    /// Screen hop is on in the active profile.
    pub fn hop_on(&self) -> bool {
        self.arrangement().is_some()
    }

    /// The screens of the active profile's arrangement; none with screen hop off.
    pub fn layout(&self) -> &Layout {
        const NONE: Layout = [Screen::NONE; MAX_SCREENS];
        match self.arrangement() {
            Some(a) => &self.arrangements[a as usize].screens,
            None => &NONE,
        }
    }

    pub fn mapping(&self, h: Host) -> Mapping {
        self.hop.mapping[h.index()]
    }

    pub fn units(&self, h: Host) -> Units {
        self.hop.units[h.index()]
    }

    /// How screen hop moves `h`'s pointer: a PC's is always absolute.
    pub fn bt_pointer(&self, h: Host) -> BtPointer {
        h.bt_slot().map_or(BtPointer::Absolute, |n| self.hop.bt_pointer[n as usize - 1])
    }
}

/// Who is changing the config: the lock bits can only be turned on at the device itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Origin {
    Device,
    Software,
}

impl Config {
    pub fn get(&self, k: u16) -> Option<ConfigValue> {
        Some(match k {
            k if let Some(i) = key::hotkey_of(k) => ConfigValue::Hotkey(i, self.hotkeys[i as usize]),
            key::DOUBLE_TAP_MS => ConfigValue::DoubleTapMs(self.double_tap_ms),
            key::LED_BRIGHTNESS => ConfigValue::LedBrightness(self.led_brightness),
            key::COLOR_PC1 => ConfigValue::ColorPc1(self.pc_colors[0]),
            key::COLOR_PC2 => ConfigValue::ColorPc2(self.pc_colors[1]),
            key::COLOR_PC3 => ConfigValue::ColorPc3(self.pc_colors[2]),
            key::COLOR_PC4 => ConfigValue::ColorPc4(self.pc_colors[3]),
            key::POWER_PREFER => ConfigValue::PowerPrefer(self.power_prefer),
            k if let Some(i) = key::box_of(k) => ConfigValue::Box(i, self.boxes[i as usize]),
            key::PC_POLLING => ConfigValue::PcPolling(self.polling),
            key::POWER_CYCLE_ON_SWITCH => ConfigValue::PowerCycleOnSwitch(self.power_cycle_on_switch),
            k if let Some(d) = key::mode_of(k) => {
                let d = Device::from_index(d as usize)?;
                ConfigValue::Mode(d, self.mode(d))
            }
            k if let Some(d) = key::route_of(k) => {
                let d = Device::from_index(d as usize)?;
                ConfigValue::Route(d, self.route(d))
            }
            key::SW_SWITCH_ALLOWED => ConfigValue::SwSwitchAllowed(self.sw_switch_allowed),
            key::SW_CONFIG_ALLOWED => ConfigValue::SwConfigAllowed(self.sw_config_allowed),
            key::VIAL => ConfigValue::Vial(self.vial),
            key::GAMEPAD => ConfigValue::Gamepad(self.gamepad),
            key::AUTO_SELECT => ConfigValue::AutoSelect(self.auto_select),
            key::STANDBY_WAKE => ConfigValue::StandbyWake(self.standby_wake),
            key::STANDBY_GLOW => ConfigValue::StandbyGlow(self.standby_glow),
            key::KEY_TAP => ConfigValue::KeyTap(self.key_tap),
            key::KEY_LONG => ConfigValue::KeyLong(self.key_long),
            key::LONG_PRESS_MS => ConfigValue::LongPressMs(self.long_press_ms),
            key::REMEMBER_PROFILE => ConfigValue::RememberProfile(self.remember_profile),
            key::PROFILE => ConfigValue::Profile(self.profile),
            key::PROFILE_COUNT => ConfigValue::ProfileCount(self.profile_count),
            k if let Some(i) = key::profile_of(k, key::PROFILE_MODES_BASE) => {
                ConfigValue::ProfileModes(i, self.profiles[i as usize].modes)
            }
            k if let Some(i) = key::profile_of(k, key::PROFILE_ROUTES_BASE) => {
                ConfigValue::ProfileRoutes(i, self.profiles[i as usize].routes)
            }
            k if (key::PROFILE_NAME_BASE..key::PROFILE_NAME_BASE + MAX_PROFILES as u16).contains(&k) => {
                let i = k - key::PROFILE_NAME_BASE;
                ConfigValue::ProfileName(i as u8, self.profiles[i as usize].name)
            }
            k if (key::BT_NAME_BASE..key::BT_NAME_BASE + BT_HOSTS as u16).contains(&k) => {
                let i = k - key::BT_NAME_BASE;
                ConfigValue::BtName(i as u8, self.bt_names[i as usize])
            }
            k if (key::BT_POLICY_BASE..key::BT_POLICY_BASE + BT_HOSTS as u16).contains(&k) => {
                let i = k - key::BT_POLICY_BASE;
                ConfigValue::BtPolicy(i as u8, self.bt_policies[i as usize])
            }
            k if (key::BT_CONTROL_BASE..key::BT_CONTROL_BASE + BT_HOSTS as u16).contains(&k) => {
                let i = k - key::BT_CONTROL_BASE;
                ConfigValue::BtControl(i as u8, self.bt_control[i as usize])
            }
            key::ABS_POINTER => ConfigValue::AbsPointer(self.abs_pointer),
            key::ABS_SEPARATE => ConfigValue::AbsSeparate(self.abs_separate),
            key::SOUND_CARD => ConfigValue::SoundCard(self.sound_card),
            key::SOUND_MASTER => ConfigValue::SoundMaster(self.sound_master),
            key::MIC_ROUTE => ConfigValue::MicRoute(self.mic_route),
            key::MIC_VOLUME => ConfigValue::MicVolume(self.mic_volume),
            key::PHONE_VOLUME => ConfigValue::PhoneVolume(self.phone_volume),
            key::SOUND_QUALITY => ConfigValue::SoundQuality(self.sound_quality),
            key::MIC_QUALITY => ConfigValue::MicQuality(self.mic_quality),
            k if let Some(i) = key::in_range(k, key::SOUND_VOLUME_BASE, PCS) => {
                ConfigValue::SoundVolume(i, self.sound_volumes[i as usize])
            }
            key::HOP_ACCEL => ConfigValue::HopAccel(self.hop.accel),
            key::HOP_SPEED => ConfigValue::HopSpeed(self.hop.speed),
            key::HOP_RESISTANCE => ConfigValue::HopResistance(self.hop.resistance),
            key::HOP_CORNER => ConfigValue::HopCorner(self.hop.corner),
            k if let Some(h) = Host::ALL.iter().copied().find(|h| key::hop_mapping(*h) == k) => {
                ConfigValue::HopMapping(h, self.mapping(h))
            }
            k if let Some(h) = Host::ALL.iter().copied().find(|h| key::hop_units(*h) == k) => {
                ConfigValue::HopUnits(h, self.units(h))
            }
            k if (key::BT_POINTER_BASE..key::BT_POINTER_BASE + BT_HOSTS as u16).contains(&k) => {
                let i = k - key::BT_POINTER_BASE;
                ConfigValue::BtPointer(i as u8, self.hop.bt_pointer[i as usize])
            }
            k if (key::PROFILE_ARRANGEMENT_BASE..key::PROFILE_ARRANGEMENT_BASE + MAX_PROFILES as u16).contains(&k) => {
                let i = k - key::PROFILE_ARRANGEMENT_BASE;
                ConfigValue::ProfileArrangement(i as u8, self.profiles[i as usize].arrangement)
            }
            k if (key::PROFILE_KEYMAP_BASE..key::PROFILE_KEYMAP_BASE + MAX_PROFILES as u16).contains(&k) => {
                let i = k - key::PROFILE_KEYMAP_BASE;
                ConfigValue::ProfileKeymap(i as u8, self.profiles[i as usize].keymap)
            }
            k if (key::PROFILE_FALLBACK_BASE..key::PROFILE_FALLBACK_BASE + MAX_PROFILES as u16).contains(&k) => {
                let i = k - key::PROFILE_FALLBACK_BASE;
                ConfigValue::ProfileFallback(i as u8, self.profiles[i as usize].fallback)
            }
            k if let Some(h) = Host::ALL.iter().copied().find(|h| key::layout(*h) == k) => {
                ConfigValue::HostLayout(h, self.layouts[h.index()])
            }
            k if (key::ARRANGEMENT_NAME_BASE..key::ARRANGEMENT_NAME_BASE + MAX_ARRANGEMENTS as u16).contains(&k) => {
                let a = k - key::ARRANGEMENT_NAME_BASE;
                ConfigValue::ArrangementName(a as u8, self.arrangements[a as usize].name)
            }
            k if let Some(a) = key::arrangement_of(k) => {
                let i = (k - key::screen(a, 0)) as usize;
                ConfigValue::Screen(a, i as u8, self.arrangements[a as usize].screens[i])
            }
            _ => return None,
        })
    }

    pub fn all(&self) -> impl Iterator<Item = ConfigValue> + '_ {
        key::ALL.iter().filter_map(|k| self.get(*k))
    }

    /// Validates and applies `v`; returns the value as stored.
    pub fn set(&mut self, v: ConfigValue, origin: Origin) -> Result<ConfigValue, ErrorCode> {
        let valid_hotkey = |h: &Hotkey| match h.kind {
            kvm_proto::ctrl::HotkeyKind::None => true,
            _ => h.key > 3,
        };
        match v {
            ConfigValue::Hotkey(i, b) if i as usize >= MAX_HOTKEYS || !valid_hotkey(&b.hotkey) => {
                return Err(ErrorCode::InvalidValue);
            }
            ConfigValue::SoundVolume(i, _) if i as usize >= PCS => return Err(ErrorCode::InvalidValue),
            ConfigValue::SoundMaster(v)
            | ConfigValue::MicVolume(v)
            | ConfigValue::SoundVolume(_, v)
            | ConfigValue::PhoneVolume(v)
                if v.percent > 100 =>
            {
                return Err(ErrorCode::InvalidValue);
            }
            ConfigValue::DoubleTapMs(ms) if !(100..=1000).contains(&ms) => return Err(ErrorCode::InvalidValue),
            ConfigValue::LongPressMs(ms) if !LONG_PRESS_RANGE_MS.contains(&ms) => return Err(ErrorCode::InvalidValue),
            ConfigValue::Profile(i) if i >= self.profile_count => return Err(ErrorCode::InvalidValue),
            ConfigValue::ProfileCount(n) if !(1..=MAX_PROFILES as u8).contains(&n) => {
                return Err(ErrorCode::InvalidValue);
            }
            ConfigValue::ProfileModes(i, _) | ConfigValue::ProfileRoutes(i, _) | ConfigValue::ProfileName(i, _)
                if i as usize >= MAX_PROFILES =>
            {
                return Err(ErrorCode::InvalidValue);
            }
            // A mode the device can't have (passthrough over Bluetooth, …).
            ConfigValue::Mode(d, m) if !d.takes(m) => return Err(ErrorCode::InvalidValue),
            ConfigValue::ProfileModes(_, m)
                if m.iter().enumerate().any(|(i, m)| Device::from_index(i).is_none_or(|d| !d.takes(*m))) =>
            {
                return Err(ErrorCode::InvalidValue);
            }
            ConfigValue::BtName(i, _) | ConfigValue::BtPolicy(i, _) | ConfigValue::BtControl(i, _)
                if i as usize >= BT_HOSTS =>
            {
                return Err(ErrorCode::InvalidValue);
            }
            ConfigValue::ProfileArrangement(i, a)
                if i as usize >= MAX_PROFILES || a.is_some_and(|a| a as usize >= MAX_ARRANGEMENTS) =>
            {
                return Err(ErrorCode::InvalidValue);
            }
            ConfigValue::ArrangementName(a, _) if a as usize >= MAX_ARRANGEMENTS => {
                return Err(ErrorCode::InvalidValue);
            }
            ConfigValue::Box(i, _) if i as usize >= MAX_BOXES => return Err(ErrorCode::InvalidValue),
            ConfigValue::ProfileKeymap(i, k) | ConfigValue::ProfileFallback(i, k)
                if i as usize >= MAX_PROFILES || k.is_some_and(|k| k as usize >= KEYMAPS) =>
            {
                return Err(ErrorCode::InvalidValue);
            }
            ConfigValue::HostLayout(_, l) if l >= kvm_proto::ctrl::LAYOUTS => return Err(ErrorCode::InvalidValue),
            ConfigValue::BtPointer(i, _) if i as usize >= BT_HOSTS => return Err(ErrorCode::InvalidValue),
            ConfigValue::HopSpeed(v) if !HOP_SPEED.contains(&v) => return Err(ErrorCode::InvalidValue),
            ConfigValue::HopResistance(v) if v > HOP_RESISTANCE_MAX => return Err(ErrorCode::InvalidValue),
            ConfigValue::HopCorner(v) if v > HOP_CORNER_MAX => return Err(ErrorCode::InvalidValue),
            ConfigValue::Screen(a, i, s)
                if a as usize >= MAX_ARRANGEMENTS || i as usize >= MAX_SCREENS || !s.is_valid() =>
            {
                return Err(ErrorCode::InvalidValue);
            }
            // On only at the device: the key confirming a request (`Engine::request_lock`).
            ConfigValue::SwSwitchAllowed(true)
            | ConfigValue::SwConfigAllowed(true)
            | ConfigValue::BtControl(_, true)
                if origin == Origin::Software =>
            {
                return Err(ErrorCode::Locked);
            }
            _ => {}
        }
        match v {
            ConfigValue::Hotkey(i, b) => {
                // An unused entry is stored as such, whatever hotkey came with it.
                let b = if b.is_used() { b } else { HotkeyBinding::NONE };
                self.hotkeys[i as usize] = b;
                return Ok(ConfigValue::Hotkey(i, b));
            }
            ConfigValue::DoubleTapMs(ms) => self.double_tap_ms = ms,
            ConfigValue::LedBrightness(b) => self.led_brightness = b,
            ConfigValue::ColorPc1(c) => self.pc_colors[0] = c,
            ConfigValue::ColorPc2(c) => self.pc_colors[1] = c,
            ConfigValue::ColorPc3(c) => self.pc_colors[2] = c,
            ConfigValue::ColorPc4(c) => self.pc_colors[3] = c,
            ConfigValue::PowerPrefer(pc) => self.power_prefer = pc,
            ConfigValue::Box(i, b) => {
                // A free slot is stored as such; one UID has one slot (the one set now).
                let b = if b.is_free() { BoxSetting::free() } else { b };
                if !b.is_free() {
                    for (j, o) in self.boxes.iter_mut().enumerate() {
                        if j != i as usize && o.uid == b.uid {
                            *o = BoxSetting::free();
                        }
                    }
                }
                self.boxes[i as usize] = b;
                return Ok(ConfigValue::Box(i, b));
            }
            ConfigValue::PcPolling(p) => self.polling = p,
            ConfigValue::PowerCycleOnSwitch(b) => self.power_cycle_on_switch = b,
            // The modes and routings are the active profile's.
            ConfigValue::Mode(d, m) => self.profiles[self.profile as usize].modes[d.index()] = m,
            ConfigValue::Route(d, r) => self.profiles[self.profile as usize].routes[d.index()] = r,
            ConfigValue::SwSwitchAllowed(b) => self.sw_switch_allowed = b,
            ConfigValue::SwConfigAllowed(b) => self.sw_config_allowed = b,
            ConfigValue::Vial(m) => self.vial = m,
            ConfigValue::Gamepad(g) => self.gamepad = g,
            ConfigValue::AutoSelect(b) => self.auto_select = b,
            ConfigValue::StandbyWake(b) => self.standby_wake = b,
            ConfigValue::StandbyGlow(b) => self.standby_glow = b,
            ConfigValue::KeyTap(a) => self.key_tap = a,
            ConfigValue::KeyLong(a) => self.key_long = a,
            ConfigValue::LongPressMs(ms) => self.long_press_ms = ms,
            ConfigValue::RememberProfile(b) => self.remember_profile = b,
            ConfigValue::Profile(i) => self.profile = i,
            ConfigValue::ProfileCount(n) => {
                self.profile_count = n;
                if self.profile >= n {
                    self.profile = 0;
                }
            }
            ConfigValue::ProfileModes(i, m) => self.profiles[i as usize].modes = m,
            ConfigValue::ProfileRoutes(i, r) => self.profiles[i as usize].routes = r,
            ConfigValue::ProfileName(i, n) => self.profiles[i as usize].name = n,
            ConfigValue::BtName(i, n) => self.bt_names[i as usize] = n,
            ConfigValue::BtPolicy(i, p) => self.bt_policies[i as usize] = p,
            ConfigValue::BtControl(i, on) => self.bt_control[i as usize] = on,
            ConfigValue::AbsPointer(b) => self.abs_pointer = b,
            ConfigValue::AbsSeparate(b) => self.abs_separate = b,
            ConfigValue::SoundCard(b) => self.sound_card = b,
            ConfigValue::SoundMaster(v) => self.sound_master = v,
            ConfigValue::MicRoute(r) => self.mic_route = r,
            ConfigValue::MicVolume(v) => self.mic_volume = v,
            ConfigValue::PhoneVolume(v) => self.phone_volume = v,
            ConfigValue::SoundQuality(q) => self.sound_quality = q,
            ConfigValue::MicQuality(q) => self.mic_quality = q,
            ConfigValue::SoundVolume(i, v) => self.sound_volumes[i as usize] = v,
            ConfigValue::HopAccel(a) => self.hop.accel = a,
            ConfigValue::HopSpeed(v) => self.hop.speed = v,
            ConfigValue::HopResistance(v) => self.hop.resistance = v,
            ConfigValue::HopCorner(v) => self.hop.corner = v,
            ConfigValue::HopMapping(h, m) => self.hop.mapping[h.index()] = m,
            ConfigValue::HopUnits(h, u) => self.hop.units[h.index()] = u,
            ConfigValue::BtPointer(i, p) => self.hop.bt_pointer[i as usize] = p,
            ConfigValue::ProfileArrangement(i, a) => self.profiles[i as usize].arrangement = a,
            ConfigValue::ProfileKeymap(i, k) => self.profiles[i as usize].keymap = k,
            ConfigValue::ProfileFallback(i, k) => self.profiles[i as usize].fallback = k,
            ConfigValue::HostLayout(h, l) => self.layouts[h.index()] = l,
            ConfigValue::ArrangementName(a, n) => self.arrangements[a as usize].name = n,
            ConfigValue::Screen(a, i, s) => {
                // A free slot is stored as such, whatever else came with it.
                let s = if s.host.is_some() { s } else { Screen::NONE };
                self.arrangements[a as usize].screens[i as usize] = s;
                return Ok(ConfigValue::Screen(a, i, s));
            }
        }
        Ok(v)
    }

    /// Encodes the flash item, without the arrangements (their own items) and the modes and routings in force (the
    /// active profile's); returns its length.
    pub fn encode(&self, out: &mut [u8; ITEM_MAX]) -> usize {
        let mut w = Writer::new(out);
        let stored = |v: &ConfigValue| {
            key::arrangement_of(v.key()).is_none()
                && !host_key(v.key())
                && !matches!(v, ConfigValue::Mode(..) | ConfigValue::Route(..) | ConfigValue::Box(..))
        };
        for v in self.all().filter(stored) {
            entry(&mut w, &v);
        }
        w.len()
    }

    /// Decodes an item; entries that don't parse keep their default. The arrangements come from their own items
    /// ([`Config::restore_arrangement`]).
    pub fn decode(item: &[u8]) -> Config {
        let mut cfg = Config::default();
        cfg.apply(item, |k| {
            key::arrangement_of(k).is_none()
                && key::mode_of(k).is_none()
                && key::route_of(k).is_none()
                && key::box_of(k).is_none()
        });
        if !cfg.remember_profile {
            cfg.profile = 0;
        }
        cfg
    }

    /// Encodes arrangement `a`'s item: its name and the screen slots in use (a free slot is the default). Returns its
    /// length.
    pub fn encode_arrangement(&self, a: u8, out: &mut [u8; ARRANGEMENT_ITEM_MAX]) -> usize {
        let arr = &self.arrangements[a as usize];
        let mut w = Writer::new(out);
        entry(&mut w, &ConfigValue::ArrangementName(a, arr.name));
        for (i, s) in arr.screens.iter().enumerate().filter(|(_, s)| s.host.is_some()) {
            entry(&mut w, &ConfigValue::Screen(a, i as u8, *s));
        }
        w.len()
    }

    /// Encodes the host item. Returns its length.
    pub fn encode_hosts(&self, out: &mut [u8; HOST_ITEM_MAX]) -> usize {
        let mut w = Writer::new(out);
        for v in self.all().filter(|v| host_key(v.key())) {
            entry(&mut w, &v);
        }
        w.len()
    }

    /// The host item, read from flash (after the config item, whose values from before it existed it overrides).
    pub fn restore_hosts(&mut self, item: &[u8]) {
        self.apply(item, host_key);
    }

    /// Encodes the box item: the slots in use. Returns its length.
    pub fn encode_boxes(&self, out: &mut [u8; BOX_ITEM_MAX]) -> usize {
        let mut w = Writer::new(out);
        for (i, b) in self.boxes.iter().enumerate().filter(|(_, b)| !b.is_free()) {
            entry(&mut w, &ConfigValue::Box(i as u8, *b));
        }
        w.len()
    }

    /// The box item, read from flash.
    pub fn restore_boxes(&mut self, item: &[u8]) {
        self.boxes = [BoxSetting::free(); MAX_BOXES];
        self.apply(item, |k| key::box_of(k).is_some());
    }

    /// The slot holding `uid`'s settings.
    pub fn box_slot(&self, uid: &kvm_proto::ext::Uid) -> Option<u8> {
        self.boxes.iter().position(|b| !b.is_free() && b.uid == *uid).map(|i| i as u8)
    }

    /// Arrangement `a`'s item, read from flash.
    pub fn restore_arrangement(&mut self, a: u8, item: &[u8]) {
        if a as usize >= MAX_ARRANGEMENTS {
            return;
        }
        self.arrangements[a as usize] = Arrangement::EMPTY;
        self.apply(item, |k| key::arrangement_of(k) == Some(a));
    }

    /// Sets every entry of `item` whose key `want`s.
    fn apply(&mut self, item: &[u8], want: impl Fn(u16) -> bool) {
        let mut er = Reader::new(item);
        while er.remaining() > 0 {
            let (Ok(k), Ok(val)) = (er.u16(), er.lv()) else { break };
            if val.len() > VALUE_MAX || !want(k) {
                continue;
            }
            let mut tmp = [0u8; 2 + VALUE_MAX];
            tmp[..2].copy_from_slice(&k.to_le_bytes());
            tmp[2..2 + val.len()].copy_from_slice(val);
            if let Ok(v) = ConfigValue::decode(&mut Reader::new(&tmp[..2 + val.len()])) {
                // Stored values were validated when set; the device origin keeps the lock bits as stored.
                let _ = self.set(v, Origin::Device);
            }
        }
    }
}

/// One item entry: `key u16 | len u8 | value`.
fn entry(w: &mut Writer, v: &ConfigValue) {
    let mut tmp = [0u8; 2 + VALUE_MAX];
    let mut tw = Writer::new(&mut tmp);
    // A value is at most a few bytes; these writes cannot overflow.
    let _ = v.encode(&mut tw);
    let enc = tw.finish();
    let _ = w.u16(v.key());
    let _ = w.lv(&enc[2..]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_roundtrip() {
        let mut c = Config::default();
        c.set(ConfigValue::Mode(Device::Aux2, PortMode::Passthrough), Origin::Software).unwrap();
        c.set(ConfigValue::Route(Device::Aux2, Routing::Pin(Host::Pc1)), Origin::Software).unwrap();
        c.set(ConfigValue::ColorPc2(Rgb::new(9, 8, 7)), Origin::Software).unwrap();
        c.set(ConfigValue::ColorPc4(Rgb::new(1, 2, 3)), Origin::Software).unwrap();
        c.set(ConfigValue::PowerPrefer(Some(Pc::Pc3)), Origin::Software).unwrap();
        c.set(ConfigValue::SwSwitchAllowed(false), Origin::Software).unwrap();
        c.set(ConfigValue::Vial(VialMode::Auto), Origin::Software).unwrap();
        c.set(ConfigValue::AutoSelect(false), Origin::Software).unwrap();
        c.set(ConfigValue::StandbyGlow(true), Origin::Software).unwrap();
        c.set(ConfigValue::KeyLong(KeyAction::Aux2PortMode), Origin::Software).unwrap();
        // The last profile active (remembered), every name as long as it can be: the item still fits.
        c.set(ConfigValue::RememberProfile(true), Origin::Software).unwrap();
        c.set(ConfigValue::ProfileCount(MAX_PROFILES as u8), Origin::Software).unwrap();
        c.set(ConfigValue::Profile(7), Origin::Software).unwrap();
        c.set(ConfigValue::Mode(Device::Mouse, PortMode::Mirrored), Origin::Software).unwrap();
        c.set(ConfigValue::Route(Device::Wireless2, Routing::Pin(Host::Bt4)), Origin::Software).unwrap();
        for i in 0..MAX_PROFILES as u8 {
            c.set(ConfigValue::ProfileName(i, ProfileName::new("twelve bytes")), Origin::Software).unwrap();
            let a = (i % 2 == 0).then_some(i / 2 % MAX_ARRANGEMENTS as u8);
            c.set(ConfigValue::ProfileArrangement(i, a), Origin::Software).unwrap();
            c.set(ConfigValue::ProfileKeymap(i, a), Origin::Software).unwrap();
            c.set(ConfigValue::ProfileFallback(i, a), Origin::Software).unwrap();
            if i < 7 {
                let routes = core::array::from_fn(|d| Routing::ALL[(d + i as usize) % Routing::ALL.len()]);
                c.set(ConfigValue::ProfileRoutes(i, routes), Origin::Software).unwrap();
            }
        }
        // Screen hop, with every host's settings changed and every screen slot of every arrangement used.
        c.set(ConfigValue::AbsPointer(true), Origin::Software).unwrap();
        c.set(ConfigValue::AbsSeparate(true), Origin::Software).unwrap();
        c.set(ConfigValue::SoundCard(true), Origin::Software).unwrap();
        c.set(ConfigValue::MicRoute(MicRoute::Active), Origin::Software).unwrap();
        c.set(ConfigValue::MicVolume(SoundVolume::HALF), Origin::Software).unwrap();
        c.set(ConfigValue::PhoneVolume(SoundVolume::HALF), Origin::Software).unwrap();
        c.set(ConfigValue::SoundQuality(SoundQuality::Bits24), Origin::Software).unwrap();
        c.set(ConfigValue::MicQuality(SoundQuality::Bits16), Origin::Software).unwrap();
        c.set(ConfigValue::SoundVolume(1, SoundVolume { percent: 40, muted: true }), Origin::Software).unwrap();
        c.set(ConfigValue::HopAccel(Accel::Adaptive), Origin::Software).unwrap();
        c.set(ConfigValue::HopSpeed(-3), Origin::Software).unwrap();
        c.set(ConfigValue::HopResistance(400), Origin::Software).unwrap();
        c.set(ConfigValue::HopCorner(0), Origin::Software).unwrap();
        for h in Host::ALL.iter().copied() {
            c.set(ConfigValue::HopMapping(h, Mapping::MainScreen), Origin::Software).unwrap();
            c.set(ConfigValue::HopUnits(h, Units::Logical), Origin::Software).unwrap();
            c.set(ConfigValue::HostLayout(h, 12), Origin::Software).unwrap();
        }
        for i in 0..BT_HOSTS as u8 {
            c.set(ConfigValue::BtPointer(i, BtPointer::Relative), Origin::Software).unwrap();
        }
        // Every entry of the hotkey list used.
        for i in 0..MAX_HOTKEYS as u8 {
            let b = HotkeyBinding::new(HotkeyAction::ALL[i as usize], Hotkey::combo(0x05, 0x3A + i));
            c.set(ConfigValue::Hotkey(i, b), Origin::Software).unwrap();
        }
        let past = ConfigValue::Hotkey(MAX_HOTKEYS as u8, HotkeyBinding::NONE);
        assert_eq!(c.set(past, Origin::Software), Err(ErrorCode::InvalidValue));
        for a in 0..MAX_ARRANGEMENTS as u8 {
            c.set(ConfigValue::ArrangementName(a, ProfileName::new("twelve bytes")), Origin::Software).unwrap();
            for i in 0..MAX_SCREENS as u8 {
                let s = Screen {
                    host: Some(Host::ALL[(a + i) as usize % HOSTS]),
                    w: 3840,
                    h: 2160,
                    scale: 150,
                    desk: [-3840 * (i as i16 % 4), 0],
                    at: [-20_000 + 2560 * i as i16, -1440 * a as i16],
                    off: i % 3 == 0,
                    fixed: i % 2 == 0,
                };
                c.set(ConfigValue::Screen(a, i, s), Origin::Software).unwrap();
            }
        }
        let mut buf = [0xFFu8; ITEM_MAX];
        let n = c.encode(&mut buf);
        // Everything at its longest, with room left for what comes next.
        assert!(n + 24 <= ITEM_MAX, "item {n} bytes of {ITEM_MAX}");
        let mut d = Config::decode(&buf[..n]);
        let mut hosts = [0xFFu8; HOST_ITEM_MAX];
        let h = c.encode_hosts(&mut hosts);
        assert!(h + 16 <= HOST_ITEM_MAX, "host item {h} bytes of {HOST_ITEM_MAX}");
        d.restore_hosts(&hosts[..h]);
        // The config item holds no arrangement: each comes from its own item.
        assert_eq!(d.arrangements, [Arrangement::EMPTY; MAX_ARRANGEMENTS]);
        for a in 0..MAX_ARRANGEMENTS as u8 {
            let mut item = [0xFFu8; ARRANGEMENT_ITEM_MAX];
            let m = c.encode_arrangement(a, &mut item);
            assert_eq!(m, ARRANGEMENT_ITEM_MAX, "every slot used: the item at its longest");
            d.restore_arrangement(a, &item[..m]);
        }
        assert_eq!(d, c);
        assert!(d.arrangements[2].screens[3].off && d.arrangements[2].screens[4].fixed);
        assert_eq!(d.modes()[..3], [PortMode::Auto, PortMode::Mirrored, PortMode::Auto]);
        assert_eq!(d.route(Device::Wireless2), Routing::Pin(Host::Bt4));
        assert_eq!(d.profiles[0].modes[Device::Aux2.index()], PortMode::Passthrough);
        assert_eq!(d.profiles[3].routes, c.profiles[3].routes);
        assert_eq!(Config::decode(&[]), Config::default());
    }

    #[test]
    fn an_arrangement_item_holds_its_name_and_the_slots_in_use_only() {
        let mut c = Config::default();
        c.set(ConfigValue::Screen(1, 5, Screen::new(Host::Bt2, 2388, 1668, [1920, 0])), Origin::Software).unwrap();
        let mut item = [0u8; ARRANGEMENT_ITEM_MAX];
        let n = c.encode_arrangement(1, &mut item);
        assert_eq!(n, 4 + (3 + 15), "the empty name and one screen");
        // Restoring it replaces the arrangement: what was there before is gone, the others stay.
        let mut d = Config::default();
        d.set(ConfigValue::Screen(1, 0, Screen::new(Host::Pc1, 1920, 1080, [0, 0])), Origin::Software).unwrap();
        d.set(ConfigValue::Screen(2, 0, Screen::new(Host::Pc2, 1920, 1080, [0, 0])), Origin::Software).unwrap();
        d.restore_arrangement(1, &item[..n]);
        assert_eq!(d.arrangements[1], c.arrangements[1]);
        assert_eq!(d.arrangements[2].screens[0].host, Some(Host::Pc2));
        // An arrangement item never sets anything else, whatever it holds.
        let mut cfg_item = [0u8; ITEM_MAX];
        let m = Config { led_brightness: 7, ..c }.encode(&mut cfg_item);
        d.restore_arrangement(0, &cfg_item[..m]);
        assert_eq!(d.led_brightness, Config::default().led_brightness);
    }

    /// The config item holds neither the arrangements (their own items) nor the modes and routings in force (the active
    /// profile's): such entries in it are left alone.
    #[test]
    fn the_config_item_leaves_arrangements_and_the_modes_in_force_to_their_own_places() {
        let mut c = Config::default();
        c.set(ConfigValue::Screen(0, 6, Screen::new(Host::Pc2, 3840, 2160, [-2560, 0])), Origin::Software).unwrap();
        c.set(ConfigValue::Mode(Device::Aux2, PortMode::Passthrough), Origin::Software).unwrap();
        c.set(ConfigValue::Route(Device::Aux2, Routing::Pin(Host::Pc2)), Origin::Software).unwrap();
        let mut buf = [0u8; ITEM_MAX];
        let n = c.encode(&mut buf);
        let mut r = Reader::new(&buf[..n]);
        while let (Ok(k), Ok(_)) = (r.u16(), r.lv()) {
            assert!(key::arrangement_of(k).is_none() && !(0x0030..0x0040).contains(&k), "{k:#06x}");
        }
        let d = Config::decode(&buf[..n]);
        assert_eq!((d.modes(), d.route(Device::Aux2)), (c.modes(), Routing::Pin(Host::Pc2)), "from the profile's own");
        assert_eq!(d.arrangements[0], Arrangement::EMPTY);
        // Written into a config item anyway, they change nothing.
        let mut item = [0u8; 16];
        let mut w = Writer::new(&mut item);
        w.u16(key::MODE_BASE + Device::Aux2.index() as u16).unwrap();
        w.lv(&[PortMode::Passthrough as u8]).unwrap();
        w.u16(key::ROUTE_BASE + Device::Aux2.index() as u16).unwrap();
        w.lv(&[Routing::Pin(Host::Pc1).to_u8()]).unwrap();
        let n = w.len();
        let d = Config::decode(&item[..n]);
        assert_eq!((d.modes(), d.route(Device::Aux2)), ([PortMode::Auto; DEVICES], Routing::Follow));
    }

    #[test]
    fn a_bluetooth_device_takes_only_the_modes_it_can_have() {
        let mut c = Config::default();
        for m in [PortMode::Mirrored, PortMode::MirroredIdentity, PortMode::Passthrough] {
            assert_eq!(c.set(ConfigValue::Mode(Device::Wireless1, m), Origin::Software), Err(ErrorCode::InvalidValue));
        }
        c.set(ConfigValue::Mode(Device::Wireless1, PortMode::Off), Origin::Software).unwrap();
        let mut modes = [PortMode::Auto; DEVICES];
        modes[Device::Wireless3.index()] = PortMode::Passthrough;
        assert_eq!(c.set(ConfigValue::ProfileModes(1, modes), Origin::Software), Err(ErrorCode::InvalidValue));
        // The gaming profile passes the front ports through, but for Aux 1, which can't, and leaves the Bluetooth
        // devices normalized.
        assert_eq!(
            c.profiles[1].modes[1..5],
            [PortMode::Passthrough, PortMode::Auto, PortMode::Passthrough, PortMode::Auto]
        );
        assert!(
            Config::DEFAULT
                .profiles
                .iter()
                .all(|p| (0..DEVICES).all(|i| Device::from_index(i).unwrap().takes(p.modes[i])))
        );
        assert_eq!(
            c.set(ConfigValue::Mode(Device::Aux1, PortMode::Passthrough), Origin::Software),
            Err(ErrorCode::InvalidValue)
        );
    }

    #[test]
    fn a_freed_screen_slot_has_no_flags() {
        let mut c = Config::default();
        let off = Screen { host: None, off: true, fixed: true, ..Screen::new(Host::Pc1, 3840, 2160, [-2560, 360]) };
        assert_eq!(
            c.set(ConfigValue::Screen(2, 3, off), Origin::Software),
            Ok(ConfigValue::Screen(2, 3, Screen::NONE))
        );
    }

    #[test]
    fn screen_hop_values_are_checked() {
        let mut c = Config::default();
        let bad = [
            ConfigValue::HopSpeed(11),
            ConfigValue::HopResistance(HOP_RESISTANCE_MAX + 1),
            ConfigValue::HopCorner(HOP_CORNER_MAX + 1),
            ConfigValue::ProfileArrangement(8, None),
            ConfigValue::ProfileArrangement(0, Some(4)),
            ConfigValue::ArrangementName(4, ProfileName::new("x")),
            ConfigValue::BtPointer(4, BtPointer::Relative),
            ConfigValue::Screen(0, 8, Screen::new(Host::Pc1, 1920, 1080, [0, 0])),
            ConfigValue::Screen(4, 0, Screen::new(Host::Pc1, 1920, 1080, [0, 0])),
            ConfigValue::Screen(0, 0, Screen::new(Host::Pc1, 100, 1080, [0, 0])),
            ConfigValue::Screen(0, 0, Screen { scale: 50, ..Screen::new(Host::Pc1, 1920, 1080, [0, 0]) }),
        ];
        for v in bad {
            assert_eq!(c.set(v, Origin::Software), Err(ErrorCode::InvalidValue), "{v:?}");
        }
        // A free slot is stored as the free slot, whatever else it had.
        let freed = Screen { host: None, ..Screen::new(Host::Pc1, 1920, 1080, [5, 5]) };
        assert_eq!(
            c.set(ConfigValue::Screen(0, 2, freed), Origin::Software),
            Ok(ConfigValue::Screen(0, 2, Screen::NONE))
        );
        assert!(!c.hop_on());
        c.set(ConfigValue::Screen(2, 0, Screen::new(Host::Bt1, 1920, 1080, [0, 0])), Origin::Software).unwrap();
        c.set(ConfigValue::ProfileArrangement(0, Some(2)), Origin::Software).unwrap();
        assert!(c.hop_on());
        assert_eq!(c.layout()[0].host, Some(Host::Bt1));
        // A PC's pointer is absolute whatever the Bluetooth settings say.
        c.set(ConfigValue::BtPointer(0, BtPointer::Relative), Origin::Software).unwrap();
        assert_eq!((c.bt_pointer(Host::Bt1), c.bt_pointer(Host::Pc1)), (BtPointer::Relative, BtPointer::Absolute));
    }

    #[test]
    fn the_kvm_powers_up_in_profile_0_unless_it_remembers_the_last_one() {
        let mut c = Config::default();
        assert!(!c.remember_profile, "off by default");
        c.set(ConfigValue::Profile(1), Origin::Software).unwrap();
        let mut buf = [0xFFu8; ITEM_MAX];
        let n = c.encode(&mut buf);
        let d = Config::decode(&buf[..n]);
        assert_eq!((d.profile, d.modes()), (0, [PortMode::Auto; DEVICES]));
        c.set(ConfigValue::RememberProfile(true), Origin::Software).unwrap();
        let n = c.encode(&mut buf);
        assert_eq!(Config::decode(&buf[..n]).profile, 1);
        assert_eq!(c.set(ConfigValue::LongPressMs(600), Origin::Software), Err(ErrorCode::InvalidValue));
    }

    #[test]
    fn profiles_in_use_bound_the_active_one() {
        let mut c = Config::default();
        assert_eq!(c.set(ConfigValue::Profile(2), Origin::Software), Err(ErrorCode::InvalidValue));
        c.set(ConfigValue::ProfileCount(3), Origin::Software).unwrap();
        c.set(ConfigValue::Profile(2), Origin::Software).unwrap();
        assert_eq!(c.next_profile(), 0);
        // Fewer profiles than the active one's number: the first becomes active.
        c.set(ConfigValue::ProfileCount(2), Origin::Software).unwrap();
        assert_eq!((c.profile, c.next_profile()), (0, 1));
        assert_eq!(c.set(ConfigValue::ProfileCount(9), Origin::Software), Err(ErrorCode::InvalidValue));
        assert_eq!(
            c.set(ConfigValue::ProfileModes(8, [PortMode::Auto; DEVICES]), Origin::Software),
            Err(ErrorCode::InvalidValue)
        );
    }

    #[test]
    fn locks_only_open_at_the_device() {
        let mut c = Config::default();
        c.set(ConfigValue::SwConfigAllowed(false), Origin::Software).unwrap();
        assert_eq!(c.set(ConfigValue::SwConfigAllowed(true), Origin::Software), Err(ErrorCode::Locked));
        assert!(c.set(ConfigValue::SwConfigAllowed(true), Origin::Device).is_ok());
        assert_eq!(c.set(ConfigValue::DoubleTapMs(5), Origin::Software), Err(ErrorCode::InvalidValue));
    }
}
