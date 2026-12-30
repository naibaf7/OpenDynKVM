//! A Bluetooth host's sound over the connection it has (feature `le-audio`, the ESP32-S31 port only): the KVM is its
//! keyboard and mouse, and over the same pairing an LE Audio device it plays to and records from.
//!
//! - **The services** ([`Capabilities`], [`Endpoints`], [`Common`], [`Roles`], [`VolumeControl`]) are in the GATT server
//!   next to the keyboard's (`ble.rs`). What a host reads and writes there is its own, not the attribute table's: the
//!   connection's task hands it here ([`serve`]) and sends what the host is to be told ([`tell`]).
//! - **The streams** are the host's to set up: it says which endpoints it wants, then asks to connect them. What that
//!   comes to is `kvm_leaudio::server`'s to say, one [`Server`] a host slot; [`run`] does it on the controller.
//! - **One host at a time** is heard, the newest to start; the one before stops. The same goes for a phone over Classic
//!   (`kvm_audio::wireless::Wireless::plays`).
//! - **What is offered** follows the KVM's settings, as for the PCs: the sound card, and the microphone. A host that is
//!   offered nothing sees an LE Audio device with nothing to use, and keeps its own loudspeakers.
//!
//! The events come out of the controller's before the LE stack sees them, as a headset's do (`leaudio.rs`).

use bt_hci::ControllerToHostPacket;
use bt_hci::cmd::le::{LeAcceptCisRequest, LeRejectCisRequest};
use bt_hci::param::ConnHandle;
use embassy_futures::select::select;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::mutex::Mutex as AsyncMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Ticker, Timer};
use heapless::Vec;
use kvm_audio::RATE;
use kvm_audio::le::{Channel as Side, Heard, MAX_HEARD, Music};
use kvm_audio::mix::Volume as Gain;
use kvm_audio::wireless::Radio;
use kvm_leaudio::server::{
    Answer, Do, ENDPOINTS, Hearing, Offer, SINK_LOCATIONS, SINK_PAC, SOURCE_LOCATIONS, SOURCE_PAC, SUPPORTED_CONTEXTS,
    Server, TMAP_ROLE, Value, Volume,
};
use kvm_leaudio::uuid;
use kvm_proto::link::bt::{MAX_HOSTS, host_flags};
use trouble_host::att::{AttClient, AttReq, AttRsp};
use trouble_host::prelude::*;

use crate::ble::{self, Conn, St};
use crate::leaudio::{attach, disconnect, sides, start, sync, write_sdu};
use crate::log;
use crate::split::Hci;

const CAPABILITIES: BluetoothUuid16 = BluetoothUuid16::new(uuid::CAPABILITIES);
const STREAM_CONTROL: BluetoothUuid16 = BluetoothUuid16::new(uuid::STREAM_CONTROL);
const COMMON_AUDIO: BluetoothUuid16 = BluetoothUuid16::new(uuid::COMMON_AUDIO);
const TELEPHONY_AND_MEDIA: BluetoothUuid16 = BluetoothUuid16::new(uuid::TELEPHONY_AND_MEDIA);
const VOLUME_CONTROL: BluetoothUuid16 = BluetoothUuid16::new(uuid::VOLUME_CONTROL);
const SINK_PACS: BluetoothUuid16 = BluetoothUuid16::new(uuid::SINK_PAC);
const SINK_PLACES: BluetoothUuid16 = BluetoothUuid16::new(uuid::SINK_LOCATIONS);
const SOURCE_PACS: BluetoothUuid16 = BluetoothUuid16::new(uuid::SOURCE_PAC);
const SOURCE_PLACES: BluetoothUuid16 = BluetoothUuid16::new(uuid::SOURCE_LOCATIONS);
const AVAILABLE: BluetoothUuid16 = BluetoothUuid16::new(uuid::AVAILABLE_CONTEXTS);
const SUPPORTED: BluetoothUuid16 = BluetoothUuid16::new(uuid::SUPPORTED_CONTEXTS);
const SINK_ASE: BluetoothUuid16 = BluetoothUuid16::new(uuid::SINK_ASE);
const SOURCE_ASE: BluetoothUuid16 = BluetoothUuid16::new(uuid::SOURCE_ASE);
const CONTROL_POINT: BluetoothUuid16 = BluetoothUuid16::new(uuid::CONTROL_POINT);
const ROLE: BluetoothUuid16 = BluetoothUuid16::new(uuid::TMAP_ROLE);
const VOLUME_STATE: BluetoothUuid16 = BluetoothUuid16::new(uuid::VOLUME_STATE);
const VOLUME_POINT: BluetoothUuid16 = BluetoothUuid16::new(uuid::VOLUME_POINT);
const VOLUME_FLAGS: BluetoothUuid16 = BluetoothUuid16::new(uuid::VOLUME_FLAGS);

