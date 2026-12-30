//! LE Audio (feature `le-audio`, the ESP32-S31 port only): the KVM's mix to a headset or a pair of earbuds over
//! Bluetooth LE, and their microphone back.
//!
//! - **The devices** are paired and bonded with the others ([`crate::devices`]); an audio device's connection then runs
//!   [`session`]: it reads what the device can do, and carries the messages between its services and the group.
//! - **The group** of streams (`kvm_leaudio::group`) says what is to be done; [`run`] does it on the controller, and
//!   sends the mix, 10 ms at a time. What the microphone sends is decoded where it comes in ([`take_sound`]).
//! - **Earbuds** are two devices with one set key: once the first is paired, the other is looked for ([`belongs`]) and
//!   paired without being asked for.
//! - **One headset at a time**, this one or a Classic one: whoever was first (`kvm_audio::wireless::Radio`).
//!
//! The streams' commands go to the controller directly, next to the two hosts' (`firmware/esp32/src/split.rs`), and
//! their events are taken out before the LE stack sees them ([`take`]).

// bt-hci's `cmd!` checks a `defmt` feature of the crate it is used in.
#![allow(unexpected_cfgs)]

use bt_hci::cmd::le::{LeRemoveCig, LeSetupIsoDataPath};
use bt_hci::cmd::link_control::Disconnect;
use bt_hci::cmd::{self, AsyncCmd, SyncCmd};
use bt_hci::controller::{Controller as _, ControllerCmdAsync, ControllerCmdSync};
use bt_hci::data::IsoPacket;
use bt_hci::param::{CigId, CodecId, ConnHandle, DataPathDirection, DataPathId, DisconnectReason, ExtDuration};
use bt_hci::{ControllerToHostPacket, FromHciBytes, WriteHci};
use embassy_futures::select::{Either3, select, select3};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::mutex::Mutex as AsyncMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Ticker, Timer};
use heapless::Vec;
use kvm_audio::le::{Channel as Side, MAX_OCTETS, Music, Speech};
use kvm_audio::wireless::{Radio, SPEECH_HZ};
use kvm_leaudio::ascs::{self, Message};
use kvm_leaudio::csis::{self, SetKey};
use kvm_leaudio::group::{Channels, Do, GROUP, Group, MEMBERS, Member, Parameters, Playing};
use kvm_leaudio::{ad, pacs, uuid};
use trouble_host::prelude::{CharacteristicProp, Uuid};

use crate::devices::Client;
use crate::log;
use crate::split::Hci;

/// Silence after which the streams stop, which leaves the radio to the mice.
const QUIET: Duration = Duration::from_secs(5);
/// Frames of the mix kept for the start of a stream.
const KEEP: usize = 960;
/// How often the group is looked after without streams.
const LOOK: Duration = Duration::from_millis(100);
/// How long after the first earbud was paired the other one is looked for, and how often it is tried.
const SEEK: Duration = Duration::from_secs(60);
const SEEK_TRIES: u8 = 3;
/// SDUs in the controller at the start: one more than is due, for when this side is late.
const AHEAD: usize = 2;
/// The longest SDU: two channels.
const MAX_SDU: usize = 2 * MAX_OCTETS;

/// Parameters as they go out: bt-hci's own commands for these streams don't have the specification's layout (0.10.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Raw<'a>(&'a [u8]);

impl WriteHci for Raw<'_> {
    fn size(&self) -> usize {
        self.0.len()
    }

    fn write_hci<W: embedded_io::Write>(&self, mut w: W) -> Result<(), W::Error> {
        w.write_all(self.0)
    }

    async fn write_hci_async<W: embedded_io_async::Write>(&self, mut w: W) -> Result<(), W::Error> {
        w.write_all(self.0).await
    }
}

bt_hci::cmd! {
    /// LE Set CIG Parameters, for one stream: the group, the count, its handle.
    SetGroupOfOne(LE, 0x0062) {
        Params<'a> = Raw<'a>;
        Return = [u8; 4];
    }
}

bt_hci::cmd! {
    /// The same for two streams.
    SetGroupOfTwo(LE, 0x0062) {
        Params<'a> = Raw<'a>;
        Return = [u8; 6];
    }
}

bt_hci::cmd! {
    /// LE Create CIS: the count, then each stream's handle and its connection's.
    CreateStreams(LE, 0x0064) {
        Params<'a> = Raw<'a>;
    }
}

/// The set the group's earbuds belong to.
struct Set {
    key: SetKey,
    size: u8,
}

