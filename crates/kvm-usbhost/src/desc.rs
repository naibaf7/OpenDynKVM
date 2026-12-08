//! Standard requests and descriptors (USB 2.0 §9.4, §9.6), as far as enumerating a LINK device needs them.

use embassy_usb_driver::{Direction, EndpointAddress, EndpointInfo, EndpointType};

pub const DEVICE: u8 = 1;
pub const CONFIGURATION: u8 = 2;
pub const INTERFACE: u8 = 4;
pub const ENDPOINT: u8 = 5;

const GET_DESCRIPTOR: u8 = 6;
const SET_ADDRESS: u8 = 5;
const SET_CONFIGURATION: u8 = 9;
const DEVICE_TO_HOST: u8 = 0x80;

pub fn get_descriptor(ty: u8, index: u8, len: u16) -> [u8; 8] {
    let [lo, hi] = len.to_le_bytes();
    [DEVICE_TO_HOST, GET_DESCRIPTOR, index, ty, 0, 0, lo, hi]
}

pub fn set_address(address: u8) -> [u8; 8] {
    [0, SET_ADDRESS, address, 0, 0, 0, 0, 0]
}

pub fn set_configuration(value: u8) -> [u8; 8] {
    [0, SET_CONFIGURATION, value, 0, 0, 0, 0, 0]
}

/// What the device descriptor says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Device {
    pub max_packet_size0: u8,
    pub vid: u16,
    pub pid: u16,
}

/// Its first 8 bytes are enough for `bMaxPacketSize0`; VID and PID need all 18.
pub fn max_packet_size0(b: &[u8]) -> Option<u8> {
    match b {
        [_, DEVICE, .., mps] if b.len() == 8 && matches!(*mps, 8 | 16 | 32 | 64) => Some(*mps),
        _ => None,
    }
}

pub fn device(b: &[u8]) -> Option<Device> {
    if b.len() < 18 || b[0] < 18 || b[1] != DEVICE || !matches!(b[7], 8 | 16 | 32 | 64) {
        return None;
    }
    Some(Device {
        max_packet_size0: b[7],
        vid: u16::from_le_bytes([b[8], b[9]]),
        pid: u16::from_le_bytes([b[10], b[11]]),
    })
}

/// `wTotalLength` and `bConfigurationValue` from the configuration descriptor's first 9 bytes.
pub fn config_header(b: &[u8]) -> Option<(u16, u8)> {
    if b.len() < 9 || b[0] < 9 || b[1] != CONFIGURATION {
        return None;
    }
    Some((u16::from_le_bytes([b[2], b[3]]), b[5]))
}

/// The interface a LINK device talks on: its number and its interrupt IN / OUT endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Link {
    pub iface: u8,
    pub ep_in: EndpointInfo,
    pub ep_out: EndpointInfo,
}

/// The first interface (alternate setting 0) of a whole configuration descriptor that has an interrupt IN and an
/// interrupt OUT endpoint: the LINK interface of link-protocol.md §3 is the only interface of a LINK device.
pub fn find_link(cfg: &[u8]) -> Option<Link> {
    let mut current: Option<(u8, Option<EndpointInfo>, Option<EndpointInfo>)> = None;
    let mut rest = cfg;
    while rest.len() >= 2 {
        let len = rest[0] as usize;
        if len < 2 || len > rest.len() {
            return None;
        }
        let d = &rest[..len];
        match d[1] {
            INTERFACE if len >= 9 => {
                if let Some(found) = complete(current) {
                    return Some(found);
                }
                // alternate settings other than 0 are not ours
                current = (d[3] == 0).then_some((d[2], None, None));
            }
            ENDPOINT if len >= 7 => {
                if let Some((_, ep_in, ep_out)) = current.as_mut()
                    && d[3] & 0b11 == 0b11
                {
                    let addr = d[2];
                    let dir = if addr & 0x80 != 0 { Direction::In } else { Direction::Out };
                    let info = EndpointInfo {
                        addr: EndpointAddress::from_parts((addr & 0x0F) as usize, dir),
                        ep_type: EndpointType::Interrupt,
                        max_packet_size: u16::from_le_bytes([d[4], d[5]]) & 0x7FF,
                        interval_ms: d[6].max(1),
                    };
                    let slot = if dir == Direction::In { ep_in } else { ep_out };
                    slot.get_or_insert(info);
                }
            }
            _ => {}
        }
        rest = &rest[len..];
    }
    complete(current)
}