/// Published Audio Capabilities: what the KVM plays and records.
#[gatt_service(uuid = CAPABILITIES)]
pub struct Capabilities {
    #[characteristic(uuid = SINK_PACS, read, permissions(encrypted), value = SINK_PAC)]
    sink: [u8; SINK_PAC.len()],
    #[characteristic(uuid = SINK_PLACES, read, permissions(encrypted), value = SINK_LOCATIONS)]
    sink_places: [u8; 4],
    #[characteristic(uuid = SOURCE_PACS, read, permissions(encrypted), value = SOURCE_PAC)]
    source: [u8; SOURCE_PAC.len()],
    #[characteristic(uuid = SOURCE_PLACES, read, permissions(encrypted), value = SOURCE_LOCATIONS)]
    source_places: [u8; 4],
    /// [`Offer::contexts`].
    #[characteristic(uuid = AVAILABLE, read, notify, permissions(encrypted), value = [0; 4])]
    available: [u8; 4],
    #[characteristic(uuid = SUPPORTED, read, permissions(encrypted), value = SUPPORTED_CONTEXTS)]
    supported: [u8; 4],
}

/// Audio Stream Control: the endpoints, whose values differ from host to host ([`Server::value`]).
#[gatt_service(uuid = STREAM_CONTROL)]
pub struct Endpoints {
    #[characteristic(uuid = SINK_ASE, read, notify, permissions(encrypted), value = 0)]
    left: u8,
    #[characteristic(uuid = SINK_ASE, read, notify, permissions(encrypted), value = 0)]
    right: u8,
    #[characteristic(uuid = SOURCE_ASE, read, notify, permissions(encrypted), value = 0)]
    microphone: u8,
    #[characteristic(
        uuid = CONTROL_POINT,
        write,
        write_without_response,
        notify,
        permissions(encrypted),
        value = 0
    )]
    point: u8,
}

/// Common Audio: that it is there says enough.
#[gatt_service(uuid = COMMON_AUDIO)]
pub struct Common {}

/// Telephony and Media Audio: by its roles a PC knows the KVM for a headset.
#[gatt_service(uuid = TELEPHONY_AND_MEDIA)]
pub struct Roles {
    #[characteristic(uuid = ROLE, read, value = TMAP_ROLE)]
    role: [u8; 2],
}

/// Volume Control: the host's own volume, of its own sound alone.
#[gatt_service(uuid = VOLUME_CONTROL)]
pub struct VolumeControl {
    #[characteristic(uuid = VOLUME_STATE, read, notify, permissions(encrypted), value = [255, 0, 0])]
    state: [u8; 3],
    #[characteristic(uuid = VOLUME_POINT, write, permissions(encrypted), value = 0)]
    point: u8,
    #[characteristic(uuid = VOLUME_FLAGS, read, permissions(encrypted), value = Volume::FLAGS)]
    flags: u8,
}

/// The services whose values are here.
#[derive(Clone, Copy)]
pub struct Services<'a> {
    pub capabilities: &'a Capabilities,
    pub endpoints: &'a Endpoints,
    pub volume: &'a VolumeControl,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Attribute {
    Endpoint(usize),
    Point,
    Contexts,
    Volume,
    VolumePoint,
}

impl Services<'_> {
    fn endpoint(&self, i: usize) -> &Characteristic<u8> {
        [&self.endpoints.left, &self.endpoints.right, &self.endpoints.microphone][i]
    }

    fn attribute(&self, handle: u16) -> Option<Attribute> {
        if let Some(i) = (0..ENDPOINTS).find(|i| self.endpoint(*i).handle == handle) {
            return Some(Attribute::Endpoint(i));
        }
        match handle {
            h if h == self.endpoints.point.handle => Some(Attribute::Point),
            h if h == self.capabilities.available.handle => Some(Attribute::Contexts),
            h if h == self.volume.state.handle => Some(Attribute::Volume),
            h if h == self.volume.point.handle => Some(Attribute::VolumePoint),
            _ => None,
        }
    }

    /// Where the host switches the control point's answers on: it uses the KVM's sound.
    pub fn session(&self) -> Option<u16> {
        self.endpoints.point.cccd_handle
    }

    /// Every CCCD of the sound services.
    pub fn cccds(&self) -> [Option<u16>; ENDPOINTS + 3] {
        [
            self.endpoints.left.cccd_handle,
            self.endpoints.right.cccd_handle,
            self.endpoints.microphone.cccd_handle,
            self.endpoints.point.cccd_handle,
            self.capabilities.available.cccd_handle,
            self.volume.state.cccd_handle,
        ]
    }
}

