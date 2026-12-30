//! Link messages (software.md §6.3). The first byte is the type.
//!
//! Each AT32F405 runs two USB controllers ([`Dev`]): OTGHS1, the high-speed device behind its PC's hub (PC1 / PC2),
//! and OTGFS1 on a middle rear port (PC3 / PC4, boards from 0.21.0), which is a full-speed device for a PC or a host
//! for a LINK box chain ([`PortMode`]). Every message about a USB device names which.

use super::frame::MAX_MSG;
use crate::wire::{Reader, WireError, Writer, wire_enum};

pub mod ty {
    pub const HELLO: u8 = 0x01;
    /// 0x11–0x17: endpoint data of OTGHS1 ([`super::Dev::Hs`]), endpoint number = type − 0x10.
    pub const REPORT_HS: u8 = 0x10;
    /// 0x19–0x1F: endpoint data of OTGFS1 ([`super::Dev::Fs`]), endpoint number = type − 0x18.
    pub const REPORT_FS: u8 = 0x18;
    pub const DESC_BEGIN: u8 = 0x20;
    pub const DESC_DATA: u8 = 0x21;
    pub const DESC_COMMIT: u8 = 0x22;
    pub const CTRL_REQUEST: u8 = 0x30;
    pub const CTRL_REPLY: u8 = 0x31;
    pub const SET_REPORT: u8 = 0x32;
    pub const PROTOCOL_CHANGED: u8 = 0x33;
    /// Sound the PC plays: OTGHS1's, then OTGFS1's.
    pub const AUDIO_HS: u8 = 0x34;
    pub const AUDIO_FS: u8 = 0x35;
    pub const VOLUME: u8 = 0x36;
    pub const COMMAND: u8 = 0x40;
    pub const PORT_MODE: u8 = 0x41;
    pub const STATUS: u8 = 0x50;
    pub const PORT_STATUS: u8 = 0x51;
    pub const PORT_EVENT: u8 = 0x52;
    pub const BOX_REPORT: u8 = 0x60;
}

/// Largest payload of each fragmented message.
pub const REPORT_MAX: usize = MAX_MSG - 1;
pub const DESC_CHUNK: usize = MAX_MSG - 3;
pub const CTRL_REQUEST_CHUNK: usize = MAX_MSG - 13;
pub const CTRL_REPLY_CHUNK: usize = MAX_MSG - 8;
pub const SET_REPORT_MAX: usize = MAX_MSG - 5;
/// A `BoxReport` carries one whole HID report of the LINK interface (`ext::usb::REPORT_LEN`).
pub const BOX_REPORT_LEN: usize = 64;
/// Most sound in one `Audio`: 16 frames of 16-bit stereo, a third of a millisecond.
pub const AUDIO_CHUNK: usize = 64;

/// `Hello.role` values.
pub mod role {
    pub const RP2354B: u8 = 0;
    pub const PC1: u8 = 1;
    pub const PC2: u8 = 2;
}

/// `Hello.flags` bits.
pub mod hello_flags {
    /// The AT32F405's 12 MHz crystal didn't start: it runs on its internal oscillator, without USB.
    pub const NO_CRYSTAL: u8 = 1 << 0;
}

wire_enum! {
    /// Which of the AT32F405's two USB controllers.
    pub enum Dev {
        /// OTGHS1: the high-speed device behind the PC hub (PC1 on AT32F405 #1, PC2 on #2).
        Hs = 0,
        /// OTGFS1: the full-speed middle rear port (PC3 on #1, PC4 on #2), boards from 0.21.0.
        Fs = 1,
    }
}

wire_enum! {
    pub enum CtrlStatus { Ok = 0, Stall = 1 }
}

