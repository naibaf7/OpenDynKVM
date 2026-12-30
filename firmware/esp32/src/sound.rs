//! Bluetooth Classic's sound (feature `bt-audio`, the ESP32-S31 port only), a part of the Classic host: A2DP both ways.
//!
//! - **A headset, headphones or a speaker** gets the KVM's mix: the KVM sets the stream up, starts it when there is
//!   something to hear, and stops it after [`QUIET`] without, which leaves the radio to the mice.
//! - **A phone** plays into the mix. It sets everything up itself; the KVM only does if it hasn't within
//!   [`CHANNELS_WAIT`].
//! - One of each at a time: the headset that was ready first, the phone that started last.
//! - **Pairing:** they are found with the other devices; and while the KVM looks for devices, a phone finds it (as a
//!   loudspeaker) and may pair by itself.
//!
//! The streams' set-up is `kvm_classic::avdtp`'s, the codec `kvm_audio::sbc`'s, and what is played or heard is shared
//! with the mix in [`crate::wireless`]. A phone's packets are decoded where they come in ([`take`]): they are longer
//! than what [`RX`] holds, and there are a hundred a second.
//!
//! A headset's microphone is [`calls`]'.

use embassy_sync::mutex::Mutex as AsyncMutex;
use kvm_audio::sbc;
use kvm_audio::wireless::Radio;
use kvm_classic::avdtp::{self, Avdtp, MEDIA_HEADER, Msgs, Way};
use kvm_classic::l2cap::{Assembler, MTU, PSM_AVDTP};
use kvm_proto::link::bt::appearance;

use super::*;

#[path = "calls.rs"]
pub mod calls;

/// Silence after which the stream to a headset stops.
const QUIET: Duration = Duration::from_secs(3);
/// How often the host looks for more to send while a headset plays: a packet is 13 ms of sound.
pub const PACE: Duration = Duration::from_millis(5);
/// Media packets in the controller at once; the rest of [`IN_FLIGHT`] is left to the signaling.
const MEDIA_IN_FLIGHT: u8 = IN_FLIGHT - 1;
/// Sound waiting for the radio beyond this (64 ms) is dropped, down to [`KEEP`]: late sound stays late.
const TOO_LATE: usize = 3072;
const KEEP: usize = 640;

/// Loudspeaker (audio/video, minor 5), rendering and audio services: a phone lists the KVM as something to play to.
const CLASS_SPEAKER: [u8; 3] = [0x14, 0x04, 0x24];
/// A desktop computer: what headsets and pads pair with.
const CLASS_COMPUTER: [u8; 3] = [0x04, 0x01, 0x00];

bt_hci::cmd! {
    /// Write Extended Inquiry Response: no FEC, then what the KVM says of itself.
    WriteExtendedInquiryResponse(CONTROL_BASEBAND, 0x0052) {
        Params = [u8; 241];
        Return = ();
    }
}

/// The KVM's name over Classic, where it is a loudspeaker: a host that also has it as a keyboard, over LE, tells the two
/// apart by it.
pub const NAME: &[u8; 16] = b"OpenDynKVM Sound";

/// A phone's or computer's stream: whose, and what puts it together.
struct Media {
    handle: u16,
    cid: u16,
    /// The PDU under way is the stream's.
    ours: bool,
    pdu: Assembler<{ 4 + MTU as usize }>,
    codec: Option<sbc::In>,
    /// Samples a second.
    rate: u32,
}

/// The codecs, and what else is large and there only once: the caller has the memory for it ([`use_memory`]).
pub struct Memory {
    media: Media,
    /// The headset's stream, and its link.
    out: Option<(u16, sbc::Out)>,
    calls: Option<calls::Calls>,
    speech: Option<calls::Speech>,
}

impl Default for Memory {
    fn default() -> Self {
        Self::new()
    }
}