/// How long a host's streams wait for another host's to end: the controller has room for one host's at a time. It gives
/// up on an unanswered request by itself after 5 s or so.
const WAIT: Duration = Duration::from_secs(3);
/// HCI's reasons to turn a stream down: limited resources, and terms the KVM doesn't take.
const NO_ROOM: u8 = 0x0D;
const NOT_KNOWN: u8 = 0x0F;
/// How often the hosts are looked after while one is connected.
const LOOK: Duration = Duration::from_millis(100);
/// Microphone frames in the controller, once it says what went out: with more this side is ahead of the host's clock.
const AHEAD: u16 = 3;

/// A host slot's.
struct Slot {
    /// Its connection.
    link: Option<u16>,
    server: Server,
    /// Kept while the host is away.
    volume: Volume,
    /// It uses the KVM's sound ([`Services::session`]).
    subscribed: bool,
    /// To be told: the control point's answers, the contexts, the volume; and whether the connection's interval no
    /// longer suits.
    answers: Vec<Answer, 4>,
    contexts: bool,
    volume_changed: bool,
    interval: bool,
}

/// A stream a host asked to connect.
struct Request {
    slot: usize,
    handle: u16,
    until: Instant,
}

struct Microphone {
    handle: u16,
    music: Music,
    sequence: u16,
    sent: u16,
    /// What the controller said went out; None: it hasn't said.
    done: Option<u16>,
}

pub struct Memory {
    slots: [Slot; MAX_HOSTS],
    offer: Offer,
    requests: Vec<Request, 4>,
    /// Streams nobody knows about, to be turned down.
    refused: Vec<u16, 4>,
    /// Who is heard, or hears.
    now: Option<(usize, Hearing)>,
    heard: Option<Heard>,
    microphone: Option<Microphone>,
    /// A packet that comes in pieces: its stream, whether it is good, and what has come.
    piece: (u16, bool, Vec<u8, { 2 * MAX_HEARD }>),
}

impl Memory {
    pub const fn new() -> Memory {
        const SLOT: Slot = Slot {
            link: None,
            server: Server::new(),
            volume: Volume::FULL,
            subscribed: false,
            answers: Vec::new(),
            contexts: false,
            volume_changed: false,
            interval: false,
        };
        Memory {
            slots: [SLOT; MAX_HOSTS],
            offer: Offer { sound: false, microphone: false },
            requests: Vec::new(),
            refused: Vec::new(),
            now: None,
            heard: None,
            microphone: None,
            piece: (0xFFFF, false, Vec::new()),
        }
    }
}

static MEMORY: AsyncMutex<CriticalSectionRawMutex, Option<&'static mut Memory>> = AsyncMutex::new(None);

/// Before the controller starts.
pub fn use_memory(m: &'static mut Memory) {
    if let Ok(mut a) = MEMORY.try_lock() {
        *a = Some(m);
    }
}

/// As `leaudio`'s: all on one executor, never held across an await.
fn with<R>(f: impl FnOnce(&mut Memory) -> R) -> R {
    let mut m = MEMORY.try_lock().expect("held across an await");
    f(m.as_deref_mut().expect("use_memory comes first"))
}

/// Something for [`run`] to do.
static WAKE: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// Something for a slot's connection to tell its host.
static TELL: [Signal<CriticalSectionRawMutex, ()>; MAX_HOSTS] = [const { Signal::new() }; MAX_HOSTS];

// The connection's side.

/// The slot's host connected, as `link`.
pub fn up(slot: usize, link: u16) {
    with(|m| {
        let offer = m.offer;
        let s = &mut m.slots[slot];
        s.server.reset();
        s.server.offer(offer);
        s.answers.clear();
        s.link = Some(link);
        (s.subscribed, s.contexts, s.volume_changed, s.interval) = (false, false, false, false);
    });
    TELL[slot].reset();
    WAKE.signal(());
}