wire_enum! {
    pub enum Command {
        /// Connect the D+ pull-up (after a descriptor set is in place).
        Attach = 1,
        /// Soft-disconnect from the PC.
        Detach = 2,
        /// Signal remote wakeup if the PC allowed it.
        RemoteWakeup = 3,
        /// Pulse the PC hub's RESET_N (recovery). The chip's, not a device's: `dev` is ignored.
        HubReset = 4,
        /// Send a `Status` and a `PortStatus` now. `dev` is ignored.
        RequestStatus = 5,
    }
}

wire_enum! {
    pub enum UsbState {
        /// No VBUS from the PC.
        Unpowered = 0,
        /// VBUS present, not (yet) reset by the hub.
        Powered = 1,
        Default = 2,
        Addressed = 3,
        Configured = 4,
        Suspended = 5,
        /// Soft-disconnected (no descriptor set yet, or swapping sets).
        Detached = 6,
    }
}

wire_enum! {
    pub enum UsbSpeed { Unknown = 0, Full = 1, High = 2 }
}

wire_enum! {
    /// What the RP2354B wants of the middle port (OTGFS1); it decides from the port's CC state (scratch/4USB.md §3.3).
    pub enum PortMode {
        /// Nothing attached: the controller off, D+/D− released.
        Off = 0,
        /// A PC: a full-speed device serving the descriptor set.
        Device = 1,
        /// The KVM is the source and the partner a sink: a USB host, for a LINK box.
        Host = 2,
        /// The partner is a source (a PC, a charger, a powered box): a device for 300 ms, and without a bus reset in
        /// that time one host probe. Ends in a [`PortEvent`] and the mode it names.
        Discover = 3,
    }
}

wire_enum! {
    /// What the controller is at the moment.
    pub enum PortRole { Off = 0, Device = 1, Host = 2 }
}

wire_enum! {
    /// The device on the middle port when it is a host.
    pub enum Attached { Nothing = 0, LinkBox = 1, Foreign = 2 }
}

wire_enum! {
    /// AT32F405 → RP2354B: what the middle port found.
    pub enum PortEvent {
        /// `Discover`: a bus reset within the window, so a PC. The port stays a device (as `Device`).
        Pc = 1,
        /// A LINK device enumerated (`Host`, or `Discover`'s probe): `BoxReport`s flow from now on. The port stays a
        /// host (as `Host`); after a `Discover` the RP2354B swaps the CC role so that the KVM sources.
        LinkBox = 2,
        /// A device that isn't a LINK device enumerated: left alone, the port stays a host.
        Foreign = 3,
        /// `Discover`: neither a bus reset nor a device (a charger, a PC asleep). Back to a device with its pull-up,
        /// so a PC that wakes later finds the KVM (as `Device`).
        Nothing = 4,
        /// Host: the device went away.
        Gone = 5,
    }
}

/// AT32F405 → RP2354B status of the chip and its OTGHS1 device (software.md §5.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Status {
    pub usb_state: UsbState,
    pub speed: UsbSpeed,
    pub vbus_mv: u16,
    pub cc1_mv: u16,
    pub cc2_mv: u16,
    pub frame: u16,
    /// Bus resets seen since boot.
    pub resets: u16,
    /// CRC-32 of the active descriptor set (0 = none).
    pub desc_crc: u32,
    /// The PC enabled remote wakeup (SET_FEATURE DEVICE_REMOTE_WAKEUP), so a key press may wake it from sleep.
    pub wake_enabled: bool,
    /// The AT32F405's supply (the board's 3.3 V), measured against its 1.20 V reference (VINTRV, ±3.3 %).
    pub vdda_mv: Option<u16>,
    /// The AT32F405's die temperature in tenths of a °C (its sensor's offset varies by up to 20 °C between chips).
    pub temp_dc: Option<i16>,
    /// The lowest of the PC's 5 V since the last status, sampled every millisecond: catches dips the 100 ms reading
    /// misses.
    pub vbus_min_mv: u16,
}