impl Memory {
    pub const fn new() -> Memory {
        Memory {
            media: Media { handle: NONE, cid: 0, ours: false, pdu: Assembler::new(), codec: None, rate: 0 },
            out: None,
            calls: None,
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

/// [`MEMORY`], for what comes from the controller ([`take`], [`calls::take`]) and for the host's task: they run on one
/// executor and never hold it across an await, so it is always free.
fn memory<R>(f: impl FnOnce(&mut Memory) -> R) -> Option<R> {
    MEMORY.try_lock().ok()?.as_deref_mut().map(f)
}

/// ACL data of a Classic link: whether it is the phone's stream (decoded into the mix's ring) and nobody else's.
pub fn take(handle: u16, start: bool, data: &[u8]) -> bool {
    memory(|m| {
        let m = &mut m.media;
        if m.handle != handle {
            return false;
        }
        if start {
            m.ours = data.get(2..4) == Some(&m.cid.to_le_bytes()[..]);
        }
        if m.ours
            && let Some(pdu) = m.pdu.add(start, data)
            && let Some(frames) = avdtp::media_payload(&pdu[4..])
            && let Some(codec) = &mut m.codec
        {
            let w = crate::wireless();
            // Unless a host plays over LE Audio meanwhile: the newest is heard.
            if w.plays(Radio::Classic, m.rate) {
                codec.packet(frames, &w.input);
            }
        }
        m.ours
    }) == Some(true)
}

/// A sound device's part of its [`Link`].
pub struct Sound {
    /// Which way it goes: the device's kind says.
    way: Way,
    avdtp: Avdtp,
    /// The KVM asked for the signaling channel.
    asked: bool,
    /// The stream to a headset is set up: SBC bytes in a packet of it. 0: it isn't.
    room: usize,
    headset: calls::Headset,
    /// Since when there is nothing to hear.
    quiet: Option<Instant>,
    /// A command to stop is on its way.
    stopping: bool,
}

impl Sound {
    /// None for a device that has none.
    pub fn new(appearance: u16) -> Option<Sound> {
        let way = match appearance {
            a if appearance::plays(a) => Way::Out,
            a if appearance::has_sound(a) => Way::In,
            _ => return None,
        };
        Some(Sound {
            way,
            avdtp: Avdtp::new(),
            asked: false,
            room: 0,
            headset: calls::Headset::new(),
            quiet: None,
            stopping: false,
        })
    }
}

/// The signaling channel and the stream's, as far as there are any.
fn channels(l: &Link) -> [Option<l2cap::Channel>; 2] {
    let mut c = l.sig.channels(PSM_AVDTP).copied();
    [c.next(), c.next()]
}

fn no_media(handle: u16) {
    memory(|m| {
        if m.media.handle == handle {
            (m.media.handle, m.media.codec) = (NONE, None);
            crate::wireless().stop_input(Radio::Classic);
        }
    });
}

impl Host {
    pub(super) async fn sound_setup(&mut self) {
        let mut eir = [0u8; 241];
        // Behind the FEC byte: the complete name (0x09), and the services (0x03): an audio sink (0x110B).
        eir[1..3].copy_from_slice(&[1 + NAME.len() as u8, 0x09]);
        eir[3..19].copy_from_slice(NAME);
        eir[19..23].copy_from_slice(&[0x03, 0x03, 0x0B, 0x11]);
        self.sync("inquiry response", WriteExtendedInquiryResponse::new(eir)).await;
    }

    /// Whether phones and computers find the KVM.
    pub(super) async fn discoverable(&mut self, on: bool) {
        self.sync("class", WriteClassOfDevice::new(if on { CLASS_SPEAKER } else { CLASS_COMPUTER })).await;
        self.sync("scan", WriteScanEnable::new(if on { 3 } else { 2 })).await;
    }

    /// A phone or computer that isn't bonded connects while the KVM looks for devices: it wants to pair. Its slot.
    pub(super) async fn phone_pairs(&mut self, addr: BdAddr, class: u32) -> Option<usize> {
        if !self.looking
            || !slots::looking()
            || self.pairing.is_some()
            || !appearance::has_sound(hci::sound_appearance(class))
        {
            return None;
        }
        let slot = slots::take_slot()?;
        if self.inquiring {
            self.sync("inquiry cancel", InquiryCancel::new()).await;
            self.inquiring = false;
        }
        (self.looking, self.next_inquiry) = (false, None);
        self.discoverable(false).await;
        slots::stop_looking();
        self.pairing = Some((addr, slot, Instant::now() + PAIR_TIMEOUT));
        self.see(addr, 1, 0, class, None);
        slots::stage(DevicePairing::Connecting, Some(slot));
        Some(slot)
    }

    /// `handle`'s link is encrypted: a device being paired is done with that, and a headset's stream is set up.
    pub(super) fn sound_encrypted(&mut self, handle: u16) {
        let Some(l) = self.link(handle) else { return };
        let (slot, out) = (l.slot, l.sound.as_ref().is_some_and(|s| s.way == Way::Out));
        if core::mem::replace(&mut l.pairing, false) {
            self.pairing = None;
            slots::stage(DevicePairing::Paired, Some(slot));
            // One that reconnects may do it itself; it gets the time to (`tick`).
            if out {
                self.open_sound(handle);
            }
        }
    }

    /// The KVM opens the signaling channel, unless there is one.
    pub(super) fn open_sound(&mut self, handle: u16) {
        let Some(l) = self.link(handle) else { return };
        let Some(s) = &mut l.sound else { return };
        if core::mem::replace(&mut s.asked, true) || l.sig.channel(PSM_AVDTP).is_some() {
            return;
        }
        if let Some(c) = l.sig.connect(PSM_AVDTP) {
            self.l2cap(handle, SIGNALING, &c);
        }
    }

    /// A PDU on one of the stream's channels; false if it isn't.
    pub(super) fn sound_pdu(&mut self, handle: u16, cid: u16, payload: &[u8]) -> bool {
        if self.calls_pdu(handle, cid, payload) {
            return true;
        }
        let Some(l) = self.link(handle) else { return false };
        let [signaling, media] = channels(l);
        if media.is_some_and(|c| c.local == cid) {
            // Of a phone that isn't heard now.
            return true;
        }
        let (Some(signaling), Some(s)) = (signaling.filter(|c| c.local == cid), &mut l.sound) else { return false };
        let slot = l.slot;
        let mut answers = Msgs::new();
        let happened = s.avdtp.receive(payload, &mut answers);
        for m in answers {
            self.l2cap(handle, signaling.remote, &m);
        }
        match happened {
            Some(avdtp::Event::ConnectMedia) => {
                if let Some(c) = self.link(handle).and_then(|l| l.sig.connect(PSM_AVDTP)) {
                    self.l2cap(handle, SIGNALING, &c);
                }
            }
            Some(avdtp::Event::Started) => self.sound_started(handle),
            Some(avdtp::Event::Stopped) => self.sound_stopped(handle),
            Some(avdtp::Event::Closed) => {
                self.sound_stopped(handle);
                self.sound_ready(handle, false);
            }
            Some(avdtp::Event::Unusable) => {
                log::line(format_args!("device {}: no stream the KVM can use", slot + 1));
                self.sound_ready(handle, false);
            }
            None => {}
        }
        true
    }

    /// Something happened to one of its channels; false if they aren't sound's.
    pub(super) fn sound_channel(&mut self, handle: u16, h: Happened) -> bool {
        let (Happened::Opened(PSM_AVDTP) | Happened::Closed(PSM_AVDTP) | Happened::Refused(PSM_AVDTP)) = h else {
            return self.calls_channel(handle, h);
        };
        let Some(l) = self.link(handle) else { return true };
        let [signaling, media] = channels(l).map(|c| c.filter(|c| c.open()));
        let Some(s) = &mut l.sound else { return true };
        match h {
            Happened::Opened(_) if media.is_some() => self.sound_ready(handle, true),
            Happened::Opened(_) => {
                // The KVM's own channel: it sets the stream up.
                if let Some(c) = signaling.filter(|c| !c.incoming)
                    && let Some(m) = s.avdtp.begin(s.way)
                {
                    self.l2cap(handle, c.remote, &m);
                }
            }
            _ => {
                let slot = l.slot;
                log::line(format_args!(
                    "device {}: its sound {}",
                    slot + 1,
                    match h {
                        Happened::Refused(_) => "refused",
                        _ => "closed",
                    }
                ));
                s.avdtp.lost();
                self.sound_stopped(handle);
                self.sound_ready(handle, false);
            }
        }
        true
    }

    /// The stream is set up, with its channel; or gone.
    fn sound_ready(&mut self, handle: u16, ready: bool) {
        let acl = self.acl_len;
        let Some(l) = self.link(handle) else { return };
        let mtu = channels(l)[1].map_or(0, |c| c.mtu);
        let (slot, Some(s)) = (l.slot, &mut l.sound) else { return };
        l.ready = ready;
        s.room = 0;
        if ready && s.avdtp.way() == Some(Way::Out) {
            s.room = (mtu.min(MTU) as usize).min(acl.saturating_sub(4)).saturating_sub(MEDIA_HEADER);
        }
        // Set up anew for the codec it has now ([`Host::play`]).
        memory(|m| m.out.take_if(|o| o.0 == handle));
        if ready {
            log::line(format_args!(
                "device {}: sound ready, codec {:02x?}, packets up to {mtu} bytes",
                slot + 1,
                s.avdtp.codec()
            ));
            slots::flags(slot, device_flags::READY, 0);
        } else {
            slots::flags(slot, 0, device_flags::READY);
        }
        self.sound_state();
    }

    fn sound_started(&mut self, handle: u16) {
        let Some(l) = self.link(handle) else { return };
        let cid = channels(l)[1].map_or(0, |c| c.local);
        let (slot, Some(s)) = (l.slot, &mut l.sound) else { return };
        (s.stopping, s.quiet) = (false, None);
        log::line(format_args!("device {}: sound on", slot + 1));
        if s.avdtp.way() == Some(Way::In) {
            let rate = avdtp::rate(s.avdtp.codec());
            crate::wireless().start_input(Radio::Classic, rate);
            memory(|m| {
                m.media.rate = rate;
                (m.media.handle, m.media.cid, m.media.ours) = (handle, cid, false);
                m.media.codec = Some(sbc::In::new());
            });
            // One phone at a time: the others stop.
            let mut stop = Vec::<(u16, u16, avdtp::Msg), LINKS>::new();
            for l in self.links.iter_mut().flatten().filter(|l| l.handle != handle) {
                let remote = l.sig.channel(PSM_AVDTP).map_or(0, |c| c.remote);
                if let Some(s) = l.sound.as_mut().filter(|s| s.way == Way::In)
                    && let Some(m) = s.avdtp.suspend()
                {
                    let _ = stop.push((l.handle, remote, m));
                }
            }
            for (h, remote, m) in stop {
                self.l2cap(h, remote, &m);
            }
        }
        self.sound_state();
    }

    fn sound_stopped(&mut self, handle: u16) {
        if let Some(l) = self.link(handle)
            && let Some(s) = &mut l.sound
        {
            (s.stopping, s.quiet) = (false, None);
            log::line(format_args!("device {}: sound off", l.slot + 1));
        }
        no_media(handle);
        self.sound_state();
    }

    /// A link went, with its sound.
    pub(super) fn sound_gone(&mut self, handle: u16, sound: Option<Sound>) {
        no_media(handle);
        calls::forget(handle);
        memory(|m| m.out.take_if(|o| o.0 == handle));
        // Its voice link went with it, whether or not the controller says so.
        if let Some(voice) = sound.and_then(|s| s.headset.voice_handle()) {
            set_handle(voice, NONE);
            self.voice_down(voice);
        }
        self.sound_state();
    }

    /// The headset that gets the mix.
    fn headset(&mut self) -> Option<&mut Link> {
        self.links.iter_mut().flatten().find(|l| l.sound.as_ref().is_some_and(|s| s.room > 0 || s.headset.talks()))
    }

    /// What the mix needs to know.
    fn sound_state(&mut self) {
        let w = crate::wireless();
        let headset = self.headset().map(|l| {
            let s = l.sound.as_ref();
            (l.handle, s.is_some_and(|s| s.avdtp.streaming()), s.is_some_and(|s| s.headset.voice_handle().is_some()))
        });
        match headset {
            // While LE Audio has a headset, this one waits.
            Some((handle, streaming, voice)) if w.take_headset(Radio::Classic) => {
                w.headset.set(true, streaming);
                w.set_has_microphone(calls::speaks(handle));
                w.set_voice(voice);
            }
            Some(_) => {}
            None => w.leave_headset(Radio::Classic),
        }
        let phone = |l: &Link| l.sound.as_ref().is_some_and(|s| s.way == Way::In);
        let connected = self.links.iter().flatten().any(|l| l.ready && phone(l));
        w.phone.set(connected, memory(|m| m.media.handle != NONE) == Some(true));
    }

    /// Whether a headset is being played to.
    pub(super) fn playing(&self) -> bool {
        crate::wireless().headset.streaming()
    }

    /// Whether [`Host::play`] has something to look after.
    pub(super) fn sound_waits(&self) -> bool {
        self.links.iter().flatten().any(|l| l.sound.is_some())
    }

    /// Starts and stops the stream to the headset as there is sound, and sends what waits.
    pub(super) async fn play(&mut self) {
        let w = crate::wireless();
        let hci = self.hci;
        let Some(handle) = self.headset().map(|l| l.handle) else { return };
        // Waiting for LE Audio's to go: it may have.
        self.sound_state();
        if !w.take_headset(Radio::Classic) {
            return;
        }
        let music = self.call(handle).await;
        let Some(l) = self.link(handle) else { return };
        let [Some(signaling), Some(media)] = channels(l) else { return };
        let Some(s) = &mut l.sound else { return };
        // The voice link takes what there is.
        if s.headset.voice_handle().is_some() {
            return;
        }
        let sounding = w.sounding() && music;
        let command = if s.room == 0 {
            None
        } else if !s.avdtp.streaming() {
            // The newest is kept, for the start.
            w.output.skip_to(KEEP);
            if sounding { s.avdtp.start() } else { None }
        } else if s.stopping {
            w.output.skip_to(KEEP);
            None
        } else if sounding {
            s.quiet = None;
            None
        } else if !music || s.quiet.get_or_insert_with(Instant::now).elapsed() >= QUIET {
            let c = s.avdtp.suspend();
            s.stopping = c.is_some();
            c
        } else {
            None
        };
        if s.avdtp.streaming() && !s.stopping {
            if w.output.len() > TOO_LATE {
                w.output.skip_to(KEEP);
            }
            while l.in_flight < MEDIA_IN_FLIGHT && s.room > 0 {
                let mut pdu = [0u8; 4 + MTU as usize];
                let p = memory(|m| {
                    if m.out.as_ref().is_none_or(|o| o.0 != handle) {
                        m.out = sbc::Out::new(s.avdtp.codec(), s.room).map(|o| (handle, o));
                    }
                    let Some((_, out)) = &mut m.out else {
                        // A stream the codec can't make.
                        s.room = 0;
                        return None;
                    };
                    out.packet(&w.output, &mut pdu[4 + MEDIA_HEADER..])
                });
                let Some(p) = p.flatten() else { break };
                let len = MEDIA_HEADER + p.len;
                pdu[..2].copy_from_slice(&(len as u16).to_le_bytes());
                pdu[2..4].copy_from_slice(&media.remote.to_le_bytes());
                pdu[4..4 + MEDIA_HEADER].copy_from_slice(&avdtp::media_header(p.sequence, p.time, p.frames));
                l.in_flight += 1;
                let p = AclPacket::new(
                    ConnHandle::new(handle),
                    AclPacketBoundary::FirstFlushable,
                    AclBroadcastFlag::PointToPoint,
                    &pdu[..4 + len],
                );
                ok("sound", hci.write_acl_data(&p).await);
            }
        }
        if let Some(m) = command {
            self.l2cap(handle, signaling.remote, &m);
            self.flush().await;
        }
    }
}