/// Its connection `link` ended (nothing happens for an older one).
pub fn down(slot: usize, link: u16) {
    with(|m| {
        if m.slots[slot].link == Some(link) {
            m.slots[slot].link = None;
            m.slots[slot].subscribed = false;
            m.slots[slot].server.reset();
            m.requests.retain(|r| r.slot != slot);
        }
    });
    WAKE.signal(());
}

pub fn subscribed(slot: usize, on: bool) {
    with(|m| m.slots[slot].subscribed = on);
    WAKE.signal(());
}

/// Whether the host has a stream: its connection's events should then fall in with the streams'.
pub fn streams(slot: usize) -> bool {
    with(|m| m.slots[slot].server.busy())
}

/// What is offered now.
pub fn offer() -> Offer {
    with(|m| m.offer)
}

/// There is something for [`tell`].
pub async fn news(slot: usize) {
    TELL[slot].wait().await;
}

/// Answers a host's read or write if it is about its sound; otherwise the event comes back.
pub async fn serve<'c>(
    stack: &'static St,
    slot: usize,
    services: Services<'_>,
    conn: &Conn,
    event: GattEvent<'c, 'c, DefaultPacketPool>,
) -> Option<GattEvent<'c, 'c, DefaultPacketPool>> {
    let host = slot as u8 + 1;
    match event {
        GattEvent::Read(r) => {
            let value = match services.attribute(r.handle()) {
                Some(Attribute::Endpoint(i)) => with(|m| m.slots[slot].server.value(i)),
                Some(Attribute::Contexts) => copy(&offer().contexts()),
                Some(Attribute::Volume) => with(|m| copy(&m.slots[slot].volume.value())),
                _ => return Some(GattEvent::Read(r)),
            };
            let offset = match r.payload().incoming() {
                AttClient::Request(AttReq::ReadBlob { offset, .. }) => Some(offset as usize),
                _ => None,
            };
            let Some(rest) = value.get(offset.unwrap_or(0)..) else {
                if let Ok(reply) = r.reject(AttErrorCode::INVALID_OFFSET) {
                    crate::stall::watched(stack, host, reply.send()).await;
                }
                return None;
            };
            let data = &rest[..rest.len().min(conn.raw().att_mtu() as usize - 1)];
            // Not `accept_unprocessed`: as of trouble-host 0.8.0 it answers with nothing at all.
            let answer = if offset.is_some() { AttRsp::ReadBlob { data } } else { AttRsp::Read { data } };
            let _ = crate::stall::watched(stack, host, r.into_payload().reply(answer)).await;
            None
        }
        GattEvent::Write(w) => {
            let done = match services.attribute(w.handle()) {
                Some(Attribute::Point) => {
                    with(|m| {
                        let s = &mut m.slots[slot];
                        let answer = w.with_data(|_, d| s.server.write(d));
                        let _ = s.answers.push(answer);
                    });
                    Ok(())
                }
                Some(Attribute::VolumePoint) => with(|m| {
                    let s = &mut m.slots[slot];
                    let changed = w.with_data(|_, d| s.volume.write(d))?;
                    s.volume_changed |= changed;
                    if m.now.as_ref().is_some_and(|(n, h)| *n == slot && !h.streams.is_empty()) {
                        set_gain(&m.slots[slot].volume);
                    }
                    Ok(())
                }),
                _ => return Some(GattEvent::Write(w)),
            };
            let reply = match done {
                Ok(()) => w.accept_unprocessed(),
                Err(code) => w.reject(AttErrorCode::new(code)),
            };
            if let Ok(reply) = reply {
                crate::stall::watched(stack, host, reply.send()).await;
            }
            // The answer goes out behind the write's own response.
            TELL[slot].signal(());
            WAKE.signal(());
            None
        }
        e => Some(e),
    }
}

fn copy(b: &[u8]) -> Value {
    Value::from_slice(b).unwrap_or_default()
}

fn set_gain(v: &Volume) {
    crate::wireless().set_input_gain(Gain { percent: v.percent(), muted: v.muted }.gain());
}

