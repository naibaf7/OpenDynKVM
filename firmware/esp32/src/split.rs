//! A dual-mode controller (esp-radio's) shared by two hosts: trouble-host for Bluetooth LE, which takes it as its HCI
//! through [`Split`], and the Classic host ([`crate::classic`]), which gets what [`Split`] takes out on the way
//! ([`crate::classic::take`]): Classic's events, its connections' ACL data, and its share of Number of Completed
//! Packets. Both send their commands and data through the one controller: bt-hci's `ExternalController` matches each
//! command with its answer, whichever host sent it, and the answers are read while trouble-host reads.
//!
//! The ESP32's firmware and the ESP32-S31 port's (`firmware/esp32s31/bt`) both use it. Without the feature `classic` it
//! hands everything to the LE stack.

#[cfg(feature = "classic")]
use bt_hci::cmd::Cmd;
#[cfg(feature = "classic")]
use bt_hci::cmd::controller_baseband::SetEventMask;
use bt_hci::cmd::{self, AsyncCmd, SyncCmd};
use bt_hci::controller::{Controller as HciController, ControllerCmdAsync, ControllerCmdSync};
use bt_hci::{ControllerToHostPacket, data};
use embassy_executor::Spawner;
use embedded_io::ErrorType;
use esp_radio::ble::controller::BleConnector;
use static_cell::StaticCell;
use trouble_host::prelude::ExternalController;

#[cfg(not(feature = "bt-audio"))]
type Connector = BleConnector<'static>;
#[cfg(feature = "bt-audio")]
type Connector = tap::Tap;

pub type Hci = ExternalController<Connector, 20>;

static HCI: StaticCell<Hci> = StaticCell::new();

/// The controller as the LE stack sees it: Classic's traffic taken out.
pub struct Split {
    hci: &'static Hci,
}

impl Split {
    /// Splits the controller behind `connector`, and starts the Classic host on it.
    pub fn new(spawner: Spawner, connector: BleConnector<'static>) -> Split {
        #[cfg(feature = "bt-audio")]
        let connector = tap::Tap::new(connector);
        let hci: &'static Hci = HCI.init(ExternalController::new(connector));
        #[cfg(feature = "classic")]
        spawner.spawn(crate::classic::run(hci).expect("Classic task"));
        #[cfg(feature = "le-audio")]
        spawner.spawn(crate::leaudio::run(hci).expect("LE Audio task"));
        #[cfg(feature = "le-audio")]
        spawner.spawn(crate::hostsound::run(hci).expect("hosts' sound task"));
        #[cfg(not(feature = "classic"))]
        let _ = spawner;
        Split { hci }
    }
}

impl ErrorType for Split {
    type Error = <Hci as ErrorType>::Error;
}

impl HciController for Split {
    type Buffer<'a> = <Hci as HciController>::Buffer<'a>;

    fn alloc_buf(&self) -> Result<Self::Buffer<'_>, Self::Error> {
        self.hci.alloc_buf()
    }

    async fn write_acl_data(&self, packet: &data::AclPacket<'_>) -> Result<(), Self::Error> {
        self.hci.write_acl_data(packet).await
    }

    async fn write_sync_data(&self, packet: &data::SyncPacket<'_>) -> Result<(), Self::Error> {
        self.hci.write_sync_data(packet).await
    }

    async fn write_iso_data(&self, packet: &data::IsoPacket<'_>) -> Result<(), Self::Error> {
        self.hci.write_iso_data(packet).await
    }

    async fn read<'a>(&self, buf: &'a mut Self::Buffer<'_>) -> Result<ControllerToHostPacket<'a>, Self::Error> {
        let buf: *mut Self::Buffer<'_> = buf;
        loop {
            // SAFETY: one borrow at a time: a packet the Classic host takes is copied and dropped before the next read,
            // and only the packet returned outlives the loop.
            let p = self.hci.read(unsafe { &mut *buf }).await?;
            #[cfg(feature = "classic")]
            if crate::classic::take(&p) {
                continue;
            }
            #[cfg(feature = "le-audio")]
            if crate::leaudio::take(&p) {
                continue;
            }
            return Ok(p);
        }
    }
}

impl<C: SyncCmd + ?Sized> ControllerCmdSync<C> for Split
where
    Hci: ControllerCmdSync<C>,
{
    async fn exec(&self, c: &C) -> Result<C::Return, cmd::Error<Self::Error>> {
        let r = <Hci as ControllerCmdSync<C>>::exec(self.hci, c).await;
        // The LE stack set the controller up (its Reset comes before this): the Classic host's turn.
        #[cfg(feature = "classic")]
        if C::OPCODE == <SetEventMask as Cmd>::OPCODE {
            crate::classic::le_ready();
        }
        r
    }
}

