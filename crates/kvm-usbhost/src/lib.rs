//! Minimal USB host enumeration for the OpenDynKVM's LINK devices (link-protocol.md §3).
//!
//! The AT32F405's OTGFS1 is a USB host in two places, driven by `embassy-usb-synopsys-otg`'s host driver (its `host`
//! feature): on the KVM's middle rear ports (PC3 / PC4) when a switch box is plugged in, and on a switch box's Port B
//! for the box behind it. The device on the far end is alone on the port (no hubs) and runs at full speed, so this
//! does only what a LINK device needs: device descriptor, address, configuration descriptor, `SET_CONFIGURATION`,
//! and the interrupt IN / OUT endpoint pair of its one interface. The caller then allocates those two pipes and
//! moves 64-byte reports (`kvm_proto::ext::usb`).
//!
//! Generic over `embassy_usb_driver::host`, so the tests run it against a mock device.
#![cfg_attr(not(test), no_std)]
#![allow(async_fn_in_trait)]

pub mod desc;

pub use desc::Link;
use embassy_usb_driver::host::{PipeError, UsbHostAllocator, UsbPipe, pipe};
use embassy_usb_driver::{Direction, EndpointAddress, EndpointInfo, EndpointType};
use kvm_proto::ext::usb::{PID, VID};

/// The address the device gets: it is alone on the port.
pub const ADDRESS: u8 = 1;
/// The longest configuration descriptor read (a switch box's is 41 bytes).
pub const CONFIG_MAX: usize = 256;
/// After `SET_ADDRESS` the device has 2 ms before it must answer at its new address (USB 2.0 §9.2.6.3).
const SET_ADDRESS_RECOVERY_MS: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub enum Error {
    Transfer(PipeError),
    /// The host driver has no free channel.
    NoPipe,
    BadDescriptor,
}

impl From<PipeError> for Error {
    fn from(e: PipeError) -> Self {
        Error::Transfer(e)
    }
}

/// What enumeration found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct Found {
    pub vid: u16,
    pub pid: u16,
    /// The interrupt IN / OUT interface, if the device has one.
    pub link: Option<Link>,
}

impl Found {
    /// A LINK device (`1209:0002` with its interface), configured and ready for reports.
    pub fn link_device(&self) -> Option<Link> {
        self.link.filter(|_| self.vid == VID && self.pid == PID)
    }
}

/// The firmware's timer.
pub trait Delay {
    async fn delay_ms(&mut self, ms: u32);
}

fn ep0(max_packet_size: u16) -> EndpointInfo {
    EndpointInfo {
        addr: EndpointAddress::from_parts(0, Direction::Out),
        ep_type: EndpointType::Control,
        max_packet_size,
        interval_ms: 0,
    }
}