/// Tells the host what has changed: answers first, then the endpoints they were about. Whether the connection should be
/// asked for another interval.
pub async fn tell(stack: &'static St, slot: usize, services: Services<'_>, conn: &Conn) -> bool {
    let host = slot as u8 + 1;
    loop {
        let next = with(|m| {
            let offer = m.offer;
            let s = &mut m.slots[slot];
            if !s.answers.is_empty() {
                return Some((Attribute::Point, copy(&s.answers.remove(0))));
            }
            if let Some(i) = s.server.take_changed() {
                return Some((Attribute::Endpoint(i), s.server.value(i)));
            }
            if core::mem::take(&mut s.contexts) {
                return Some((Attribute::Contexts, copy(&offer.contexts())));
            }
            core::mem::take(&mut s.volume_changed).then(|| (Attribute::Volume, copy(&s.volume.value())))
        });
        let Some((what, value)) = next else { break };
        // Each only if the host switched it on.
        let send = async {
            match what {
                Attribute::Endpoint(i) => services.endpoint(i).notify_raw(conn, &value, false).await,
                Attribute::Point => services.endpoints.point.notify_raw(conn, &value, false).await,
                Attribute::Contexts => services.capabilities.available.notify_raw(conn, &value, false).await,
                Attribute::Volume => services.volume.state.notify_raw(conn, &value, false).await,
                Attribute::VolumePoint => Ok(()),
            }
        };
        let _ = crate::stall::watched(stack, host, send).await;
    }
    // [`next`] waits for this.
    WAKE.signal(());
    with(|m| core::mem::take(&mut m.slots[slot].interval))
}

// The controller's side.

/// A packet from the controller: whether it was about a host's stream, and nobody else's.
pub fn take(p: &ControllerToHostPacket) -> bool {
    let ControllerToHostPacket::Event(e) = p else { return false };
    let handle = |lo, hi| u16::from_le_bytes([lo, hi]) & 0x0FFF;
    let ours = with(|m| match (e.kind.0, e.data) {
        // LE Meta, CIS Request: the connection, the stream's handle, the numbers of its group and in it.
        (0x3E, &[0x1A, a, b, c, d, cig, cis, ..]) => {
            let (link, stream) = (handle(a, b), handle(c, d));
            let slot = m.slots.iter().position(|s| s.link == Some(link));
            let known = slot.filter(|&i| m.slots[i].server.requested(cig, cis, stream));
            match known {
                Some(slot) => {
                    let _ = m.requests.push(Request { slot, handle: stream, until: Instant::now() + WAIT });
                }
                None => {
                    let _ = m.refused.push(stream);
                }
            }
            true
        }
        // CIS Established.
        (0x3E, &[0x19, status, lo, hi, ..]) => {
            let h = handle(lo, hi);
            let s = m.slots.iter_mut().find(|s| s.server.has(h));
            s.map(|s| s.server.connected(h, status == 0)).is_some()
        }
        // Disconnection Complete.
        (0x05, &[0, lo, hi, _]) => {
            let h = handle(lo, hi);
            m.requests.retain(|r| r.handle != h);
            let s = m.slots.iter_mut().find(|s| s.server.has(h));
            s.map(|s| s.server.disconnected(h)).is_some()
        }
        // Number of Completed Packets, which the others want as well.
        (0x13, &[n, ref rest @ ..]) => {
            if let Some(mic) = &mut m.microphone {
                for &[a, b, c, d] in rest.as_chunks::<4>().0.iter().take(n as usize) {
                    if handle(a, b) == mic.handle {
                        mic.done = Some(mic.done.unwrap_or(0).wrapping_add(u16::from_le_bytes([c, d])));
                    }
                }
            }
            false
        }
        _ => false,
    });
    if ours {
        WAKE.signal(());
    }
    ours
}

