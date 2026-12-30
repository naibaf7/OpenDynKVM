//! What a PC enumerates: builds the descriptor set (software.md §7) and the map from interfaces/endpoints to functions.

use heapless::Vec;
use kvm_hid::normalized;
use kvm_proto::ctrl::{GamepadOut, INTERFACE_STRING, Polling, Port, VIAL_INTERFACE_STRING};
use kvm_proto::descset::{self, AUDIO_EP, AUDIO_MPS, MIC_EP, MIC_MPS, iface as ifl, tag};
use kvm_proto::wire::WireError;

use crate::usbdesc::{DeviceDesc, InterfaceInfo, dt, encode_string};

/// pid.codes test VID:PID until a PID is allocated (software.md §12).
pub const KVM_VID: u16 = 0x1209;
pub const KVM_PID: u16 = 0x0001;
pub const KVM_BCD: u16 = 0x0100;
pub const MAX_MIRRORS: usize = MIRROR_EPS.len();
/// Microsoft OS 1.0 vendor request code used for the XInput compat ID.
pub const MSOS_VENDOR_CODE: u8 = 0x20;
/// Endpoint numbers mirrors take, in this order: EP5–EP7, then EP1–EP3 where the KVM's own interfaces leave them free
/// (OUT always, but for EP3, which is the sound card's ([`AUDIO_EP`]); IN only without the normalized interfaces,
/// `Params::normalized`).
const MIRROR_EPS: [u8; 6] = [5, 6, 7, 1, 2, 3];
pub const LAST_EP: u8 = 7;
/// The Vial interface's IN endpoint when present (it has no OUT endpoint: its requests come as SET_REPORT).
const VIAL_EP: u8 = LAST_EP;
/// The virtual gamepad's XInput interface, when the config asks for one (hid_mapping.md §6.1): IN and OUT.
const XINPUT_EP: u8 = 6;

/// The IN endpoint of the absolute pointer's own interface (`Params::abs_separate`): the last one that Vial, the XInput
/// gamepad and the microphone leave free. None: they have all three, and the pointer stays on the mouse interface.
pub fn pointer_ep(vial: bool, xinput: bool, mic: bool) -> Option<u8> {
    [(VIAL_EP, vial), (XINPUT_EP, xinput), (MIC_EP, mic)].into_iter().find(|&(_, taken)| !taken).map(|(ep, _)| ep)
}

pub mod strings {
    pub const MANUFACTURER: u8 = 1;
    pub const PRODUCT: u8 = 2;
    pub const SERIAL: u8 = 3;
    pub const CONTROL: u8 = 4;
    pub const VIAL: u8 = 5;
    pub const SOUND: u8 = 6;
    pub const MIC: u8 = 7;
}

/// The sound card's name on the PC.
pub const SOUND_STRING: &str = "OpenDynKVM Sound";
/// The microphone's.
pub const MIC_STRING: &str = "OpenDynKVM Microphone";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Function {
    pub iface: u8,
    pub ep_in: u8,
    /// 0 = none.
    pub ep_out: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct MirrorMap {
    pub port: Port,
    pub src_iface: u8,
    pub src_ep_in: u8,
    pub src_ep_out: u8,
    pub f: Function,
}

/// Where each function ended up for one PC.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Presentation {
    /// The normalized interfaces have `ep_in` 0 while they are left out (`Params::normalized`).
    pub boot_keyboard: Function,
    pub mouse: Function,
    pub nkro: Function,
    pub control: Function,
    /// The Vial raw HID interface (software.md §4.11), when the config shows it.
    pub vial: Option<Function>,
    /// There is an absolute pointer: on the mouse interface, whose reports then carry report IDs
    /// ([`normalized::MOUSE_ABS_DESC`]), or on [`Presentation::pointer`].
    pub mouse_abs: bool,
    /// The absolute pointer's own interface ([`normalized::POINTER_DESC`]); the mouse interface is the plain one then.
    pub pointer: Option<Function>,
    /// The virtual gamepad: on the NKRO interface (`Hid`), an interface of its own (`XInput`, [`Presentation::xinput`]),
    /// or none.
    pub gamepad: GamepadOut,
    pub xinput: Option<Function>,
    /// The sound card's control interface.
    pub sound: Option<u8>,
    /// The microphone's.
    pub mic: Option<u8>,
    pub mirrors: Vec<MirrorMap, MAX_MIRRORS>,
    pub identity: Option<Port>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Role {
    BootKeyboard,
    Mouse,
    Nkro,
    Control,
    Vial,
    XInput,
    Pointer,
    Mirror(MirrorMap),
}

impl Presentation {
    pub const EMPTY: Presentation = {
        let none = Function { iface: 0, ep_in: 0, ep_out: 0 };
        Presentation {
            boot_keyboard: none,
            mouse: none,
            nkro: none,
            control: none,
            vial: None,
            mouse_abs: false,
            pointer: None,
            gamepad: GamepadOut::Off,
            xinput: None,
            sound: None,
            mic: None,
            mirrors: Vec::new(),
            identity: None,
        }
    };

    pub fn role_of_iface(&self, iface: u8) -> Option<Role> {
        [
            (self.boot_keyboard, Role::BootKeyboard),
            (self.mouse, Role::Mouse),
            (self.nkro, Role::Nkro),
            (self.control, Role::Control),
        ]
        .into_iter()
        .find(|(f, _)| f.ep_in != 0 && f.iface == iface)
        .map(|(_, r)| r)
        .or_else(|| self.vial.filter(|v| v.iface == iface).map(|_| Role::Vial))
        .or_else(|| self.xinput.filter(|x| x.iface == iface).map(|_| Role::XInput))
        .or_else(|| self.pointer.filter(|f| f.iface == iface).map(|_| Role::Pointer))
        .or_else(|| self.mirrors.iter().find(|m| m.f.iface == iface).map(|m| Role::Mirror(*m)))
    }

    /// How many IN and OUT endpoints are in use, of the [`LAST_EP`] there are each way.
    pub fn endpoints_used(&self) -> (u8, u8) {
        let own = [self.boot_keyboard, self.mouse, self.nkro, self.control];
        let more = [self.vial, self.xinput, self.pointer].into_iter().flatten();
        let (mut ins, mut outs) = (self.mic.is_some() as u8, self.sound.is_some() as u8);
        for f in own.into_iter().chain(more).chain(self.mirrors.iter().map(|m| m.f)) {
            ins += (f.ep_in != 0) as u8;
            outs += (f.ep_out != 0) as u8;
        }
        (ins, outs)
    }

    pub fn mirror_by_out_ep(&self, ep: u8) -> Option<&MirrorMap> {
        self.mirrors.iter().find(|m| m.f.ep_out == ep && ep != 0)
    }

    pub fn mirror_of(&self, port: Port, src_iface: u8) -> Option<&MirrorMap> {
        self.mirrors.iter().find(|m| m.port == port && m.src_iface == src_iface)
    }
}

pub struct MirrorSource<'a> {
    pub port: Port,
    pub iface: &'a InterfaceInfo<'a>,
    /// HID report descriptor (empty for XInput).
    pub report_desc: &'a [u8],
}