impl<C: AsyncCmd + ?Sized> ControllerCmdAsync<C> for Split
where
    Hci: ControllerCmdAsync<C>,
{
    async fn exec(&self, c: &C) -> Result<(), cmd::Error<Self::Error>> {
        <Hci as ControllerCmdAsync<C>>::exec(self.hci, c).await
    }
}

/// Classic's data taken out below bt-hci's controller, whose packets are 259 bytes at most: a phone's sound comes in
/// packets of up to 1021, which it would drop.
#[cfg(feature = "bt-audio")]
mod tap {
    use bt_hci::FromHciBytes;
    use bt_hci::data::SyncPacket;
    use bt_hci::transport::{PacketKind, PacketToController, PacketToHost, Transport};
    use bt_hci_transport::ReadHciError;
    use embassy_sync::blocking_mutex::raw::NoopRawMutex;
    use embassy_sync::mutex::Mutex;
    use embedded_io::{ErrorType, Read, ReadExactError};
    use embedded_io_async::Read as AsyncRead;
    use esp_radio::ble::controller::BleConnector;

    /// The longest packet: ACL data, with its header.
    const PACKET: usize = 4 + 1021;

    pub struct Tap {
        connector: BleConnector<'static>,
        packet: Mutex<NoopRawMutex, [u8; PACKET]>,
    }

    impl Tap {
        pub fn new(connector: BleConnector<'static>) -> Tap {
            Tap { connector, packet: Mutex::new([0; PACKET]) }
        }
    }

    impl ErrorType for Tap {
        type Error = <BleConnector<'static> as embedded_io::ErrorType>::Error;
    }

    /// A packet as it came: what kind, and how much of the buffer it takes. Longer than that: 0.
    struct Raw {
        kind: PacketKind,
        len: usize,
    }

    impl<'d> PacketToHost<'d> for Raw {
        fn read_hci<R: Read>(
            kind: PacketKind,
            data: &mut R,
            buf: &'d mut [u8],
        ) -> Result<Self, ReadHciError<R::Error>> {
            let mut len = 0;
            loop {
                if len == buf.len() {
                    // The rest of it, if there is any, is read and dropped: the reader has one packet.
                    let mut scrap = [0; 16];
                    let mut over = false;
                    while data.read(&mut scrap).map_err(|e| ReadHciError::Read(ReadExactError::Other(e)))? > 0 {
                        over = true;
                    }
                    return Ok(Raw { kind, len: if over { 0 } else { len } });
                }
                match data.read(&mut buf[len..]).map_err(|e| ReadHciError::Read(ReadExactError::Other(e)))? {
                    0 => return Ok(Raw { kind, len }),
                    n => len += n,
                }
            }
        }

        async fn read_hci_async<R: AsyncRead>(
            _: PacketKind,
            _: &mut R,
            _: &'d mut [u8],
        ) -> Result<Self, ReadHciError<R::Error>> {
            // esp-radio reads whole packets.
            Err(ReadHciError::InvalidValue)
        }
    }

    impl Transport for Tap {
        async fn read<'a, P: PacketToHost<'a>>(&self, rx: &'a mut [u8]) -> Result<P, Self::Error> {
            let mut packet = self.packet.lock().await;
            let raw = loop {
                let raw: Raw = self.connector.read(&mut packet[..]).await?;
                if raw.kind == PacketKind::AclData
                    && let Some((&[a, b, _, _], data)) = packet[..raw.len].split_first_chunk::<4>()
                {
                    let head = u16::from_le_bytes([a, b]);
                    // Bits 12 and 13: 1, a continuation.
                    if crate::classic::take_acl(head & 0x0FFF, head >> 12 & 3 != 1, data) {
                        continue;
                    }
                }
                // A voice link's: never the LE stack's. Each one is answered.
                if raw.kind == PacketKind::SyncData {
                    if let Some((&[a, b, _], data)) = packet[..raw.len].split_first_chunk::<3>()
                        && let Some(answer) = crate::classic::sound::calls::take(u16::from_le_bytes([a, b]), data)
                        && let Ok((p, _)) = SyncPacket::from_hci_bytes(&answer)
                    {
                        self.connector.write(&p).await?;
                    }
                    continue;
                }
                // LE Audio's: the stack has no use for it.
                #[cfg(feature = "le-audio")]
                if raw.kind == PacketKind::IsoData {
                    crate::leaudio::take_sound(&packet[..raw.len]);
                    continue;
                }
                // What the LE stack has no room for isn't its own: an error would stop its reading.
                if (1..=rx.len()).contains(&raw.len) {
                    break raw;
                }
            };
            Ok(P::read_hci(raw.kind, &mut &packet[..raw.len], rx)?)
        }

        async fn write<P: PacketToController>(&self, tx: &P) -> Result<(), Self::Error> {
            self.connector.write(tx).await
        }
    }
}