/// The group, the codec and what they are at: the caller has the memory for it ([`use_memory`]).
pub struct Memory {
    group: Group,
    set: Option<Set>,
    /// Looking for the other earbud: until when, and how many tries are left.
    seek: Option<(Instant, u8)>,
    /// The members' connections.
    links: [Option<u16>; MEMBERS],
    /// Since when there is nothing to hear.
    quiet: Option<Instant>,
    /// The streams, the codec for them, and the number of the next SDU.
    playing: Option<Playing>,
    music: Option<Music>,
    sequence: u16,
    speech: Option<Speech>,
}

impl Memory {
    pub const fn new() -> Memory {
        Memory {
            group: Group::new(),
            set: None,
            seek: None,
            links: [None; MEMBERS],
            quiet: None,
            playing: None,
            music: None,
            sequence: 0,
            speech: None,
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

/// [`MEMORY`], for [`run`], the sessions and what comes from the controller: they are all on one executor and never
/// hold it across an await, so it is always free.
fn with<R>(f: impl FnOnce(&mut Memory) -> R) -> R {
    let mut m = MEMORY.try_lock().expect("held across an await");
    f(m.as_deref_mut().expect("use_memory comes first"))
}

/// Something happened that the group may have been waiting for.
static WAKE: Signal<CriticalSectionRawMutex, ()> = Signal::new();
/// What goes to each member's control point.
static WRITES: [Channel<CriticalSectionRawMutex, Message, 8>; MEMBERS] = [const { Channel::new() }; MEMBERS];

// The controller's side.

/// A packet from the controller: whether it is about one of the streams (then the LE stack doesn't get it).
pub fn take(p: &ControllerToHostPacket) -> bool {
    let ControllerToHostPacket::Event(e) = p else { return false };
    // The hosts' streams first: they know theirs.
    if crate::hostsound::take(p) {
        return true;
    }
    let handle = |lo, hi| u16::from_le_bytes([lo, hi]) & 0x0FFF;
    let ours = match (e.kind.0, e.data) {
        // LE Meta, CIS Established.
        (0x3E, &[0x19, status, lo, hi, ..]) => {
            with(|m| m.group.connected(handle(lo, hi), status == 0));
            true
        }
        // Disconnection Complete.
        (0x05, &[0, lo, hi, _]) => with(|m| m.group.disconnected(handle(lo, hi))),
        _ => false,
    };
    if ours {
        WAKE.signal(());
    }
    ours
}

/// A stream's packet as the controller sends it, without the byte that says what it is: a host's sound, or the
/// headset's microphone.
pub fn take_sound(packet: &[u8]) {
    if crate::hostsound::take_sound(packet) {
        return;
    }
    let Some((&[a, b, _, _], mut data)) = packet.split_first_chunk::<4>() else { return };
    let head = u16::from_le_bytes([a, b]);
    // Bit 14: a time stamp comes first. Bits 12 and 13: 2, the whole SDU, which a frame of 40 octets always is.
    if head >> 14 & 1 != 0 {
        data = data.get(4..).unwrap_or(&[]);
    }
    let Some((&[_, _, lo, hi], sdu)) = data.split_first_chunk::<4>() else { return };
    let length = u16::from_le_bytes([lo, hi]);
    // Bits 14 and 15: 0, it came whole.
    let whole = length >> 14 == 0 && head >> 12 & 3 == 2 && !sdu.is_empty();
    with(|m| {
        if m.playing.as_ref().is_some_and(|p| p.microphone == Some(head & 0x0FFF))
            && let Some(s) = &mut m.speech
        {
            s.receive(whole.then_some(sdu), &crate::wireless().microphone);
        }
    });
}

fn ok<T, E: core::fmt::Debug>(what: &str, r: Result<T, cmd::Error<E>>) -> Option<T> {
    r.inspect_err(|e| log::line(format_args!("LE Audio: {what} failed ({e:?})"))).ok()
}

pub async fn sync<C: SyncCmd>(hci: &'static Hci, what: &str, c: C) -> Option<C::Return>
where
    Hci: ControllerCmdSync<C>,
{
    ok(what, c.exec(hci).await)
}

pub async fn start<C: AsyncCmd>(hci: &'static Hci, what: &str, c: C) -> bool
where
    Hci: ControllerCmdAsync<C>,
{
    ok(what, c.exec(hci).await).is_some()
}

/// LE Set CIG Parameters: the streams' handles.
async fn make(hci: &'static Hci, p: &Parameters) -> Option<Vec<u16, 2>> {
    let (interval, out, back) = (ascs::INTERVAL.to_le_bytes(), p.latency_out.to_le_bytes(), p.latency_in.to_le_bytes());
    let mut b = Vec::<u8, { 15 + 2 * 9 }>::new();
    let _ = b.push(GROUP);
    // Both ways.
    let _ = b.extend_from_slice(&interval[..3]);
    let _ = b.extend_from_slice(&interval[..3]);
    // The devices' clocks: 251 to 500 ppm at worst; one stream after the other.
    let _ = b.extend_from_slice(&[0, 0, p.framed as u8, out[0], out[1], back[0], back[1], p.streams.len() as u8]);
    for s in &p.streams {
        let (out, back) = (s.sdu_out.to_le_bytes(), s.sdu_in.to_le_bytes());
        let _ = b.extend_from_slice(&[s.cis, out[0], out[1], back[0], back[1], p.phy, p.phy]);
        let _ = b.extend_from_slice(&[s.retransmissions_out, s.retransmissions_in]);
    }
    let handle = |b: &[u8]| u16::from_le_bytes([b[0], b[1]]) & 0x0FFF;
    if p.streams.len() == 1 {
        let r = sync(hci, "the group", SetGroupOfOne::new(Raw(&b))).await?;
        Vec::from_slice(&[handle(&r[2..])]).ok()
    } else {
        let r = sync(hci, "the group", SetGroupOfTwo::new(Raw(&b))).await?;
        Vec::from_slice(&[handle(&r[2..]), handle(&r[4..])]).ok()
    }
}

/// Attaches this side's data to a stream: `out` for what goes to the other device.
pub async fn attach(hci: &'static Hci, handle: u16, out: bool) -> bool {
    // Seen from the controller: its input is what goes out.
    let way = if out { DataPathDirection::Input } else { DataPathDirection::Output };
    // The host has the codec: the controller passes the frames on as they are ("transparent").
    let codec = CodecId { coding_format: 0x03, company_id: 0, vendor_specific_codec_id: 0 };
    let delay = ExtDuration::from_u32(0);
    let path = LeSetupIsoDataPath::new(ConnHandle::new(handle), way, DataPathId::HCI, codec, delay, &[]);
    sync(hci, "the data path", path).await.is_some()
}

pub async fn disconnect(hci: &'static Hci, handle: u16) {
    let c = Disconnect::new(ConnHandle::new(handle), DisconnectReason::RemoteUserTerminatedConn);
    // Refused, it is gone already, and its event comes or came; without one the group's time runs out.
    sync(hci, "disconnecting", c).await;
}

/// One frame's packet, number `sequence`, to a stream.
pub async fn write_sdu(hci: &'static Hci, handle: u16, sequence: u16, sdu: &[u8]) {
    let mut b = Vec::<u8, { 8 + MAX_SDU }>::new();
    // The handle, with a whole SDU (2) and no time stamp; the length; the number; the SDU's length.
    let _ = b.extend_from_slice(&(handle | 2 << 12).to_le_bytes());
    let _ = b.extend_from_slice(&(sdu.len() as u16 + 4).to_le_bytes());
    let _ = b.extend_from_slice(&sequence.to_le_bytes());
    let _ = b.extend_from_slice(&(sdu.len() as u16).to_le_bytes());
    let _ = b.extend_from_slice(sdu);
    if let Ok((p, _)) = IsoPacket::from_hci_bytes(&b) {
        let _ = hci.write_iso_data(&p).await;
    }
}

/// Does what the group asks for, and tells it what came of it.
async fn act(hci: &'static Hci, d: Do) {
    match d {
        Do::Write(m, message) => {
            if WRITES[m].try_send(message).is_err() {
                with(|s| s.group.write_failed(m));
            }
        }
        Do::Make(p) => {
            let handles = make(hci, &p).await;
            with(|m| m.group.made(handles.as_deref()));
        }
        Do::Connect(pairs) => {
            let mut b = Vec::<u8, { 1 + 2 * 4 }>::new();
            let _ = b.push(pairs.len() as u8);
            for (stream, link) in &pairs {
                let _ = b.extend_from_slice(&stream.to_le_bytes());
                let _ = b.extend_from_slice(&link.to_le_bytes());
            }
            let ok = start(hci, "connecting", CreateStreams::new(Raw(&b))).await;
            with(|m| m.group.connecting(ok));
        }
        Do::Attach { handle, out } => {
            let ok = attach(hci, handle, out).await;
            with(|m| m.group.attached(ok));
        }
        Do::Disconnect(handle) => disconnect(hci, handle).await,
        Do::Remove => {
            sync(hci, "removing the group", LeRemoveCig::new(CigId::new(GROUP))).await;
            with(|m| m.group.removed());
        }
    }
}

/// What the mix needs to know and what it wants; the codec for streams that started, or none when they ended.
fn look(m: &mut Memory) {
    let w = crate::wireless();
    let now = m.group.playing();
    if now != m.playing {
        (m.music, m.speech, m.sequence) = (None, None, 0);
        if let Some(p) = &now {
            let sides = p.streams.iter().flat_map(|(_, c)| sides(*c));
            m.music = Music::new(p.setting.hz, p.setting.octets, sides.copied());
            m.speech = p.microphone.and_then(|_| Speech::new());
            log::line(format_args!(
                "LE Audio: {} stream(s), {} Hz, {} octets a channel{}",
                p.streams.len(),
                p.setting.hz,
                p.setting.octets,
                if p.microphone.is_some() { ", with the microphone" } else { "" }
            ));
        }
        m.playing = now;
    }
    if let Some(f) = m.group.take_fault() {
        log::line(format_args!("LE Audio: {f:?}"));
    }
    if m.links.iter().all(Option::is_none) {
        w.leave_headset(Radio::Le);
        m.group.want(false, false);
        return;
    }
    if !w.take_headset(Radio::Le) {
        m.group.want(false, false);
        return;
    }
    let microphone = m.playing.as_ref().is_some_and(|p| p.microphone.is_some());
    w.headset.set(true, m.playing.is_some());
    w.set_has_microphone(m.group.has_microphone());
    w.set_voice(microphone);
    if w.sounding() {
        m.quiet = None;
    }
    let sound = w.sounding() || m.playing.is_some() && m.quiet.get_or_insert_with(Instant::now).elapsed() < QUIET;
    m.group.want(sound, w.microphone_wanted());
    if m.playing.is_none() {
        w.output.skip_to(KEEP);
    }
}

pub fn sides(c: Channels) -> &'static [Side] {
    match c {
        Channels::Left => &[Side::Left],
        Channels::Right => &[Side::Right],
        Channels::Stereo => &[Side::Left, Side::Right],
        Channels::Mono => &[Side::Mono],
    }
}

/// The next 10 ms of the mix to each stream.
async fn send(hci: &'static Hci) {
    let mut packets = Vec::<(u16, Vec<u8, MAX_SDU>), 2>::new();
    let sequence = with(|m| {
        let (Some(p), Some(music)) = (&m.playing, &mut m.music) else { return 0 };
        music.next(&crate::wireless().output);
        for (handle, channels) in &p.streams {
            let mut b = Vec::new();
            for s in sides(*channels) {
                let _ = b.extend_from_slice(music.frame(*s));
            }
            let _ = packets.push((*handle, b));
        }
        m.sequence = m.sequence.wrapping_add(1);
        m.sequence.wrapping_sub(1)
    });
    for (handle, sdu) in &packets {
        write_sdu(hci, *handle, sequence, sdu).await;
    }
}

/// Looks after the group, and plays. The radio's clock and this side's timer come from one crystal, so a frame every
/// 10 ms is neither too many nor too few.
#[embassy_executor::task]
pub async fn run(hci: &'static Hci) {
    let mut pace = Ticker::every(Duration::from_micros(ascs::INTERVAL as u64));
    let mut played = false;
    loop {
        with(look);
        while let Some(d) = with(|m| m.group.poll(Instant::now().as_millis())) {
            act(hci, d).await;
        }
        with(look);
        let playing = with(|m| m.playing.is_some());
        if playing {
            if !core::mem::replace(&mut played, true) {
                pace.reset();
                for _ in 1..AHEAD {
                    send(hci).await;
                }
            } else {
                pace.next().await;
            }
            send(hci).await;
            continue;
        }
        played = false;
        let present = with(|m| m.links.iter().any(Option::is_some));
        let look_again = async { if present { Timer::after(LOOK).await } else { core::future::pending().await } };
        select(WAKE.wait(), look_again).await;
    }
}

// The devices' side.

/// The characteristics of a device that notify something here.
#[derive(Default)]
struct Handles {
    endpoints: Vec<u16, 4>,
    control: u16,
    without_response: bool,
    contexts: u16,
}

type Read = (Member, Handles, Option<Set>, Vec<Vec<u8, 64>, 4>);

/// Whether the device has stream endpoints.
pub async fn is_audio(client: &Client) -> bool {
    client.services_by_uuid(&Uuid::new_short(uuid::STREAM_CONTROL)).await.is_ok_and(|s| !s.is_empty())
}

/// Reads what the device can do, and switches its notifications on. None: it lacks something.
async fn read(client: &Client, link: u16, ltk: &[u8; 16]) -> Option<Read> {
    let short = Uuid::new_short;
    let (mut member, mut h) = (Member { link, set_size: 1, ..Member::default() }, Handles::default());
    let mut buf = [0u8; 256];

    let services = client.services_by_uuid(&short(uuid::CAPABILITIES)).await.ok()?;
    for c in &client.characteristics::<12>(services.first()?).await.ok()? {
        let is = |u| c.uuid == short(u);
        if !(is(uuid::SINK_PAC)
            || is(uuid::SOURCE_PAC)
            || is(uuid::SINK_LOCATIONS)
            || is(uuid::SOURCE_LOCATIONS)
            || is(uuid::AVAILABLE_CONTEXTS))
        {
            continue;
        }
        let n = client.read_handle(c.handle, &mut buf).await.ok()?;
        let value = &buf[..n];
        let locations = value.first_chunk::<4>().map_or(0, |b| u32::from_le_bytes(*b));
        if is(uuid::SINK_PAC) {
            member.plays.records.add(value);
        } else if is(uuid::SOURCE_PAC) {
            member.records.records.add(value);
        } else if is(uuid::SINK_LOCATIONS) {
            member.plays.locations = locations;
        } else if is(uuid::SOURCE_LOCATIONS) {
            member.records.locations = locations;
        } else {
            member.contexts = pacs::contexts(value)?;
            h.contexts = c.handle;
            if let Some(cccd) = c.cccd_handle {
                client.write_handle(cccd, &[1, 0]).await.ok()?;
            }
        }
    }

    let mut values = Vec::new();
    let services = client.services_by_uuid(&short(uuid::STREAM_CONTROL)).await.ok()?;
    for c in &client.characteristics::<12>(services.first()?).await.ok()? {
        let plays = c.uuid == short(uuid::SINK_ASE);
        if c.uuid == short(uuid::CONTROL_POINT) {
            h.control = c.handle;
            h.without_response = !c.props.any(&[CharacteristicProp::Write]);
        } else if plays || c.uuid == short(uuid::SOURCE_ASE) {
            let side = if plays { &mut member.plays } else { &mut member.records };
            if side.endpoints.is_full() {
                continue;
            }
            client.write_handle(c.cccd_handle?, &[1, 0]).await.ok()?;
            let n = client.read_handle(c.handle, &mut buf).await.ok()?;
            let (id, ..) = ascs::status(&buf[..n])?;
            let _ = side.endpoints.push(id);
            let _ = h.endpoints.push(c.handle);
            let _ = values.push(Vec::from_slice(&buf[..n.min(64)]).ok()?);
            continue;
        } else {
            continue;
        }
        client.write_handle(c.cccd_handle?, &[1, 0]).await.ok()?;
    }
    if h.control == 0 || member.plays.endpoints.is_empty() || member.plays.records.is_empty() {
        return None;
    }

    let mut set = None;
    if let Ok(services) = client.services_by_uuid(&short(uuid::COORDINATED_SET)).await
        && let Some(s) = services.first()
        && let Ok(chars) = client.characteristics::<8>(s).await
    {
        let (mut key, mut size) = (None, 2);
        for c in &chars {
            if c.uuid == short(uuid::SET_KEY) {
                let n = client.read_handle(c.handle, &mut buf).await.unwrap_or(0);
                key = csis::set_key(&buf[..n], ltk);
            } else if c.uuid == short(uuid::SET_SIZE)
                && client.read_handle(c.handle, &mut buf).await.is_ok_and(|n| n > 0)
            {
                size = buf[0];
            }
        }
        member.set_size = size.max(1);
        set = key.map(|key| Set { key, size });
    }
    Some((member, h, set, values))
}

/// Puts a device into the group: which member it is; None while another headset is in it. `new`: it was just paired.
fn join(link: u16, new: bool, member: &Member, set: &Option<Set>, values: &[Vec<u8, 64>]) -> Option<usize> {
    let i = with(|m| {
        let alone = m.links.iter().all(Option::is_none);
        let same = matches!((&m.set, set), (Some(a), Some(b)) if a.key == b.key);
        if !alone && !same {
            return None;
        }
        let i = m.links.iter().position(Option::is_none)?;
        if alone {
            m.set = set.as_ref().map(|s| Set { key: s.key, size: s.size });
        }
        let all = m.set.as_ref().is_none_or(|s| m.links.iter().flatten().count() + 1 >= s.size as usize);
        if all {
            m.seek = None;
        } else if new {
            m.seek = Some((Instant::now() + SEEK, SEEK_TRIES));
        }
        while WRITES[i].try_receive().is_ok() {}
        m.links[i] = Some(link);
        m.group.join(i, member.clone());
        for v in values {
            m.group.endpoint(i, v);
        }
        Some(i)
    });
    WAKE.signal(());
    i
}

/// The device's connection `link` ended: it leaves the group, if it was in it.
pub fn left(link: u16) {
    with(|m| {
        if let Some(i) = m.links.iter().position(|l| *l == Some(link)) {
            m.links[i] = None;
            m.group.leave(i);
        }
    });
    WAKE.signal(());
}

/// The other earbud of the pair is being looked for.
pub fn seeking() -> bool {
    with(|m| m.seek.is_some_and(|(until, tries)| tries > 0 && Instant::now() < until))
}

/// An advertisement of the other earbud, to be paired; it counts as a try.
pub fn belongs(data: &[u8]) -> bool {
    if !seeking() {
        return false;
    }
    let Some(id) = ad::parse(data).set else { return false };
    with(|m| {
        let ours = m.set.as_ref().is_some_and(|s| csis::resolves(&s.key, &id));
        if ours && let Some((_, tries)) = &mut m.seek {
            *tries -= 1;
        }
        ours
    })
}

/// An audio device's connection, encrypted: until its end, or an error. `ready` once the group has it.
pub async fn session(slot: usize, link: u16, new: bool, ltk: [u8; 16], client: &Client, ready: impl Fn()) {
    let dev = slot + 1;
    // Before the notifications are switched on, so that none is missed.
    let Ok(mut listener) = client.listen_all() else { return };
    let Some((member, h, set, values)) = read(client, link, &ltk).await else {
        log::line(format_args!("device {dev}: no LE Audio the KVM can use"));
        return;
    };
    log::line(format_args!(
        "device {dev}: LE Audio, plays on {} endpoint(s) at {:#x}, records on {}{}",
        member.plays.endpoints.len(),
        member.plays.locations,
        member.records.endpoints.len(),
        if set.is_some() { ", one of a set" } else { "" }
    ));
    let mut values = values;
    let mut at = join(link, new, &member, &set, &values);
    if at.is_some() {
        ready();
    } else {
        log::line(format_args!("device {dev}: another headset is there"));
    }
    loop {
        let write = async {
            match at {
                Some(i) => WRITES[i].receive().await,
                None => core::future::pending().await,
            }
        };
        let again = async { if at.is_none() { Timer::after_secs(2).await } else { core::future::pending().await } };
        match select3(listener.next(), write, again).await {
            Either3::First(n) => {
                let (handle, value) = (n.handle(), n.as_ref());
                if let Some(e) = h.endpoints.iter().position(|e| *e == handle) {
                    // For a later start.
                    if let Ok(v) = Vec::from_slice(value) {
                        values[e] = v;
                    }
                    if let Some(i) = at {
                        with(|m| m.group.endpoint(i, value));
                    }
                } else if let Some(i) = at {
                    if handle == h.control {
                        with(|m| m.group.answered(i, value));
                    } else if handle == h.contexts {
                        with(|m| m.group.contexts(i, value));
                    }
                }
                WAKE.signal(());
            }
            Either3::Second(message) => {
                let r = if h.without_response {
                    client.write_handle_without_response(h.control, &message).await
                } else {
                    client.write_handle(h.control, &message).await
                };
                if let (Err(_), Some(i)) = (r, at) {
                    with(|m| m.group.write_failed(i));
                    WAKE.signal(());
                }
            }
            Either3::Third(()) => {
                at = join(link, new, &member, &set, &values);
                if at.is_some() {
                    ready();
                }
            }
        }
    }
}

// The codec's settings are the group's.
const _: () = assert!(Playing::MICROPHONE.hz == SPEECH_HZ && Playing::MICROPHONE.octets as usize <= MAX_OCTETS);