/// `Status.vdda_mv` and `temp_dc` on the wire when unknown.
const NO_VDDA: u16 = 0;
const NO_TEMP: i16 = i16::MIN;

/// AT32F405 → RP2354B status of the middle port (OTGFS1), every 100 ms and on change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct PortStatus {
    /// The mode the RP2354B asked for last (after a `Discover`: the mode its [`PortEvent`] named).
    pub mode: PortMode,
    pub role: PortRole,
    /// The sink gate (PB5) holds the port's power input invalid at its TPS2121.
    pub sink_held: bool,
    /// Device role: the PC's view, as in [`Status`].
    pub usb_state: UsbState,
    pub resets: u16,
    pub frame: u16,
    pub desc_crc: u32,
    pub wake_enabled: bool,
    /// Host role: what is attached.
    pub attached: Attached,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum LinkMsg<'a> {
    Hello {
        proto: u8,
        fw_version: u32,
        role: u8,
        /// [`hello_flags`] bits.
        flags: u8,
    },
    /// RP → AT: a report for IN endpoint `ep` of `dev`. AT → RP: data received on OUT endpoint `ep` of `dev`.
    Report {
        dev: Dev,
        ep: u8,
        data: &'a [u8],
    },
    /// The descriptor set; both devices of the chip serve the same one.
    DescBegin {
        total_len: u16,
        crc32: u32,
    },
    DescData {
        offset: u16,
        data: &'a [u8],
    },
    DescCommit,
    /// A forwarded control request; requests with an OUT data stage arrive in fragments of
    /// [`CTRL_REQUEST_CHUNK`] bytes, each repeating `dev`, `tag` and `setup`.
    CtrlRequest {
        dev: Dev,
        tag: u8,
        setup: [u8; 8],
        offset: u16,
        data: &'a [u8],
    },
    /// The answer to `CtrlRequest` `tag` of `dev`; an IN data stage arrives in fragments of [`CTRL_REPLY_CHUNK`]
    /// bytes.
    CtrlReply {
        dev: Dev,
        tag: u8,
        status: CtrlStatus,
        total_len: u16,
        offset: u16,
        data: &'a [u8],
    },
    SetReport {
        dev: Dev,
        iface: u8,
        report_type: u8,
        report_id: u8,
        data: &'a [u8],
    },
    ProtocolChanged {
        dev: Dev,
        iface: u8,
        protocol: u8,
    },
    Command {
        dev: Dev,
        cmd: Command,
    },
    /// RP → AT: the middle port's mode, and whether its sink gate holds the port's power input off.
    PortMode {
        mode: PortMode,
        sink_hold: bool,
    },
    Status(Status),
    PortStatus(PortStatus),
    PortEvent(PortEvent),
    /// Both ways: one report of the LINK box's HID interface on the middle port (host role). RP → AT goes to its
    /// interrupt OUT endpoint, AT → RP came from its interrupt IN endpoint (link-protocol.md §3).
    BoxReport {
        data: &'a [u8],
    },
    /// Sound the PC plays: whole frames of 16-bit stereo at 48 kHz. Sent with `Arq::push_audio`, not as a message.
    Audio {
        dev: Dev,
        data: &'a [u8],
    },
    /// The PC's own volume control for the KVM's sound card, in 1/256 dB (0 = full), and whether it records from it.
    Volume {
        dev: Dev,
        muted: bool,
        volume: i16,
        recording: bool,
    },
}

impl<'a> LinkMsg<'a> {
    /// The sound in a message, if that is what it is: what [`LinkMsg::decode`] says, in a few instructions.
    #[inline(always)]
    pub fn sound(m: &'a [u8]) -> Option<(Dev, &'a [u8])> {
        match m.split_first()? {
            (&ty::AUDIO_HS, data) => Some((Dev::Hs, data)),
            (&ty::AUDIO_FS, data) => Some((Dev::Fs, data)),
            _ => None,
        }
    }