/// Enumerates the device that the host driver has just reset (after `DeviceEvent::Connected`). A LINK device gets
/// configured; any other is left unconfigured, at [`ADDRESS`].
///
/// `buf` must live as long as the host driver may still write to it: the driver's interrupt handler fills a
/// control transfer's buffer, so when this future is dropped half-way, keep `buf` (a task-owned or static buffer)
/// and reset the controller before the next session.
pub async fn enumerate<'d, A: UsbHostAllocator<'d>>(
    alloc: &A,
    delay: &mut impl Delay,
    buf: &mut [u8; CONFIG_MAX],
) -> Result<Found, Error> {
    let mps0 = {
        let mut pipe = alloc.alloc_pipe::<pipe::Control, pipe::InOut>(0, &ep0(8), None).map_err(|_| Error::NoPipe)?;
        let n = pipe.control_in(&desc::get_descriptor(desc::DEVICE, 0, 8), &mut buf[..8]).await?;
        let mps0 = desc::max_packet_size0(&buf[..n]).ok_or(Error::BadDescriptor)?;
        pipe.control_out(&desc::set_address(ADDRESS), &[]).await?;
        mps0
    };
    delay.delay_ms(SET_ADDRESS_RECOVERY_MS).await;
    let mut pipe =
        alloc.alloc_pipe::<pipe::Control, pipe::InOut>(ADDRESS, &ep0(mps0 as u16), None).map_err(|_| Error::NoPipe)?;
    let n = pipe.control_in(&desc::get_descriptor(desc::DEVICE, 0, 18), &mut buf[..18]).await?;
    let dev = desc::device(&buf[..n]).ok_or(Error::BadDescriptor)?;
    let n = pipe.control_in(&desc::get_descriptor(desc::CONFIGURATION, 0, 9), &mut buf[..9]).await?;
    let (total, value) = desc::config_header(&buf[..n]).ok_or(Error::BadDescriptor)?;
    let total = (total as usize).clamp(9, CONFIG_MAX);
    let n = pipe.control_in(&desc::get_descriptor(desc::CONFIGURATION, 0, total as u16), &mut buf[..total]).await?;
    let found = Found { vid: dev.vid, pid: dev.pid, link: desc::find_link(&buf[..n]) };
    if found.link_device().is_some() {
        pipe.control_out(&desc::set_configuration(value), &[]).await?;
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use core::cell::RefCell;
    use core::marker::PhantomData;
    use std::vec::Vec;

    use embassy_usb_driver::host::{HostError, SplitInfo, TimeoutConfig};

    use super::desc::tests::{BOX_CONFIG, BOX_DEVICE};
    use super::*;

    /// A device on the port: answers the standard requests from its descriptors.
    struct MockDevice {
        device: Vec<u8>,
        config: Vec<u8>,
        address: u8,
        configured: Option<u8>,
        /// Every request it saw: (address, bRequest, wLength).
        log: Vec<(u8, u8, u16)>,
    }

    impl MockDevice {
        fn new(device: &[u8], config: &[u8]) -> RefCell<Self> {
            RefCell::new(Self {
                device: device.to_vec(),
                config: config.to_vec(),
                address: 0,
                configured: None,
                log: Vec::new(),
            })
        }
    }

    #[derive(Clone, Copy)]
    struct Alloc<'a>(&'a RefCell<MockDevice>);

    struct Pipe<'a, T, D> {
        dev: &'a RefCell<MockDevice>,
        address: u8,
        mps: u16,
        _t: PhantomData<(T, D)>,
    }

    impl<'a> UsbHostAllocator<'a> for Alloc<'a> {
        type Pipe<T: pipe::Type, D: pipe::Direction> = Pipe<'a, T, D>;

        fn alloc_pipe<T: pipe::Type, D: pipe::Direction>(
            &self,
            addr: u8,
            endpoint: &EndpointInfo,
            _split: Option<SplitInfo>,
        ) -> Result<Self::Pipe<T, D>, HostError> {
            Ok(Pipe { dev: self.0, address: addr, mps: endpoint.max_packet_size, _t: PhantomData })
        }
    }

    impl<T: pipe::Type, D: pipe::Direction> UsbPipe<T, D> for Pipe<'_, T, D> {
        async fn control_in(&mut self, setup: &[u8; 8], buf: &mut [u8]) -> Result<usize, PipeError>
        where
            T: pipe::IsControl,
            D: pipe::IsIn,
        {
            let mut d = self.dev.borrow_mut();
            let len = u16::from_le_bytes([setup[6], setup[7]]);
            d.log.push((self.address, setup[1], len));
            if self.address != d.address {
                return Err(PipeError::Timeout);
            }
            let src = match (setup[1], setup[3]) {
                (6, desc::DEVICE) => d.device.clone(),
                (6, desc::CONFIGURATION) => d.config.clone(),
                _ => return Err(PipeError::Stall),
            };
            // the device sends at most wLength; the host's packet size cuts nothing the transfer asked for
            assert!(self.mps >= 8);
            let n = src.len().min(len as usize).min(buf.len());
            buf[..n].copy_from_slice(&src[..n]);
            Ok(n)
        }

        async fn control_out(&mut self, setup: &[u8; 8], _buf: &[u8]) -> Result<(), PipeError>
        where
            T: pipe::IsControl,
            D: pipe::IsOut,
        {
            let mut d = self.dev.borrow_mut();
            d.log.push((self.address, setup[1], 0));
            if self.address != d.address {
                return Err(PipeError::Timeout);
            }
            match setup[1] {
                5 => d.address = setup[2],
                9 => d.configured = Some(setup[2]),
                _ => return Err(PipeError::Stall),
            }
            Ok(())
        }

        async fn request_in(&mut self, _buf: &mut [u8]) -> Result<usize, PipeError>
        where
            D: pipe::IsIn,
        {
            unreachable!("enumeration uses the control pipe only")
        }

        async fn request_out(&mut self, _buf: &[u8], _end: bool) -> Result<(), PipeError>
        where
            D: pipe::IsOut,
        {
            unreachable!("enumeration uses the control pipe only")
        }

        fn set_timeout(&mut self, _timeout: TimeoutConfig)
        where
            T: pipe::IsControl,
        {
        }

        fn reset_data_toggle(&mut self)
        where
            T: pipe::IsBulkOrInterrupt,
        {
        }
    }

    struct Clock(u32);

    impl Delay for Clock {
        async fn delay_ms(&mut self, ms: u32) {
            self.0 += ms;
        }
    }

    fn run(dev: &RefCell<MockDevice>) -> (Result<Found, Error>, u32) {
        let mut clock = Clock(0);
        let mut buf = [0u8; CONFIG_MAX];
        let r = embassy_futures::block_on(enumerate(&Alloc(dev), &mut clock, &mut buf));
        (r, clock.0)
    }

    #[test]
    fn a_box_is_enumerated_and_configured() {
        let dev = MockDevice::new(&BOX_DEVICE, &BOX_CONFIG);
        let (found, waited) = run(&dev);
        let found = found.unwrap();
        assert_eq!((found.vid, found.pid), (VID, PID));
        let link = found.link_device().unwrap();
        assert_eq!((link.ep_in.addr.index(), link.ep_out.addr.index()), (1, 1));
        let d = dev.borrow();
        assert_eq!((d.address, d.configured), (ADDRESS, Some(1)));
        assert!(waited >= 2, "the device gets its recovery time after SET_ADDRESS");
        // device descriptor's first 8 bytes at address 0, then everything at the new address
        assert_eq!(d.log, [(0, 6, 8), (0, 5, 0), (ADDRESS, 6, 18), (ADDRESS, 6, 9), (ADDRESS, 6, 41), (ADDRESS, 9, 0)]);
    }

    #[test]
    fn a_foreign_device_is_left_unconfigured() {
        let mut other = BOX_DEVICE;
        other[10] = 0x01; // pid 0x0001: the KVM itself, say
        let dev = MockDevice::new(&other, &BOX_CONFIG);
        let found = run(&dev).0.unwrap();
        assert_eq!(found.link_device(), None);
        assert!(found.link.is_some());
        assert_eq!(dev.borrow().configured, None);
    }

    #[test]
    fn garbage_descriptors_fail() {
        let mut bad = BOX_DEVICE;
        bad[7] = 7; // no valid bMaxPacketSize0
        assert_eq!(run(&MockDevice::new(&bad, &BOX_CONFIG)).0, Err(Error::BadDescriptor));
        let dev = MockDevice::new(&BOX_DEVICE, &BOX_CONFIG[..5]);
        assert_eq!(run(&dev).0, Err(Error::BadDescriptor));
    }
}