fn complete(current: Option<(u8, Option<EndpointInfo>, Option<EndpointInfo>)>) -> Option<Link> {
    match current {
        Some((iface, Some(ep_in), Some(ep_out))) => Some(Link { iface, ep_in, ep_out }),
        _ => None,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A switch box's descriptors as `embassy-usb` builds them: one HID interface, EP1 IN and EP1 OUT, 64 bytes,
    /// 1 ms.
    pub(crate) const BOX_DEVICE: [u8; 18] =
        [18, 1, 0x00, 0x02, 0, 0, 0, 64, 0x09, 0x12, 0x02, 0x00, 0x10, 0x00, 1, 2, 3, 1];
    pub(crate) const BOX_CONFIG: [u8; 41] = [
        9, 2, 41, 0, 1, 1, 0, 0x80, 250, // configuration 1, one interface, 500 mA
        9, 4, 0, 0, 2, 3, 0, 0, 4, // interface 0, two endpoints, HID
        9, 0x21, 0x11, 0x01, 0, 1, 0x22, 25, 0, // HID descriptor, report descriptor 25 bytes
        7, 5, 0x81, 3, 64, 0, 1, // EP1 IN interrupt
        7, 5, 0x01, 3, 64, 0, 1, // EP1 OUT interrupt
    ];

    #[test]
    fn a_boxs_descriptors() {
        assert_eq!(max_packet_size0(&BOX_DEVICE[..8]), Some(64));
        assert_eq!(device(&BOX_DEVICE), Some(Device { max_packet_size0: 64, vid: 0x1209, pid: 0x0002 }));
        assert_eq!(config_header(&BOX_CONFIG), Some((41, 1)));
        let link = find_link(&BOX_CONFIG).unwrap();
        assert_eq!(link.iface, 0);
        assert_eq!((link.ep_in.addr.index(), link.ep_in.addr.is_in()), (1, true));
        assert_eq!((link.ep_out.addr.index(), link.ep_out.addr.is_out()), (1, true));
        assert_eq!((link.ep_in.max_packet_size, link.ep_in.interval_ms), (64, 1));
    }

    #[test]
    fn interfaces_without_both_directions_are_skipped() {
        let cfg = [
            9, 2, 48, 0, 2, 1, 0, 0x80, 50, //
            9, 4, 0, 0, 1, 3, 1, 1, 0, // a keyboard: IN only
            7, 5, 0x81, 3, 8, 0, 10, //
            9, 4, 1, 0, 2, 3, 0, 0, 0, // the one we want
            7, 5, 0x02, 3, 64, 0, 1, //
            7, 5, 0x82, 3, 64, 0, 1,
        ];
        assert_eq!(find_link(&cfg).unwrap().iface, 1);
        // bulk endpoints don't count, nor does a descriptor that runs past the end
        let bulk = [9, 2, 23, 0, 1, 1, 0, 0x80, 50, 9, 4, 0, 0, 2, 8, 6, 80, 0, 7, 5, 0x81, 2, 64, 0, 0];
        assert_eq!(find_link(&bulk), None);
        assert_eq!(find_link(&[9, 2, 9, 0, 1, 1, 0, 0x80, 50, 9, 4, 0]), None);
        assert_eq!(device(&BOX_DEVICE[..17]), None);
        assert_eq!(max_packet_size0(&[8, 1, 0, 2, 0, 0, 0, 7]), None);
    }

    #[test]
    fn setup_packets() {
        assert_eq!(get_descriptor(CONFIGURATION, 0, 41), [0x80, 6, 0, 2, 0, 0, 41, 0]);
        assert_eq!(set_address(1), [0, 5, 1, 0, 0, 0, 0, 0]);
        assert_eq!(set_configuration(1), [0, 9, 1, 0, 0, 0, 0, 0]);
    }
}