    /// Encodes into `out` and returns the length.
    pub fn encode(&self, out: &mut [u8; MAX_MSG]) -> Result<usize, WireError> {
        let mut w = Writer::new(out);
        match *self {
            LinkMsg::Hello { proto, fw_version, role, flags } => {
                w.u8(ty::HELLO)?;
                w.u8(proto)?;
                w.u32(fw_version)?;
                w.u8(role)?;
                w.u8(flags)?;
            }
            LinkMsg::Report { dev, ep, data } => {
                if !(1..=7).contains(&ep) {
                    return Err(WireError::Invalid);
                }
                w.u8(report_base(dev) + ep)?;
                w.bytes(data)?;
            }
            LinkMsg::DescBegin { total_len, crc32 } => {
                w.u8(ty::DESC_BEGIN)?;
                w.u16(total_len)?;
                w.u32(crc32)?;
            }
            LinkMsg::DescData { offset, data } => {
                w.u8(ty::DESC_DATA)?;
                w.u16(offset)?;
                w.bytes(data)?;
            }
            LinkMsg::DescCommit => w.u8(ty::DESC_COMMIT)?,
            LinkMsg::CtrlRequest { dev, tag, setup, offset, data } => {
                w.u8(ty::CTRL_REQUEST)?;
                w.u8(dev as u8)?;
                w.u8(tag)?;
                w.bytes(&setup)?;
                w.u16(offset)?;
                w.bytes(data)?;
            }
            LinkMsg::CtrlReply { dev, tag, status, total_len, offset, data } => {
                w.u8(ty::CTRL_REPLY)?;
                w.u8(dev as u8)?;
                w.u8(tag)?;
                w.u8(status as u8)?;
                w.u16(total_len)?;
                w.u16(offset)?;
                w.bytes(data)?;
            }
            LinkMsg::SetReport { dev, iface, report_type, report_id, data } => {
                w.u8(ty::SET_REPORT)?;
                w.u8(dev as u8)?;
                w.u8(iface)?;
                w.u8(report_type)?;
                w.u8(report_id)?;
                w.bytes(data)?;
            }
            LinkMsg::ProtocolChanged { dev, iface, protocol } => {
                w.u8(ty::PROTOCOL_CHANGED)?;
                w.u8(dev as u8)?;
                w.u8(iface)?;
                w.u8(protocol)?;
            }
            LinkMsg::Command { dev, cmd } => {
                w.u8(ty::COMMAND)?;
                w.u8(dev as u8)?;
                w.u8(cmd as u8)?;
            }
            LinkMsg::PortMode { mode, sink_hold } => {
                w.u8(ty::PORT_MODE)?;
                w.u8(mode as u8)?;
                w.bool(sink_hold)?;
            }
            LinkMsg::Status(s) => {
                w.u8(ty::STATUS)?;
                w.u8(s.usb_state as u8)?;
                w.u8(s.speed as u8)?;
                w.u16(s.vbus_mv)?;
                w.u16(s.cc1_mv)?;
                w.u16(s.cc2_mv)?;
                w.u16(s.frame)?;
                w.u16(s.resets)?;
                w.u32(s.desc_crc)?;
                w.bool(s.wake_enabled)?;
                w.u16(s.vdda_mv.unwrap_or(NO_VDDA))?;
                w.u16(s.temp_dc.unwrap_or(NO_TEMP) as u16)?;
                w.u16(s.vbus_min_mv)?;
            }
            LinkMsg::PortStatus(s) => {
                w.u8(ty::PORT_STATUS)?;
                w.u8(s.mode as u8)?;
                w.u8(s.role as u8)?;
                w.bool(s.sink_held)?;
                w.u8(s.usb_state as u8)?;
                w.u16(s.resets)?;
                w.u16(s.frame)?;
                w.u32(s.desc_crc)?;
                w.bool(s.wake_enabled)?;
                w.u8(s.attached as u8)?;
            }
            LinkMsg::PortEvent(e) => {
                w.u8(ty::PORT_EVENT)?;
                w.u8(e as u8)?;
            }
            LinkMsg::BoxReport { data } => {
                if data.len() > BOX_REPORT_LEN {
                    return Err(WireError::Overflow);
                }
                w.u8(ty::BOX_REPORT)?;
                w.bytes(data)?;
            }
            LinkMsg::Audio { dev, data } => {
                w.u8(match dev {
                    Dev::Hs => ty::AUDIO_HS,
                    Dev::Fs => ty::AUDIO_FS,
                })?;
                w.bytes(data)?;
            }
            LinkMsg::Volume { dev, muted, volume, recording } => {
                w.u8(ty::VOLUME)?;
                w.u8(dev as u8)?;
                w.bool(muted)?;
                w.u16(volume as u16)?;
                w.bool(recording)?;
            }
        }
        Ok(w.len())
    }