pub struct IdentitySource<'a> {
    pub port: Port,
    pub device: DeviceDesc,
    pub manufacturer: &'a str,
    pub product: &'a str,
    pub serial: &'a str,
}

pub struct Params<'a> {
    pub polling: Polling,
    pub serial: &'a str,
    pub mirrors: &'a [MirrorSource<'a>],
    pub identity: Option<IdentitySource<'a>>,
    /// Add the Vial interface; mirrors then get one IN endpoint less.
    pub vial: bool,
    /// Add the KVM's own boot keyboard, mouse and NKRO/media interfaces (EP1–EP3 IN). Without them, mirrors take
    /// those endpoints too (`policy::wide`).
    pub normalized: bool,
    /// The mouse interface with the absolute pointer (screen hop, software.md §4.14).
    pub mouse_abs: bool,
    /// With `mouse_abs`: the absolute pointer on an interface of its own, where an endpoint is left ([`pointer_ep`]);
    /// mirrors then get one IN endpoint less.
    pub abs_separate: bool,
    /// The virtual gamepad (`Hid` only with the normalized interfaces); `XInput` takes a mirror's endpoints.
    pub gamepad: GamepadOut,
    /// Add a sound card: what the PC plays on it goes to the KVM's sound output.
    pub sound: bool,
    /// Add a microphone, which carries the sound card's.
    pub mic: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum BuildError {
    TooLarge,
    TooManyEndpoints,
}

impl From<WireError> for BuildError {
    fn from(_: WireError) -> Self {
        BuildError::TooLarge
    }
}

struct Buf<const N: usize> {
    b: [u8; N],
    n: usize,
}

impl<const N: usize> Buf<N> {
    fn new() -> Self {
        Self { b: [0; N], n: 0 }
    }

    fn put(&mut self, d: &[u8]) -> Result<(), BuildError> {
        let end = self.n + d.len();
        self.b.get_mut(self.n..end).ok_or(BuildError::TooLarge)?.copy_from_slice(d);
        self.n = end;
        Ok(())
    }

    fn data(&mut self) -> &mut [u8] {
        &mut self.b[..self.n]
    }
}

fn hs_interval(p: Polling) -> u8 {
    match p {
        Polling::Us125 => 1,
        Polling::Ms1 => 4,
    }
}

fn interface(n: u8, eps: u8, class: u8, sub: u8, proto: u8, string: u8) -> [u8; 9] {
    [9, dt::INTERFACE, n, 0, eps, class, sub, proto, string]
}

fn hid(report_len: usize) -> [u8; 9] {
    let [l0, l1] = (report_len as u16).to_le_bytes();
    [9, dt::HID, 0x11, 0x01, 0, 1, dt::HID_REPORT, l0, l1]
}

fn endpoint(addr: u8, mps: u16, interval: u8) -> [u8; 7] {
    let [m0, m1] = mps.to_le_bytes();
    [7, dt::ENDPOINT, addr, 3, m0, m1, interval]
}

/// A USB Audio Class 1 sound card: 48 kHz, 16-bit stereo output with a volume control, on interfaces `n` (control) and
/// `n + 1` (the stream, silent in alternate setting 0). Its endpoint is adaptive: the KVM follows the PC's clock.
fn sound_card(n: u8) -> [u8; 101] {
    const CS_IFACE: u8 = 0x24;
    const CS_ENDPOINT: u8 = 0x25;
    /// Units: the PC's stream → the volume control → the speaker.
    const STREAM: u8 = 1;
    const CONTROL: u8 = 2;
    const SPEAKER: u8 = 3;
    let [m0, m1] = AUDIO_MPS.to_le_bytes();
    let [r0, r1, r2, _] = 48_000u32.to_le_bytes();
    let s = n + 1;
    #[rustfmt::skip]
    let d = [
        9, dt::INTERFACE, n, 0, 0, 1, 1, 0, strings::SOUND,
        9, CS_IFACE, 1, 0x00, 0x01, 9 + 12 + 10 + 9, 0, 1, s,
        12, CS_IFACE, 2, STREAM, 0x01, 0x01, 0, 2, 0x03, 0x00, 0, 0,
        10, CS_IFACE, 6, CONTROL, STREAM, 1, 0x03, 0, 0, 0,
        9, CS_IFACE, 3, SPEAKER, 0x01, 0x03, 0, CONTROL, 0,
        9, dt::INTERFACE, s, 0, 0, 1, 2, 0, strings::SOUND,
        9, dt::INTERFACE, s, 1, 1, 1, 2, 0, strings::SOUND,
        7, CS_IFACE, 1, STREAM, 1, 0x01, 0x00,
        11, CS_IFACE, 2, 1, 2, 2, 16, 1, r0, r1, r2,
        9, dt::ENDPOINT, AUDIO_EP, 0x09, m0, m1, 4, 0, 0,
        7, CS_ENDPOINT, 1, 0, 0, 0, 0,
    ];
    d
}