/// A stream's packet, without the byte that says what it is: a host's sound. False: it is none of a host's.
pub fn take_sound(packet: &[u8]) -> bool {
    let Some((&[a, b, _, _], mut data)) = packet.split_first_chunk::<4>() else { return false };
    let head = u16::from_le_bytes([a, b]);
    let handle = head & 0x0FFF;
    with(|m| {
        let Memory { now, heard, piece, .. } = m;
        let streams = now.as_ref().map_or(&[][..], |(_, h)| &h.streams);
        let Some((_, channels)) = streams.iter().find(|s| s.0 == handle) else {
            // One that isn't heard yet, or no longer.
            return m.slots.iter().any(|s| s.server.has(handle));
        };
        // Bits 12 and 13: the first piece (0), one more (1), the whole (2), the last piece (3).
        let part = head >> 12 & 3;
        if part & 1 == 0 {
            // Bit 14: a time stamp comes first. Then the packet's number and its length, with its state in bits 14, 15.
            if head >> 14 & 1 != 0 {
                data = data.get(4..).unwrap_or(&[]);
            }
            let Some((&[_, _, lo, hi], rest)) = data.split_first_chunk::<4>() else { return true };
            *piece = (handle, u16::from_le_bytes([lo, hi]) >> 14 == 0 && !rest.is_empty(), Vec::new());
            data = rest;
        } else if piece.0 != handle {
            return true;
        }
        piece.1 &= piece.2.extend_from_slice(data).is_ok();
        if part < 2 {
            return true;
        }
        let w = crate::wireless();
        if let Some(h) = heard
            && w.plays(Radio::Le, RATE)
        {
            h.receive(sides(*channels), piece.1.then_some(&piece.2), Instant::now().as_micros(), &w.input);
        }
        piece.0 = 0xFFFF;
        true
    })
}

enum Job {
    Accept(u16),
    Reject(u16, u8),
    Slot(usize, Do),
}

/// The next thing for the controller.
fn next(m: &mut Memory) -> Option<Job> {
    if let Some(h) = m.refused.pop() {
        return Some(Job::Reject(h, NOT_KNOWN));
    }
    if let Some(r) = m.requests.first() {
        let (slot, handle, late) = (r.slot, r.handle, Instant::now() >= r.until);
        let mut others = false;
        for (_, s) in m.slots.iter_mut().enumerate().filter(|(i, s)| *i != slot && s.server.busy()) {
            others = true;
            s.server.give_way();
        }
        if !others || late {
            m.requests.remove(0);
            return Some(if others { Job::Reject(handle, NO_ROOM) } else { Job::Accept(handle) });
        }
    }
    let now = Instant::now().as_millis();
    for (i, s) in m.slots.iter_mut().enumerate().filter(|(_, s)| s.link.is_some()) {
        // Each state is told before the next one comes.
        if s.server.changed() {
            TELL[i].signal(());
            continue;
        }
        if let Some(d) = s.server.poll(now) {
            return Some(Job::Slot(i, d));
        }
        if s.server.changed() {
            TELL[i].signal(());
        }
    }
    None
}

async fn act(hci: &'static Hci, j: Job) {
    match j {
        Job::Accept(handle) => {
            if !start(hci, "accepting a host's stream", LeAcceptCisRequest::new(ConnHandle::new(handle))).await {
                ended(handle);
            }
        }
        Job::Reject(handle, reason) => {
            log::line(format_args!("LE Audio: a host's stream turned down ({reason:#04x})"));
            sync(hci, "turning a host's stream down", LeRejectCisRequest::new(ConnHandle::new(handle), reason)).await;
            ended(handle);
        }
        Job::Slot(slot, Do::Attach { handle, to_host }) => {
            let ok = attach(hci, handle, to_host).await;
            with(|m| m.slots[slot].server.attached(handle, to_host, ok));
        }
        Job::Slot(_, Do::Disconnect(handle)) => disconnect(hci, handle).await,
    }
}

fn ended(handle: u16) {
    with(|m| {
        if let Some(s) = m.slots.iter_mut().find(|s| s.server.has(handle)) {
            s.server.connected(handle, false);
        }
    });
}