    pub fn decode(msg: &'a [u8]) -> Result<Self, WireError> {
        let mut r = Reader::new(msg);
        let t = r.u8()?;
        let m = match t {
            ty::HELLO => LinkMsg::Hello { proto: r.u8()?, fw_version: r.u32()?, role: r.u8()?, flags: r.u8()? },
            0x11..=0x17 => LinkMsg::Report { dev: Dev::Hs, ep: t - ty::REPORT_HS, data: r.rest() },
            0x19..=0x1F => LinkMsg::Report { dev: Dev::Fs, ep: t - ty::REPORT_FS, data: r.rest() },
            ty::DESC_BEGIN => LinkMsg::DescBegin { total_len: r.u16()?, crc32: r.u32()? },
            ty::DESC_DATA => LinkMsg::DescData { offset: r.u16()?, data: r.rest() },
            ty::DESC_COMMIT => LinkMsg::DescCommit,
            ty::CTRL_REQUEST => LinkMsg::CtrlRequest {
                dev: r.u8()?.try_into()?,
                tag: r.u8()?,
                setup: r.array()?,
                offset: r.u16()?,
                data: r.rest(),
            },
            ty::CTRL_REPLY => LinkMsg::CtrlReply {
                dev: r.u8()?.try_into()?,
                tag: r.u8()?,
                status: r.u8()?.try_into()?,
                total_len: r.u16()?,
                offset: r.u16()?,
                data: r.rest(),
            },
            ty::SET_REPORT => LinkMsg::SetReport {
                dev: r.u8()?.try_into()?,
                iface: r.u8()?,
                report_type: r.u8()?,
                report_id: r.u8()?,
                data: r.rest(),
            },
            ty::PROTOCOL_CHANGED => {
                LinkMsg::ProtocolChanged { dev: r.u8()?.try_into()?, iface: r.u8()?, protocol: r.u8()? }
            }
            ty::COMMAND => LinkMsg::Command { dev: r.u8()?.try_into()?, cmd: r.u8()?.try_into()? },
            ty::PORT_MODE => LinkMsg::PortMode { mode: r.u8()?.try_into()?, sink_hold: r.bool()? },
            ty::STATUS => LinkMsg::Status(Status {
                usb_state: r.u8()?.try_into()?,
                speed: r.u8()?.try_into()?,
                vbus_mv: r.u16()?,
                cc1_mv: r.u16()?,
                cc2_mv: r.u16()?,
                frame: r.u16()?,
                resets: r.u16()?,
                desc_crc: r.u32()?,
                wake_enabled: r.bool()?,
                vdda_mv: Some(r.u16()?).filter(|v| *v != NO_VDDA),
                temp_dc: Some(r.u16()? as i16).filter(|v| *v != NO_TEMP),
                vbus_min_mv: r.u16()?,
            }),
            ty::PORT_STATUS => LinkMsg::PortStatus(PortStatus {
                mode: r.u8()?.try_into()?,
                role: r.u8()?.try_into()?,
                sink_held: r.bool()?,
                usb_state: r.u8()?.try_into()?,
                resets: r.u16()?,
                frame: r.u16()?,
                desc_crc: r.u32()?,
                wake_enabled: r.bool()?,
                attached: r.u8()?.try_into()?,
            }),
            ty::AUDIO_HS => LinkMsg::Audio { dev: Dev::Hs, data: r.rest() },
            ty::AUDIO_FS => LinkMsg::Audio { dev: Dev::Fs, data: r.rest() },
            ty::VOLUME => LinkMsg::Volume {
                dev: r.u8()?.try_into()?,
                muted: r.bool()?,
                volume: r.u16()? as i16,
                recording: r.bool()?,
            },
            ty::PORT_EVENT => LinkMsg::PortEvent(r.u8()?.try_into()?),
            ty::BOX_REPORT => {
                let data = r.rest();
                if data.len() > BOX_REPORT_LEN {
                    return Err(WireError::Invalid);
                }
                LinkMsg::BoxReport { data }
            }
            _ => return Err(WireError::Invalid),
        };
        // fixed-size messages carry nothing more (the ones with data end in `rest()`)
        if r.remaining() != 0 {
            return Err(WireError::Invalid);
        }
        Ok(m)
    }