/// A USB Audio Class 1 microphone: 48 kHz, 16-bit mono, on interfaces `n` and `n + 1` as [`sound_card`]'s. A function of
/// its own, so that either comes and goes without the other. Its endpoint is asynchronous: the KVM sends a sample more or
/// less now and then as its clock runs against the PC's. Volume and mute are the KVM's (`mic-volume`).
fn microphone(n: u8) -> [u8; 91] {
    const CS_IFACE: u8 = 0x24;
    const CS_ENDPOINT: u8 = 0x25;
    const MICROPHONE: u8 = 1;
    const STREAM: u8 = 2;
    let [m0, m1] = MIC_MPS.to_le_bytes();
    let [r0, r1, r2, _] = 48_000u32.to_le_bytes();
    let s = n + 1;
    #[rustfmt::skip]
    let d = [
        9, dt::INTERFACE, n, 0, 0, 1, 1, 0, strings::MIC,
        9, CS_IFACE, 1, 0x00, 0x01, 9 + 12 + 9, 0, 1, s,
        12, CS_IFACE, 2, MICROPHONE, 0x01, 0x02, 0, 1, 0, 0, 0, 0,
        9, CS_IFACE, 3, STREAM, 0x01, 0x01, 0, MICROPHONE, 0,
        9, dt::INTERFACE, s, 0, 0, 1, 2, 0, strings::MIC,
        9, dt::INTERFACE, s, 1, 1, 1, 2, 0, strings::MIC,
        7, CS_IFACE, 1, STREAM, 1, 0x01, 0x00,
        11, CS_IFACE, 2, 1, 1, 2, 16, 1, r0, r1, r2,
        9, dt::ENDPOINT, 0x80 | MIC_EP, 0x05, m0, m1, 4, 0, 0,
        7, CS_ENDPOINT, 1, 0, 0, 0, 0,
    ];
    d
}