/// The settings, who plays and who records: the mix's side of it, and the host's entry in the KVM's list.
fn look(m: &mut Memory) {
    let w = crate::wireless();
    let (sound, microphone) = w.offered();
    let offer = Offer { sound, microphone };
    if offer != m.offer {
        m.offer = offer;
        for (s, tell) in m.slots.iter_mut().zip(&TELL).filter(|(s, _)| s.link.is_some()) {
            s.server.offer(offer);
            s.contexts = true;
            tell.signal(());
        }
        ble::advertise_again();
    }
    // A phone that started since has the input now.
    if m.heard.is_some()
        && !w.plays(Radio::Le, RATE)
        && let Some((slot, _)) = &m.now
    {
        m.slots[*slot].server.give_way();
    }
    let now = (0..MAX_HOSTS).find_map(|i| Some((i, m.slots[i].server.hearing()?)));
    if now != m.now {
        let plays = |n: &Option<(usize, Hearing)>| {
            n.as_ref().filter(|(_, h)| !h.streams.is_empty()).map(|(i, h)| (*i, h.streams.clone(), h.setting))
        };
        let records = |n: &Option<(usize, Hearing)>| n.as_ref().and_then(|(i, h)| Some((*i, h.microphone?)));
        let (played, recorded) = (plays(&m.now), records(&m.now));
        if plays(&now) != played {
            m.heard = plays(&now).and_then(|(slot, streams, setting)| {
                let all = streams.iter().flat_map(|(_, c)| sides(*c));
                let h = Heard::new(setting.hz, all.copied())?;
                if played.is_none() {
                    w.start_input(Radio::Le, RATE);
                }
                set_gain(&m.slots[slot].volume);
                log::line(format_args!(
                    "host {}: plays, {} stream(s), {} Hz, {} octets a channel",
                    slot + 1,
                    streams.len(),
                    setting.hz,
                    setting.octets
                ));
                Some(h)
            });
            if m.heard.is_none() {
                w.stop_input(Radio::Le);
            }
        }
        if records(&now) != recorded {
            for i in 0..MAX_HOSTS {
                w.set_recording(i, records(&now).is_some_and(|r| r.0 == i));
            }
            w.host_microphone.skip_to(0);
            m.microphone = records(&now).and_then(|(slot, (handle, setting))| {
                let music = Music::new(setting.hz, setting.octets, [Side::Mono])?;
                log::line(format_args!("host {}: records, {} Hz", slot + 1, setting.hz));
                Some(Microphone { handle, music, sequence: 0, sent: 0, done: None })
            });
        }
        let slots = (m.now.as_ref().map(|n| n.0), now.as_ref().map(|n| n.0));
        if slots.0 != slots.1 {
            for i in [slots.0, slots.1].into_iter().flatten() {
                m.slots[i].interval = true;
                TELL[i].signal(());
            }
        }
        m.now = now;
    }
    for (i, s) in m.slots.iter().enumerate() {
        let me = m.now.as_ref().filter(|(n, _)| *n == i).map(|(_, h)| h);
        let bit = |on: bool, bit: u8| if on { bit } else { 0 };
        let flags = bit(s.link.is_some() && s.subscribed && (offer.sound || offer.microphone), host_flags::SOUND)
            | bit(me.is_some_and(|h| !h.streams.is_empty()), host_flags::PLAYS)
            | bit(me.is_some_and(|h| h.microphone.is_some()), host_flags::RECORDS);
        ble::sound_flags(i, flags);
    }
}

/// The next 10 ms of the microphone.
async fn send(hci: &'static Hci) {
    // The host's clock sets the pace, and the controller says how it goes: a frame less or more now and then.
    let frames = with(|m| {
        m.microphone.as_ref().map_or(0, |mic| match mic.done.map(|d| mic.sent.wrapping_sub(d)) {
            Some(n) if n >= AHEAD => 0,
            Some(0) => 2,
            _ => 1,
        })
    });
    for _ in 0..frames {
        let next = with(|m| {
            let mic = m.microphone.as_mut()?;
            mic.music.next(&crate::wireless().host_microphone);
            let sequence = mic.sequence;
            mic.sequence = sequence.wrapping_add(1);
            mic.sent = mic.sent.wrapping_add(1);
            Some((mic.handle, sequence, Vec::<u8, 100>::from_slice(mic.music.frame(Side::Mono)).ok()?))
        });
        if let Some((handle, sequence, frame)) = next {
            write_sdu(hci, handle, sequence, &frame).await;
        }
    }
}

/// Looks after the hosts' streams, and sends the microphone.
#[embassy_executor::task]
pub async fn run(hci: &'static Hci) {
    let mut pace = Ticker::every(Duration::from_millis(10));
    let mut speaking = false;
    loop {
        with(look);
        while let Some(j) = with(next) {
            act(hci, j).await;
        }
        with(look);
        if with(|m| m.microphone.is_some()) {
            if !core::mem::replace(&mut speaking, true) {
                pace.reset();
            } else {
                pace.next().await;
            }
            send(hci).await;
            continue;
        }
        speaking = false;
        let present = with(|m| m.slots.iter().any(|s| s.link.is_some()));
        // The settings come from the other core, which doesn't wake this one.
        select(WAKE.wait(), Timer::after(if present { LOOK } else { 5 * LOOK })).await;
    }
}