    /// Reports go ahead of everything else (software.md §6.2).
    pub fn prio(&self) -> super::Prio {
        match self {
            LinkMsg::Report { .. } | LinkMsg::BoxReport { .. } => super::Prio::High,
            _ => super::Prio::Low,
        }
    }
}

const fn report_base(dev: Dev) -> u8 {
    match dev {
        Dev::Hs => ty::REPORT_HS,
        Dev::Fs => ty::REPORT_FS,
    }
}

/// Collects in-order fragments (the ARQ guarantees order) of a descriptor set or control data stage.
pub struct Reassembly<const N: usize> {
    buf: [u8; N],
    total: usize,
    filled: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum ReassemblyError {
    TooLarge,
    OutOfOrder,
}

impl<const N: usize> Reassembly<N> {
    pub const fn new() -> Self {
        Self { buf: [0; N], total: 0, filled: 0 }
    }

    pub fn start(&mut self, total: usize) -> Result<(), ReassemblyError> {
        if total > N {
            return Err(ReassemblyError::TooLarge);
        }
        self.total = total;
        self.filled = 0;
        Ok(())
    }

    /// Adds a fragment; returns true once all `total` bytes are in.
    pub fn put(&mut self, offset: usize, data: &[u8]) -> Result<bool, ReassemblyError> {
        if offset != self.filled {
            return Err(ReassemblyError::OutOfOrder);
        }
        let end = offset + data.len();
        if end > self.total {
            return Err(ReassemblyError::TooLarge);
        }
        self.buf[offset..end].copy_from_slice(data);
        self.filled = end;
        Ok(self.is_complete())
    }

    pub fn is_complete(&self) -> bool {
        self.filled == self.total
    }

    pub fn data(&self) -> &[u8] {
        &self.buf[..self.filled]
    }