/// Builds the descriptor set into `out`; returns its length and the function map.
pub fn build(p: &Params, out: &mut [u8]) -> Result<(usize, Presentation), BuildError> {
    let interval = hs_interval(p.polling);
    let mut cfg = Buf::<1024>::new();
    cfg.put(&[9, dt::CONFIGURATION, 0, 0, 0, 1, 0, 0xA0, 250])?;
    let mut pres = Presentation { identity: p.identity.as_ref().map(|i| i.port), ..Presentation::default() };
    let mut next_iface = 0u8;
    let xinput = p.gamepad == GamepadOut::XInput;
    let own_pointer =
        if p.mouse_abs && p.normalized && p.abs_separate { pointer_ep(p.vial, xinput, p.mic) } else { None };
    let mut ins = MIRROR_EPS.into_iter().filter(|&e| {
        !(p.normalized && e <= 3
            || p.vial && e == VIAL_EP
            || xinput && e == XINPUT_EP
            || p.mic && e == MIC_EP
            || own_pointer == Some(e))
    });
    let mut outs = MIRROR_EPS.into_iter().filter(|&e| !(p.sound && e == AUDIO_EP || xinput && e == XINPUT_EP));
    let mut xinput_ifaces: Vec<u8, MAX_MIRRORS> = Vec::new();
    let mut report_descs: Vec<(u8, &[u8]), MAX_MIRRORS> = Vec::new();

    let mut add_mirror = |m: &MirrorSource, cfg: &mut Buf<1024>, n: u8| -> Result<MirrorMap, BuildError> {
        let mut map = MirrorMap {
            port: m.port,
            src_iface: m.iface.number,
            src_ep_in: m.iface.in_ep().map_or(0, |e| e.address),
            src_ep_out: m.iface.out_ep().map_or(0, |e| e.address),
            f: Function { iface: n, ep_in: 0, ep_out: 0 },
        };
        let start = cfg.n;
        cfg.put(m.iface.raw)?;
        let raw = &mut cfg.b[start..cfg.n];
        let mut pos = 0;
        let mut ifaces_seen = 0;
        while pos + 2 <= raw.len() {
            let len = raw[pos] as usize;
            if len < 2 || pos + len > raw.len() {
                break;
            }
            let d = &mut raw[pos..pos + len];
            match d[1] {
                dt::INTERFACE if len >= 9 => {
                    ifaces_seen += 1;
                    d[2] = n;
                    d[8] = 0; // the source's interface string is not carried over
                }
                dt::ENDPOINT if len >= 7 => {
                    if d[2] & 0x80 != 0 {
                        map.f.ep_in = 0x80 | ins.next().ok_or(BuildError::TooManyEndpoints)?;
                        d[2] = map.f.ep_in;
                    } else {
                        map.f.ep_out = outs.next().ok_or(BuildError::TooManyEndpoints)?;
                        d[2] = map.f.ep_out;
                    }
                    // High-speed interval code; the packet size (≤ 64 for a full-speed source) is kept.
                    d[6] = interval;
                    let mps = (u16::from_le_bytes([d[4], d[5]]) & 0x7FF).min(64);
                    d[4..6].copy_from_slice(&mps.to_le_bytes());
                }
                _ => {}
            }
            pos += len;
        }
        debug_assert_eq!(ifaces_seen, 1);
        // XInput's vendor class descriptor names its endpoints at fixed offsets (6: IN, 13: OUT).
        if m.iface.is_xinput() {
            let mut pos = 0;
            while pos + 2 <= raw.len() {
                let len = raw[pos] as usize;
                if len < 2 {
                    break;
                }
                if raw[pos + 1] == dt::HID && len == 17 {
                    if raw[pos + 6] == map.src_ep_in && map.f.ep_in != 0 {
                        raw[pos + 6] = map.f.ep_in;
                    }
                    if raw[pos + 13] == map.src_ep_out && map.f.ep_out != 0 {
                        raw[pos + 13] = map.f.ep_out;
                    }
                }
                pos += len;
            }
        }
        Ok(map)
    };

    // Identity: the cloned interfaces come first, numbered as on the source.
    if let Some(id) = &p.identity {
        for m in p.mirrors.iter().filter(|m| m.port == id.port) {
            let map = add_mirror(m, &mut cfg, next_iface)?;
            next_iface += 1;
            if m.iface.is_xinput() {
                let _ = xinput_ifaces.push(map.f.iface);
            } else {
                let _ = report_descs.push((map.f.iface, m.report_desc));
            }
            let _ = pres.mirrors.push(map);
        }
    }

    let (mouse_desc, mouse_len) = if p.mouse_abs && own_pointer.is_none() {
        (normalized::MOUSE_ABS_DESC, normalized::MOUSE_ABS_LEN)
    } else {
        (normalized::MOUSE_DESC, normalized::MOUSE_LEN)
    };
    pres.mouse_abs = p.mouse_abs && p.normalized;
    pres.gamepad = match p.gamepad {
        GamepadOut::Hid if !p.normalized => GamepadOut::Off,
        g => g,
    };
    let nkro_desc: &[u8] =
        if pres.gamepad == GamepadOut::Hid { &normalized::NKRO_PAD_DESC } else { normalized::NKRO_DESC };
    let kvm = [
        (normalized::BOOT_KEYBOARD_DESC, 1, 1, normalized::BOOT_KEYBOARD_LEN, 0u8, 0u8),
        (mouse_desc, 1, 2, mouse_len, 0, 0),
        (nkro_desc, 0, 0, 64, 0, 0),
        (normalized::CONTROL_DESC, 0, 0, normalized::CONTROL_LEN, 4, strings::CONTROL),
    ];
    // (index into `kvm`, interface number)
    let mut kvm_ifaces: Vec<(usize, u8), 4> = Vec::new();
    for (k, (rd, sub, proto, mps, out_ep, string)) in kvm.iter().enumerate() {
        if k < 3 && !p.normalized {
            continue;
        }
        let n = next_iface;
        let _ = kvm_ifaces.push((k, n));
        next_iface += 1;
        let ep = (k + 1) as u8;
        let eps = if *out_ep != 0 { 2 } else { 1 };
        cfg.put(&interface(n, eps, 3, *sub, *proto, *string))?;
        cfg.put(&hid(rd.len()))?;
        let ep_interval = if k == 3 { 4 } else { interval };
        cfg.put(&endpoint(0x80 | ep, *mps as u16, ep_interval))?;
        if *out_ep != 0 {
            cfg.put(&endpoint(*out_ep, *mps as u16, ep_interval))?;
        }
        let f = Function { iface: n, ep_in: 0x80 | ep, ep_out: *out_ep };
        match k {
            0 => pres.boot_keyboard = f,
            1 => pres.mouse = f,
            2 => pres.nkro = f,
            _ => pres.control = f,
        }
    }
    if p.vial {
        let n = next_iface;
        next_iface += 1;
        cfg.put(&interface(n, 1, 3, 0, 0, strings::VIAL))?;
        cfg.put(&hid(kvm_map::REPORT_DESC.len()))?;
        cfg.put(&endpoint(0x80 | VIAL_EP, kvm_map::REPORT_LEN as u16, interval))?;
        pres.vial = Some(Function { iface: n, ep_in: 0x80 | VIAL_EP, ep_out: 0 });
    }
    if xinput {
        // As a wired Xbox 360 pad: the interface, its vendor class descriptor (naming its endpoints at offsets 6 and
        // 13), IN and OUT; Windows takes it by the compat ID "XUSB10" below.
        let n = next_iface;
        next_iface += 1;
        let (ep_in, ep_out) = (0x80 | XINPUT_EP, XINPUT_EP);
        cfg.put(&interface(n, 2, 0xFF, 0x5D, 0x01, 0))?;
        cfg.put(&[17, 0x21, 0x00, 0x01, 0x01, 0x25, ep_in, 0x14, 0, 0, 0, 0, 0x13, ep_out, 0x08, 0, 0])?;
        cfg.put(&endpoint(ep_in, 32, interval))?;
        cfg.put(&endpoint(ep_out, 32, interval))?;
        pres.xinput = Some(Function { iface: n, ep_in, ep_out });
        let _ = xinput_ifaces.push(n);
    }
    if let Some(ep) = own_pointer {
        let n = next_iface;
        next_iface += 1;
        cfg.put(&interface(n, 1, 3, 0, 0, 0))?;
        cfg.put(&hid(normalized::POINTER_DESC.len()))?;
        cfg.put(&endpoint(0x80 | ep, normalized::MOUSE_ABS_LEN as u16, interval))?;
        pres.pointer = Some(Function { iface: n, ep_in: 0x80 | ep, ep_out: 0 });
    }

    for m in p.mirrors.iter().filter(|m| p.identity.as_ref().is_none_or(|id| id.port != m.port)) {
        let map = add_mirror(m, &mut cfg, next_iface)?;
        next_iface += 1;
        if m.iface.is_xinput() {
            let _ = xinput_ifaces.push(map.f.iface);
        } else {
            let _ = report_descs.push((map.f.iface, m.report_desc));
        }
        pres.mirrors.push(map).map_err(|_| BuildError::TooManyEndpoints)?;
    }

    if p.sound {
        cfg.put(&sound_card(next_iface))?;
        pres.sound = Some(next_iface);
        next_iface += 2;
    }
    if p.mic {
        cfg.put(&microphone(next_iface))?;
        pres.mic = Some(next_iface);
        next_iface += 2;
    }

    let total = cfg.n as u16;
    let c = cfg.data();
    c[2..4].copy_from_slice(&total.to_le_bytes());
    c[4] = next_iface;

    // Device descriptor.
    let (manufacturer, product, serial) = match &p.identity {
        Some(id) => (id.manufacturer, id.product, id.serial),
        None => ("OpenDynKVM", "OpenDynKVM", p.serial),
    };
    let mut dev = DeviceDesc {
        usb: 0x0200,
        max_packet0: 64,
        vid: KVM_VID,
        pid: KVM_PID,
        bcd: KVM_BCD,
        i_manufacturer: strings::MANUFACTURER,
        i_product: strings::PRODUCT,
        i_serial: strings::SERIAL,
        configurations: 1,
        ..DeviceDesc::default()
    };
    if let Some(id) = &p.identity {
        dev.vid = id.device.vid;
        dev.pid = id.device.pid;
        dev.bcd = id.device.bcd;
        dev.i_manufacturer = if manufacturer.is_empty() { 0 } else { strings::MANUFACTURER };
        dev.i_product = if product.is_empty() { 0 } else { strings::PRODUCT };
        dev.i_serial = if serial.is_empty() { 0 } else { strings::SERIAL };
    }

    let flags = if p.identity.is_some() { descset::flags::IDENTITY } else { 0 };
    let mut w = descset::Writer::new(out, flags)?;
    w.record(tag::DEVICE, 0, &dev.encode())?;
    w.record(tag::CONFIG, 0, &cfg.b[..cfg.n])?;
    w.record(tag::STRING, 0, &[4, dt::STRING, 0x09, 0x04])?;
    let mut sbuf = [0u8; 256];
    for (idx, s) in [
        (strings::MANUFACTURER, manufacturer),
        (strings::PRODUCT, product),
        (strings::SERIAL, serial),
        (strings::CONTROL, INTERFACE_STRING),
        (strings::VIAL, if pres.vial.is_some() { VIAL_INTERFACE_STRING } else { "" }),
        (strings::SOUND, if p.sound { SOUND_STRING } else { "" }),
        (strings::MIC, if p.mic { MIC_STRING } else { "" }),
    ] {
        if !s.is_empty() {
            let n = encode_string(s, &mut sbuf);
            w.record(tag::STRING, idx, &sbuf[..n])?;
        }
    }
    for &(k, n) in &kvm_ifaces {
        w.record(tag::HID_REPORT, n, kvm[k].0)?;
        let extra = match k {
            0 => ifl::BOOT_KEYBOARD,
            1 => ifl::BOOT_MOUSE,
            _ => 0,
        };
        w.record(tag::IFACE, n, &[ifl::LOCAL_HID | extra])?;
    }
    if let Some(v) = pres.vial {
        w.record(tag::HID_REPORT, v.iface, kvm_map::REPORT_DESC)?;
        w.record(tag::IFACE, v.iface, &[ifl::LOCAL_HID])?;
    }
    if let Some(f) = pres.pointer {
        w.record(tag::HID_REPORT, f.iface, normalized::POINTER_DESC)?;
        w.record(tag::IFACE, f.iface, &[ifl::LOCAL_HID])?;
    }
    if let Some(n) = pres.sound {
        w.record(tag::IFACE, n, &[ifl::AUDIO])?;
    }
    for (n, rd) in &report_descs {
        w.record(tag::HID_REPORT, *n, rd)?;
        w.record(tag::IFACE, *n, &[ifl::FORWARD])?;
    }
    if !xinput_ifaces.is_empty() {
        for n in &xinput_ifaces {
            w.record(tag::IFACE, *n, &[ifl::FORWARD])?;
        }
        // "MSFT100" + vendor code: Windows then asks for the compat IDs with that vendor request.
        let mut os = [0u8; 18];
        os[0] = 18;
        os[1] = dt::STRING;
        for (i, c) in "MSFT100".encode_utf16().enumerate() {
            os[2 + 2 * i..4 + 2 * i].copy_from_slice(&c.to_le_bytes());
        }
        os[16] = MSOS_VENDOR_CODE;
        w.record(tag::STRING, 0xEE, &os)?;
        let count = xinput_ifaces.len();
        let len = 16 + 24 * count;
        let rec = w.record_with(tag::MSOS10_COMPAT, MSOS_VENDOR_CODE, len)?;
        rec.fill(0);
        rec[0..4].copy_from_slice(&(len as u32).to_le_bytes());
        rec[4..6].copy_from_slice(&0x0100u16.to_le_bytes());
        rec[6..8].copy_from_slice(&0x0004u16.to_le_bytes());
        rec[8] = count as u8;
        for (i, n) in xinput_ifaces.iter().enumerate() {
            let f = &mut rec[16 + 24 * i..16 + 24 * (i + 1)];
            f[0] = *n;
            f[1] = 0x01;
            f[2..8].copy_from_slice(b"XUSB10");
        }
    }
    let len = w.finish().len();
    Ok((len, pres))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usbdesc::fixtures::*;
    use crate::usbdesc::{decode_string, parse_config};
    use kvm_proto::descset::DescSet;

    const RD: &[u8] = &[0x05, 0x01, 0x09, 0x02, 0xA1, 0x01, 0xC0];

    #[test]
    fn plain_kvm_device() {
        let mut out = [0u8; 4096];
        let (n, pres) = build(
            &Params {
                polling: Polling::Us125,
                serial: "KVM0001",
                mirrors: &[],
                identity: None,
                vial: false,
                normalized: true,
                mouse_abs: false,
                abs_separate: false,
                gamepad: GamepadOut::Off,
                sound: false,
                mic: false,
            },
            &mut out,
        )
        .unwrap();
        let set = DescSet::parse(&out[..n]).unwrap();
        let dev = DeviceDesc::parse(set.device().unwrap()).unwrap();
        assert_eq!((dev.vid, dev.pid), (KVM_VID, KVM_PID));
        let cfg = parse_config(set.config().unwrap()).unwrap();
        assert_eq!(cfg.interfaces.len(), 4);
        assert_eq!(cfg.interfaces[0].in_ep().unwrap().interval, 1);
        assert_eq!(cfg.interfaces[3].out_ep().unwrap().address, 0x04);
        assert_eq!((pres.boot_keyboard.ep_in, pres.mouse.ep_in, pres.nkro.ep_in), (0x81, 0x82, 0x83));
        assert_eq!(pres.control, Function { iface: 3, ep_in: 0x84, ep_out: 0x04 });
        assert_eq!(set.iface_flags(0), ifl::LOCAL_HID | ifl::BOOT_KEYBOARD);
        assert_eq!(set.find(tag::HID_REPORT, 3), Some(normalized::CONTROL_DESC));
        let s = decode_string::<32>(set.find(tag::STRING, strings::CONTROL).unwrap());
        assert_eq!(s.as_str(), INTERFACE_STRING);
        assert_eq!(cfg.interfaces[3].i_interface, strings::CONTROL);
    }

    #[test]
    fn identity_mirror_comes_first_and_xinput_gets_compat_id() {
        let mouse = parse_config(GAMING_MOUSE_CONFIG).unwrap();
        let pad = parse_config(XINPUT_CONFIG).unwrap();
        let mirrors = [
            MirrorSource { port: Port::Mouse, iface: &mouse.interfaces[0], report_desc: RD },
            MirrorSource { port: Port::Mouse, iface: &mouse.interfaces[1], report_desc: RD },
            MirrorSource { port: Port::Aux2, iface: &pad.interfaces[0], report_desc: &[] },
        ];
        let identity = IdentitySource {
            port: Port::Mouse,
            device: DeviceDesc { vid: 0x046D, pid: 0xC08B, bcd: 0x2703, ..Default::default() },
            manufacturer: "Example",
            product: "Gaming mouse",
            serial: "",
        };
        let mut out = [0u8; 4096];
        let params = Params {
            polling: Polling::Ms1,
            serial: "x",
            mirrors: &mirrors,
            identity: Some(identity),
            vial: false,
            normalized: true,
            mouse_abs: false,
            abs_separate: false,
            gamepad: GamepadOut::Off,
            sound: false,
            mic: false,
        };
        let (n, pres) = build(&params, &mut out).unwrap();
        let set = DescSet::parse(&out[..n]).unwrap();
        let dev = DeviceDesc::parse(set.device().unwrap()).unwrap();
        assert_eq!((dev.vid, dev.pid, dev.i_serial), (0x046D, 0xC08B, 0));
        let cfg = parse_config(set.config().unwrap()).unwrap();
        let nums: std::vec::Vec<_> = cfg.interfaces.iter().map(|i| (i.number, i.class)).collect();
        assert_eq!(nums, [(0, 3), (1, 3), (2, 3), (3, 3), (4, 3), (5, 3), (6, 0xFF)]);
        assert_eq!(pres.mirrors[0].f, Function { iface: 0, ep_in: 0x85, ep_out: 0 });
        assert_eq!(pres.mirrors[1].f, Function { iface: 1, ep_in: 0x86, ep_out: 0x05 });
        assert_eq!(pres.mirrors[2].f, Function { iface: 6, ep_in: 0x87, ep_out: 0x06 });
        assert_eq!(pres.control.iface, 5);
        assert_eq!(cfg.interfaces[1].in_ep().unwrap().interval, 4);
        assert_eq!(set.iface_flags(1), ifl::FORWARD);
        assert_eq!(set.find(tag::HID_REPORT, 0), Some(RD));
        // XInput class descriptor endpoints were renumbered with the endpoints.
        let x = &cfg.interfaces[6].raw;
        assert_eq!((x[9 + 6], x[9 + 13]), (0x87, 0x06));
        let compat = set.find(tag::MSOS10_COMPAT, MSOS_VENDOR_CODE).unwrap();
        assert_eq!((compat[16], &compat[18..24]), (6, &b"XUSB10"[..]));
        assert_eq!(set.find(tag::STRING, 0xEE).unwrap()[16], MSOS_VENDOR_CODE);
    }

    #[test]
    fn vial_interface_takes_the_last_in_endpoint() {
        let mouse = parse_config(GAMING_MOUSE_CONFIG).unwrap();
        let m = |i| MirrorSource { port: Port::Aux2, iface: &mouse.interfaces[i], report_desc: RD };
        let two = [m(0), m(1)];
        let three = [m(0), m(1), m(0)];
        let params = |mirrors| Params {
            polling: Polling::Us125,
            serial: "",
            mirrors,
            identity: None,
            vial: true,
            normalized: true,
            mouse_abs: false,
            abs_separate: false,
            gamepad: GamepadOut::Off,
            sound: false,
            mic: false,
        };
        let mut out = [0u8; 4096];
        let (n, pres) = build(&params(&two), &mut out).unwrap();
        let set = DescSet::parse(&out[..n]).unwrap();
        assert_eq!(pres.vial, Some(Function { iface: 4, ep_in: 0x87, ep_out: 0 }));
        assert_eq!((pres.mirrors[0].f.ep_in, pres.mirrors[1].f.ep_in), (0x85, 0x86));
        assert_eq!(pres.role_of_iface(4), Some(Role::Vial));
        assert_eq!(set.find(tag::HID_REPORT, 4), Some(kvm_map::REPORT_DESC));
        assert_eq!(set.iface_flags(4), ifl::LOCAL_HID);
        let cfg = parse_config(set.config().unwrap()).unwrap();
        assert_eq!(cfg.interfaces[4].in_ep().unwrap().max_packet, 32);
        assert!(cfg.interfaces[4].out_ep().is_none());
        // Named, for the udev rule that lets the browser open it.
        assert_eq!(cfg.interfaces[4].i_interface, strings::VIAL);
        let name = decode_string::<32>(set.find(tag::STRING, strings::VIAL).unwrap());
        assert_eq!(name.as_str(), kvm_proto::ctrl::VIAL_INTERFACE_STRING);
        // A third mirror no longer fits.
        let mut out2 = [0u8; 4096];
        assert_eq!(build(&params(&three), &mut out2).err(), Some(BuildError::TooManyEndpoints));
    }

    #[test]
    fn without_the_normalized_interfaces_mirrors_take_ep1_to_ep3() {
        let dev = parse_config(GAMING_MOUSE_CONFIG).unwrap();
        let m = |port, i| MirrorSource { port, iface: &dev.interfaces[i], report_desc: RD };
        let four = [m(Port::Keyboard, 0), m(Port::Keyboard, 1), m(Port::Mouse, 0), m(Port::Mouse, 1)];
        let params = |vial| Params {
            polling: Polling::Us125,
            serial: "",
            mirrors: &four,
            identity: None,
            vial,
            normalized: false,
            mouse_abs: true,
            abs_separate: false,
            gamepad: GamepadOut::Off,
            sound: false,
            mic: false,
        };
        let mut out = [0u8; 4096];
        let (n, pres) = build(&params(false), &mut out).unwrap();
        let set = DescSet::parse(&out[..n]).unwrap();
        let cfg = parse_config(set.config().unwrap()).unwrap();
        assert_eq!(cfg.interfaces.len(), 5);
        assert_eq!(pres.control, Function { iface: 0, ep_in: 0x84, ep_out: 0x04 });
        assert_eq!(set.find(tag::HID_REPORT, 0), Some(normalized::CONTROL_DESC));
        assert_eq!((pres.boot_keyboard.ep_in, pres.mouse.ep_in, pres.nkro.ep_in), (0, 0, 0));
        let eps: std::vec::Vec<_> = pres.mirrors.iter().map(|m| (m.f.ep_in, m.f.ep_out)).collect();
        assert_eq!(eps, [(0x85, 0), (0x86, 0x05), (0x87, 0), (0x81, 0x06)]);
        // Interface 0 is the control interface, not the boot keyboard that isn't there.
        assert_eq!(pres.role_of_iface(0), Some(Role::Control));
        // With Vial, EP7 IN is its own.
        let (_, pres) = build(&params(true), &mut [0u8; 4096]).unwrap();
        let eps: std::vec::Vec<_> = pres.mirrors.iter().map(|m| m.f.ep_in).collect();
        assert_eq!(eps, [0x85, 0x86, 0x81, 0x82]);
        assert_eq!(pres.vial.map(|v| v.ep_in), Some(0x87));
        // No mouse interface: no absolute pointer either.
        assert!(!pres.mouse_abs);
    }

    #[test]
    fn the_absolute_pointer_changes_the_mouse_interface_only() {
        let params = |mouse_abs| Params {
            polling: Polling::Us125,
            serial: "KVM0001",
            mirrors: &[],
            identity: None,
            vial: false,
            normalized: true,
            mouse_abs,
            abs_separate: false,
            gamepad: GamepadOut::Off,
            sound: false,
            mic: false,
        };
        let mut plain = [0u8; 4096];
        let (n0, p0) = build(&params(false), &mut plain).unwrap();
        let mut out = [0u8; 4096];
        let (n, pres) = build(&params(true), &mut out).unwrap();
        assert!(pres.mouse_abs && !p0.mouse_abs);
        assert_eq!((pres.mouse, pres.nkro, pres.control), (p0.mouse, p0.nkro, p0.control));
        let set = DescSet::parse(&out[..n]).unwrap();
        assert_eq!(set.find(tag::HID_REPORT, 1), Some(normalized::MOUSE_ABS_DESC));
        assert_eq!(set.iface_flags(1), ifl::LOCAL_HID | ifl::BOOT_MOUSE);
        let cfg = parse_config(set.config().unwrap()).unwrap();
        assert_eq!(cfg.interfaces[1].in_ep().unwrap().max_packet as usize, normalized::MOUSE_ABS_LEN);
        assert_ne!(&out[..n], &plain[..n0]);
    }

    #[test]
    fn the_absolute_pointer_on_an_interface_of_its_own_leaves_the_mouse_plain() {
        let dev = parse_config(GAMING_MOUSE_CONFIG).unwrap();
        let m = |i| MirrorSource { port: Port::Aux1, iface: &dev.interfaces[i], report_desc: RD };
        let two = [m(0), m(1)];
        let params = |mirrors, vial, gamepad, mic| Params {
            polling: Polling::Us125,
            serial: "KVM0001",
            mirrors,
            identity: None,
            vial,
            normalized: true,
            mouse_abs: true,
            abs_separate: true,
            gamepad,
            sound: false,
            mic,
        };
        let mut out = [0u8; 4096];
        let (n, pres) = build(&params(&two, false, GamepadOut::Off, false), &mut out).unwrap();
        let f = Function { iface: 4, ep_in: 0x87, ep_out: 0 };
        assert!(pres.mouse_abs);
        assert_eq!(pres.pointer, Some(f));
        assert_eq!(pres.role_of_iface(4), Some(Role::Pointer));
        let set = DescSet::parse(&out[..n]).unwrap();
        // Interface 1 is the mouse the KVM has without an absolute pointer.
        assert_eq!(set.find(tag::HID_REPORT, 1), Some(normalized::MOUSE_DESC));
        assert_eq!(set.iface_flags(1), ifl::LOCAL_HID | ifl::BOOT_MOUSE);
        assert_eq!(set.find(tag::HID_REPORT, 4), Some(normalized::POINTER_DESC));
        assert_eq!(set.iface_flags(4), ifl::LOCAL_HID);
        let cfg = parse_config(set.config().unwrap()).unwrap();
        assert_eq!(cfg.interfaces[1].in_ep().unwrap().max_packet as usize, normalized::MOUSE_LEN);
        let ep = cfg.interfaces[4].in_ep().unwrap();
        assert_eq!((ep.address, ep.max_packet as usize), (0x87, normalized::MOUSE_ABS_LEN));
        // The mirrors get the other two.
        let eps: std::vec::Vec<_> = pres.mirrors.iter().map(|m| m.f.ep_in).collect();
        assert_eq!(eps, [0x85, 0x86]);
        assert_eq!(pres.endpoints_used(), (7, 2));
        // It takes the last endpoint the others leave, and shares the mouse interface when they leave none.
        let ep = |vial, gamepad, mic| {
            let (_, p) = build(&params(&[], vial, gamepad, mic), &mut [0u8; 4096]).unwrap();
            assert!(p.mouse_abs);
            p.pointer.map(|f| f.ep_in)
        };
        assert_eq!(ep(true, GamepadOut::Off, false), Some(0x86));
        assert_eq!(ep(true, GamepadOut::XInput, false), Some(0x85));
        assert_eq!(ep(false, GamepadOut::XInput, true), Some(0x87));
        assert_eq!(ep(true, GamepadOut::XInput, true), None);
        // No absolute pointer, no interface for it.
        let off = Params { mouse_abs: false, ..params(&[], false, GamepadOut::Off, false) };
        assert_eq!(build(&off, &mut [0u8; 4096]).unwrap().1.pointer, None);
    }

    #[test]
    fn the_sound_card_comes_after_the_rest_and_changes_nothing_else() {
        let mouse = parse_config(GAMING_MOUSE_CONFIG).unwrap();
        let mirrors = [MirrorSource { port: Port::Mouse, iface: &mouse.interfaces[1], report_desc: RD }];
        let params = |sound| Params {
            polling: Polling::Us125,
            serial: "",
            mirrors: &mirrors,
            identity: None,
            vial: true,
            normalized: true,
            mouse_abs: false,
            abs_separate: false,
            gamepad: GamepadOut::Off,
            sound,
            mic: false,
        };
        let (mut a, mut b) = ([0u8; 4096], [0u8; 4096]);
        let (na, without) = build(&params(false), &mut a).unwrap();
        let (nb, with) = build(&params(true), &mut b).unwrap();
        assert_eq!(Presentation { sound: None, ..with.clone() }, without);
        let (a, b) = (DescSet::parse(&a[..na]).unwrap(), DescSet::parse(&b[..nb]).unwrap());
        let (ca, cb) = (a.config().unwrap(), b.config().unwrap());
        assert_eq!(ca[9..], cb[9..ca.len()]);
        let n = with.sound.unwrap();
        assert_eq!((n, cb[4]), (ca[4], ca[4] + 2));
        assert_eq!(cb[ca.len()..], sound_card(n));
        assert_eq!(u16::from_le_bytes([cb[2], cb[3]]) as usize, cb.len());
        assert_eq!(b.iface_flags(n), ifl::AUDIO);
        assert_eq!(decode_string::<32>(b.find(tag::STRING, strings::SOUND).unwrap()).as_str(), SOUND_STRING);
        // Its own descriptors add up, and the KVM's own parser takes it for the sound card it looks for in others.
        let mut at = 0;
        while at < sound_card(n).len() {
            at += sound_card(n)[at] as usize;
        }
        assert_eq!(at, sound_card(n).len());
        let card = kvm_audio::uac1::find(cb).unwrap();
        assert_eq!((card.playback.ep, card.capture.is_none()), (AUDIO_EP, true));
    }

    #[test]
    fn the_microphone_takes_ep5_and_the_sound_card_ep3() {
        let mouse = parse_config(GAMING_MOUSE_CONFIG).unwrap();
        // Interface 1 has an IN and an OUT endpoint.
        let mirror = || MirrorSource { port: Port::Mouse, iface: &mouse.interfaces[1], report_desc: RD };
        let eps = |sound, mic, mirrors: &[MirrorSource]| {
            let mut out = [0u8; 4096];
            let p = Params {
                polling: Polling::Us125,
                serial: "",
                mirrors,
                identity: None,
                vial: false,
                normalized: false,
                mouse_abs: false,
                abs_separate: false,
                gamepad: GamepadOut::Off,
                sound,
                mic,
            };
            let (n, pres) = build(&p, &mut out)?;
            let set = DescSet::parse(&out[..n]).unwrap();
            let cfg = set.config().unwrap().to_vec();
            if let Some(n) = pres.mic {
                assert_eq!(cfg[cfg.len() - 91..], microphone(n));
                assert_eq!((cfg[4], u16::from_le_bytes([cfg[2], cfg[3]]) as usize), (n + 2, cfg.len()));
                let (mut at, d) = (0, microphone(n));
                while at < d.len() {
                    at += d[at] as usize;
                }
                assert_eq!(at, d.len());
                assert_eq!(decode_string::<32>(set.find(tag::STRING, strings::MIC).unwrap()).as_str(), MIC_STRING);
            }
            if sound && mic {
                let card = kvm_audio::uac1::find(&cfg).unwrap();
                let c = card.capture.unwrap();
                assert_eq!((card.playback.ep, c.ep, c.channels, c.max_packet), (AUDIO_EP, 0x80 | MIC_EP, 1, MIC_MPS));
            }
            Ok::<_, BuildError>(
                pres.mirrors.iter().map(|m| (m.f.ep_in & 0x7F, m.f.ep_out)).collect::<std::vec::Vec<_>>(),
            )
        };
        let six = [mirror(), mirror(), mirror(), mirror(), mirror(), mirror()];
        assert_eq!(eps(false, false, &six).unwrap(), [(5, 5), (6, 6), (7, 7), (1, 1), (2, 2), (3, 3)]);
        assert_eq!(eps(true, true, &six[..5]).unwrap(), [(6, 5), (7, 6), (1, 7), (2, 1), (3, 2)]);
        assert!(eps(false, true, &six).is_err() && eps(true, false, &six).is_err());
    }

    #[test]
    fn too_many_mirrors_is_an_error() {
        let mouse = parse_config(GAMING_MOUSE_CONFIG).unwrap();
        let m = |i| MirrorSource { port: Port::Aux2, iface: &mouse.interfaces[i], report_desc: RD };
        let mirrors = [m(0), m(1), m(0), m(1)];
        let mut out = [0u8; 4096];
        let r = build(
            &Params {
                polling: Polling::Us125,
                serial: "",
                mirrors: &mirrors,
                identity: None,
                vial: false,
                normalized: true,
                mouse_abs: false,
                abs_separate: false,
                gamepad: GamepadOut::Off,
                sound: false,
                mic: false,
            },
            &mut out,
        );
        assert_eq!(r.err(), Some(BuildError::TooManyEndpoints));
    }
}