    pub fn total(&self) -> usize {
        self.total
    }
}

impl<const N: usize> Default for Reassembly<N> {
    fn default() -> Self {
        Self::new()
    }
}

/// Splits `data` into `(offset, chunk)` fragments of at most `chunk` bytes; an empty `data` yields one empty fragment.
pub fn fragments(data: &[u8], chunk: usize) -> impl Iterator<Item = (u16, &[u8])> {
    let n = data.len().div_ceil(chunk).max(1);
    (0..n).map(move |i| {
        let start = i * chunk;
        (start as u16, &data[start..(start + chunk).min(data.len())])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roundtrip(m: LinkMsg) {
        let mut buf = [0u8; MAX_MSG];
        let n = m.encode(&mut buf).unwrap();
        assert_eq!(LinkMsg::decode(&buf[..n]).unwrap(), m);
    }

    fn status() -> Status {
        Status {
            usb_state: UsbState::Configured,
            speed: UsbSpeed::High,
            vbus_mv: 5012,
            cc1_mv: 410,
            cc2_mv: 0,
            frame: 2047,
            resets: 3,
            desc_crc: 0x1234_5678,
            wake_enabled: true,
            vdda_mv: Some(3291),
            temp_dc: Some(-52),
            vbus_min_mv: 4870,
        }
    }

    #[test]
    fn all_messages_roundtrip() {
        let report = [0x5Au8; REPORT_MAX];
        roundtrip(LinkMsg::Hello { proto: 2, fw_version: 0x010203, role: role::PC2, flags: hello_flags::NO_CRYSTAL });
        for dev in [Dev::Hs, Dev::Fs] {
            roundtrip(LinkMsg::Report { dev, ep: 7, data: &report });
            roundtrip(LinkMsg::Report { dev, ep: 1, data: &[] });
            roundtrip(LinkMsg::CtrlRequest {
                dev,
                tag: 9,
                setup: [0x21, 9, 0, 2, 1, 0, 1, 0],
                offset: 0,
                data: &report[..CTRL_REQUEST_CHUNK],
            });
            roundtrip(LinkMsg::CtrlReply {
                dev,
                tag: 9,
                status: CtrlStatus::Ok,
                total_len: 100,
                offset: 57,
                data: &report[..CTRL_REPLY_CHUNK],
            });
            roundtrip(LinkMsg::SetReport {
                dev,
                iface: 0,
                report_type: 2,
                report_id: 0,
                data: &report[..SET_REPORT_MAX],
            });
            roundtrip(LinkMsg::ProtocolChanged { dev, iface: 1, protocol: 0 });
            roundtrip(LinkMsg::Command { dev, cmd: Command::RemoteWakeup });
        }
        roundtrip(LinkMsg::DescBegin { total_len: 1234, crc32: 0xDEADBEEF });
        roundtrip(LinkMsg::DescData { offset: 62, data: &report[..DESC_CHUNK] });
        roundtrip(LinkMsg::DescCommit);
        roundtrip(LinkMsg::Command { dev: Dev::Hs, cmd: Command::HubReset });
        roundtrip(LinkMsg::PortMode { mode: PortMode::Discover, sink_hold: true });
        roundtrip(LinkMsg::Status(status()));
        roundtrip(LinkMsg::Status(Status {
            usb_state: UsbState::Unpowered,
            speed: UsbSpeed::Unknown,
            vbus_mv: 0,
            cc1_mv: 0,
            cc2_mv: 0,
            frame: 0,
            resets: 0,
            desc_crc: 0,
            wake_enabled: false,
            vdda_mv: None,
            temp_dc: None,
            vbus_min_mv: 0,
        }));
        roundtrip(LinkMsg::PortStatus(PortStatus {
            mode: PortMode::Host,
            role: PortRole::Host,
            sink_held: false,
            usb_state: UsbState::Unpowered,
            resets: 2,
            frame: 0,
            desc_crc: 0xCAFE_F00D,
            wake_enabled: false,
            attached: Attached::LinkBox,
        }));
        for e in PortEvent::ALL {
            roundtrip(LinkMsg::PortEvent(*e));
        }
        roundtrip(LinkMsg::BoxReport { data: &[0xA5; BOX_REPORT_LEN] });
        for dev in [Dev::Hs, Dev::Fs] {
            roundtrip(LinkMsg::Audio { dev, data: &[0x5A; AUDIO_CHUNK] });
            let mut buf = [0u8; MAX_MSG];
            let n = LinkMsg::Audio { dev, data: &[0x5A; AUDIO_CHUNK] }.encode(&mut buf).unwrap();
            assert_eq!(LinkMsg::sound(&buf[..n]), Some((dev, &[0x5A; AUDIO_CHUNK][..])));
            roundtrip(LinkMsg::Volume { dev, muted: true, volume: -60 * 256, recording: false });
            roundtrip(LinkMsg::Volume { dev, muted: false, volume: 0, recording: true });
        }
    }

    #[test]
    fn the_devices_reports_have_their_own_types() {
        let mut buf = [0u8; MAX_MSG];
        LinkMsg::Report { dev: Dev::Hs, ep: 3, data: &[1] }.encode(&mut buf).unwrap();
        assert_eq!(buf[0], 0x13);
        LinkMsg::Report { dev: Dev::Fs, ep: 3, data: &[1] }.encode(&mut buf).unwrap();
        assert_eq!(buf[0], 0x1B);
        // 0x18 would be endpoint 0 of OTGFS1, which never carries a report
        assert!(LinkMsg::decode(&[0x18, 1]).is_err());
        // every message with its largest payload fits one frame
        assert!(LinkMsg::BoxReport { data: &[0; BOX_REPORT_LEN] }.encode(&mut buf).is_ok());
        assert!(LinkMsg::BoxReport { data: &[0; BOX_REPORT_LEN + 1] }.encode(&mut buf).is_err());
    }

    #[test]
    fn a_status_cut_short_is_refused() {
        let s = status();
        let mut buf = [0u8; MAX_MSG];
        let n = LinkMsg::Status(s).encode(&mut buf).unwrap();
        assert_eq!(LinkMsg::decode(&buf[..n]), Ok(LinkMsg::Status(s)));
        assert!(LinkMsg::decode(&buf[..n - 2]).is_err());
        let n = LinkMsg::Hello { proto: 1, fw_version: 0x100, role: role::PC1, flags: 1 }.encode(&mut buf).unwrap();
        assert!(LinkMsg::decode(&buf[..n - 1]).is_err(), "a Hello without its flags");
        // and a fixed-size message with a byte too many
        let n = LinkMsg::PortMode { mode: PortMode::Off, sink_hold: false }.encode(&mut buf).unwrap();
        assert!(LinkMsg::decode(&buf[..n + 1]).is_err());
        // a device index that doesn't exist
        assert!(LinkMsg::decode(&[ty::COMMAND, 2, 1]).is_err());
    }

    #[test]
    fn oversized_payloads_are_rejected() {
        let mut buf = [0u8; MAX_MSG];
        assert!(LinkMsg::Report { dev: Dev::Hs, ep: 1, data: &[0; REPORT_MAX + 1] }.encode(&mut buf).is_err());
        assert!(LinkMsg::Report { dev: Dev::Fs, ep: 0, data: &[] }.encode(&mut buf).is_err());
        assert!(LinkMsg::Report { dev: Dev::Hs, ep: 8, data: &[] }.encode(&mut buf).is_err());
        assert!(
            LinkMsg::CtrlRequest { dev: Dev::Fs, tag: 0, setup: [0; 8], offset: 0, data: &[0; CTRL_REQUEST_CHUNK + 1] }
                .encode(&mut buf)
                .is_err()
        );
    }

    #[test]
    fn fragment_and_reassemble() {
        let data: std::vec::Vec<u8> = (0..=255u8).cycle().take(1000).collect();
        let mut r = Reassembly::<1024>::new();
        r.start(data.len()).unwrap();
        let mut done = false;
        for (off, chunk) in fragments(&data, DESC_CHUNK) {
            assert!(!done);
            done = r.put(off as usize, chunk).unwrap();
        }
        assert!(done);
        assert_eq!(r.data(), &data[..]);
        assert_eq!(fragments(&[], 10).count(), 1);
        assert_eq!(r.put(5, &[1]), Err(ReassemblyError::OutOfOrder));
        assert_eq!(Reassembly::<4>::new().start(5), Err(ReassemblyError::TooLarge));
    }
}
