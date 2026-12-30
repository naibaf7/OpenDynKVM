//! A headset's microphone (a part of [`super`]'s sound): the KVM is a phone in a call, over the Hands-Free Profile
//! (`kvm_classic::hfp`, on RFCOMM) and a voice link (eSCO) next to the headset's link.
//!
//! Music and a voice link don't go together: while a PC records, the headset hears the mix as speech, mono at 16 kHz.
//! So the voice link is only there while the microphone is wanted, and [`HANG_UP`] longer.
//!
//! The headset opens the profile's channel itself, or the KVM does [`LOOK_AFTER`] the stream is ready. On the voice
//! link each packet that comes is answered with one ([`take`]), which keeps the radio's pace.

use kvm_audio::voice::{PACKET, Voice};
use kvm_classic::hfp::{self, Gateway};
use kvm_classic::l2cap::PSM_RFCOMM;
use kvm_classic::rfcomm::{self, Frames, Rfcomm};

use super::*;

/// The headset's own channel is waited for this long.
const LOOK_AFTER: Duration = Duration::from_secs(3);
/// An answer or the voice link takes longer than this: given up, and the next try after [`RETRY`].
const PATIENCE: Duration = Duration::from_secs(5);
const RETRY: Duration = Duration::from_secs(30);
/// A program that stops recording often starts again at once.
const HANG_UP: Duration = Duration::from_secs(2);

bt_hci::cmd! {
    /// Setup Synchronous Connection, its parameters as they go: the link's handle, bytes a second each way, the
    /// longest latency (ms), the voice setting, retransmissions, packet types.
    SetupSynchronousConnection(LINK_CONTROL, 0x0028) {
        Params = [u8; 17];
        Return = ();
    }
}

/// The profile's connection to a headset.
pub struct Calls {
    handle: u16,
    rfcomm: Rfcomm,
    gateway: Gateway,
}

/// A voice link.
pub struct Speech {
    handle: u16,
    voice: Voice,
    /// Bytes that came and weren't answered yet.
    owed: usize,
}

/// How far the KVM is with opening the profile's channel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    No,
    /// Asks the headset for its server channel.
    Ask,
    Connect(u8),
    Done,
}

/// How far the voice link is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Talk {
    Off,
    /// The headset was asked for the codec.
    Asked(Instant),
    /// It agreed.
    Agreed,
    Connecting(Instant),
    On(u16),
    Ending,
}

/// A headset's part of its [`Sound`].
pub struct Headset {
    look: Look,
    look_at: Option<Instant>,
    talk: Talk,
    /// No try before.
    after: Option<Instant>,
    /// Since when nobody wants the microphone.
    unwanted: Option<Instant>,
}

/// What [`Host::call`] wants sent.
enum Do {
    SetUp,
    HangUp(u16),
}

impl Headset {
    pub const fn new() -> Headset {
        Headset { look: Look::No, look_at: None, talk: Talk::Off, after: None, unwanted: None }
    }

    /// The voice link is there or on its way.
    pub fn talks(&self) -> bool {
        self.talk != Talk::Off
    }

    pub fn voice_handle(&self) -> Option<u16> {
        match self.talk {
            Talk::On(h) => Some(h),
            _ => None,
        }
    }

    fn give_up(&mut self) {
        (self.talk, self.unwanted) = (Talk::Off, None);
        self.after = Some(Instant::now() + RETRY);
    }
}

/// A voice packet (its header's first two bytes, and its data): into the microphone's ring. The answer, with its
/// header, once a packet's worth came.
pub fn take(head: u16, data: &[u8]) -> Option<[u8; 3 + PACKET]> {
    let handle = head & 0x0FFF;
    let w = crate::wireless();
    memory(|m| {
        let s = m.speech.as_mut().filter(|s| s.handle == handle)?;
        // Nothing received: a packet's place all the same.
        let data = if data.is_empty() { &[0; PACKET] } else { data };
        s.voice.receive(data, &w.microphone);
        s.owed += data.len();
        s.owed = s.owed.checked_sub(PACKET)?.min(PACKET);
        let mut p = [0; 3 + PACKET];
        p[..2].copy_from_slice(&handle.to_le_bytes());
        p[2] = PACKET as u8;
        p[3..].copy_from_slice(&s.voice.packet(&w.output));
        Some(p)
    })
    .flatten()
}

/// Whether `handle`'s headset has a microphone the KVM can use.
pub fn speaks(handle: u16) -> bool {
    memory(|m| m.calls.as_ref().is_some_and(|c| c.handle == handle && c.gateway.speaks())) == Some(true)
}

/// The link went, or the profile's channel.
pub fn forget(handle: u16) {
    memory(|m| m.calls.take_if(|c| c.handle == handle));
}

impl Host {
    /// Something happened to a channel of `handle`'s that may be the profile's; false if it isn't.
    pub(super) fn calls_channel(&mut self, handle: u16, h: Happened) -> bool {
        let (Happened::Opened(psm) | Happened::Closed(psm) | Happened::Refused(psm)) = h;
        if psm != PSM_RFCOMM && psm != PSM_SDP {
            return false;
        }
        let Some(l) = self.link(handle) else { return false };
        let ours = l.sig.channels(psm).find(|c| !c.incoming && c.open()).copied();
        let any = l.sig.channel(psm).copied();
        let Some(s) = l.sound.as_mut().filter(|s| s.way == Way::Out) else { return false };
        let look = s.headset.look;
        match (h, look) {
            (Happened::Opened(PSM_SDP), Look::Ask) => {
                if let Some(c) = ours {
                    self.l2cap(handle, c.remote, &sdp::ASK_CALLS);
                }
            }
            (Happened::Refused(PSM_SDP), Look::Ask) => s.headset.look = Look::Done,
            (Happened::Opened(PSM_RFCOMM), _) => {
                s.headset.look = Look::Done;
                let (rfcomm, first) = match (ours, look) {
                    (Some(_), Look::Connect(channel)) => {
                        let (r, f) = Rfcomm::connect(channel);
                        (r, Some(f))
                    }
                    _ => (Rfcomm::accept(sdp::GATEWAY_CHANNEL), None),
                };
                // One headset's at a time.
                let taken = memory(|m| {
                    let free = m.calls.as_ref().is_none_or(|c| c.handle == handle);
                    if free {
                        m.calls = Some(Calls { handle, rfcomm, gateway: Gateway::new() });
                    }
                    free
                });
                if let (Some(true), Some(f), Some(c)) = (taken, first, any) {
                    self.l2cap(handle, c.remote, &f);
                }
            }
            (Happened::Closed(PSM_RFCOMM) | Happened::Refused(PSM_RFCOMM), _) => {
                s.headset.look = Look::Done;
                forget(handle);
                self.sound_state();
            }
            _ => {}
        }
        true
    }

    /// A PDU on the profile's channel, or the answer to where that is; false if it is neither.
    pub(super) fn calls_pdu(&mut self, handle: u16, cid: u16, payload: &[u8]) -> bool {
        let Some(l) = self.link(handle) else { return false };
        let Some(c) = l.sig.by_local(cid).copied() else { return false };
        match c.psm {
            PSM_SDP if !c.incoming => {
                let Some(s) = &mut l.sound else { return true };
                if s.headset.look != Look::Ask {
                    return true;
                }
                let channel = sdp::calls_channel(payload);
                s.headset.look = channel.map_or(Look::Done, Look::Connect);
                if channel.is_none() {
                    log::line(format_args!("device {}: no microphone for calls", l.slot + 1));
                }
                // Done with asking. One the headset opened meanwhile stays, and so does this one then.
                let close = if l.sig.channels(PSM_SDP).count() == 1 { l.sig.disconnect(PSM_SDP) } else { None };
                let open = if channel.is_some() && l.sig.channel(PSM_RFCOMM).is_none() {
                    l.sig.connect(PSM_RFCOMM)
                } else {
                    None
                };
                for c in [close, open].into_iter().flatten() {
                    self.l2cap(handle, SIGNALING, &c);
                }
                true
            }
            PSM_RFCOMM => {
                self.calls_data(handle, c.remote, payload);
                true
            }
            _ => false,
        }
    }

    fn calls_data(&mut self, handle: u16, remote: u16, payload: &[u8]) {
        let (mut frames, mut event) = (Frames::new(), None);
        let closed = memory(|m| {
            let Calls { rfcomm, gateway, .. } = m.calls.as_mut().filter(|c| c.handle == handle)?;
            let mut text = hfp::Text::new();
            let h = rfcomm.receive(payload, &mut frames, |d| {
                let e = gateway.receive(d, &mut text);
                event = event.or(e);
            });
            rfcomm.send(&text, &mut frames);
            Some(h == Some(rfcomm::Happened::Closed))
        })
        .flatten();
        for f in frames {
            self.l2cap(handle, remote, &f);
        }
        if closed == Some(true) {
            forget(handle);
            self.sound_state();
        }
        let Some(l) = self.link(handle) else { return };
        match event {
            Some(hfp::Event::Ready(msbc)) => {
                log::line(format_args!(
                    "device {}: microphone {}",
                    l.slot + 1,
                    if msbc { "ready" } else { "without wideband speech: not used" }
                ));
                self.sound_state();
            }
            Some(hfp::Event::Voice) => {
                if let Some(s) = &mut l.sound
                    && matches!(s.headset.talk, Talk::Asked(_))
                {
                    s.headset.talk = Talk::Agreed;
                }
            }
            None => {}
        }
    }

    /// The voice link is up, or refused.
    pub(in crate::classic) fn voice_up(&mut self, addr: BdAddr, status: u8, voice: u16, packet: u16) {
        let Some(l) = self.link_at(addr) else { return };
        let (slot, Some(s)) = (l.slot, &mut l.sound) else { return };
        if status != 0 {
            log::line(format_args!("device {}: no voice link ({status:#04x})", slot + 1));
            s.headset.give_up();
            return;
        }
        log::line(format_args!("device {}: microphone on, packets of {packet} bytes", slot + 1));
        (s.headset.talk, s.headset.unwanted) = (Talk::On(voice), None);
        memory(|m| m.speech = Some(Speech { handle: voice, voice: Voice::new(), owed: 0 }));
        self.sound_state();
    }

    /// Whether the link that went (`handle`) was a voice link.
    pub(in crate::classic) fn voice_down(&mut self, handle: u16) -> bool {
        let ours = memory(|m| m.speech.take_if(|s| s.handle == handle).is_some()) == Some(true);
        if ours {
            for l in self.links.iter_mut().flatten() {
                let slot = l.slot;
                let Some(s) = &mut l.sound else { continue };
                match s.headset.talk {
                    Talk::Ending => (s.headset.talk, s.headset.unwanted) = (Talk::Off, None),
                    // The headset hung up: not again at once.
                    Talk::On(h) if h == handle => s.headset.give_up(),
                    _ => continue,
                }
                log::line(format_args!("device {}: microphone off", slot + 1));
            }
            self.sound_state();
        }
        ours
    }

    /// Opens the profile's channel if the headset hasn't, and the voice link as the microphone is wanted. Whether
    /// music may play.
    pub(super) async fn call(&mut self, handle: u16) -> bool {
        self.look(handle);
        let (music, step) = self.step(handle);
        match step {
            Some(Do::SetUp) => {
                // The headset's answer goes out first.
                self.flush().await;
                let mut p = [0u8; 17];
                p[..2].copy_from_slice(&handle.to_le_bytes());
                // 8000 bytes a second each way, 13 ms, transparent data, retransmission for quality, and of the
                // packets EV3 and 2-EV3: the profile's settings T1 and T2.
                p[2..6].copy_from_slice(&8000u32.to_le_bytes());
                p[6..10].copy_from_slice(&8000u32.to_le_bytes());
                p[10..12].copy_from_slice(&0x000Du16.to_le_bytes());
                p[12..14].copy_from_slice(&0x0063u16.to_le_bytes());
                p[14] = 2;
                p[15..].copy_from_slice(&0x0388u16.to_le_bytes());
                if !self.sync("voice link", SetupSynchronousConnection::new(p)).await
                    && let Some(s) = self.link(handle).and_then(|l| l.sound.as_mut())
                {
                    s.headset.give_up();
                }
            }
            Some(Do::HangUp(voice)) => {
                let reason = DisconnectReason::RemoteUserTerminatedConn;
                self.sync("hang up", Disconnect::new(ConnHandle::new(voice), reason)).await;
            }
            None => {}
        }
        music
    }

    fn look(&mut self, handle: u16) {
        let Some(l) = self.link(handle) else { return };
        let Some(s) = &mut l.sound else { return };
        if s.headset.look != Look::No
            || s.headset.look_at.get_or_insert_with(|| Instant::now() + LOOK_AFTER) > &mut Instant::now()
        {
            return;
        }
        if l.sig.channel(PSM_RFCOMM).is_some() {
            s.headset.look = Look::Done;
            return;
        }
        s.headset.look = Look::Ask;
        if let Some(c) = l.sig.connect(PSM_SDP) {
            self.l2cap(handle, SIGNALING, &c);
        }
    }

    fn step(&mut self, handle: u16) -> (bool, Option<Do>) {
        let wanted = crate::wireless().microphone_wanted() && speaks(handle);
        let now = Instant::now();
        let Some(l) = self.link(handle) else { return (true, None) };
        let (slot, rfcomm) = (l.slot, l.sig.channel(PSM_RFCOMM).map(|c| c.remote));
        let Some(s) = &mut l.sound else { return (true, None) };
        let streaming = s.avdtp.streaming();
        let c = &mut s.headset;
        match c.talk {
            Talk::Off if !wanted || c.after.is_some_and(|t| now < t) => return (true, None),
            // The music stops first.
            Talk::Off if streaming => {}
            Talk::Off => {
                c.talk = Talk::Asked(now);
                let mut frames = Frames::new();
                memory(|m| {
                    if let Some(c) = m.calls.as_mut().filter(|c| c.handle == handle) {
                        let mut text = hfp::Text::new();
                        c.gateway.call(&mut text);
                        c.rfcomm.send(&text, &mut frames);
                    }
                });
                for f in frames {
                    self.l2cap(handle, rfcomm.unwrap_or(0), &f);
                }
            }
            Talk::Asked(t) | Talk::Connecting(t) if now.duration_since(t) >= PATIENCE => {
                log::line(format_args!("device {}: its microphone doesn't answer", slot + 1));
                c.give_up();
            }
            Talk::Agreed => {
                c.talk = Talk::Connecting(now);
                return (false, Some(Do::SetUp));
            }
            Talk::On(voice) if !wanted => {
                if now.duration_since(*c.unwanted.get_or_insert(now)) >= HANG_UP {
                    c.talk = Talk::Ending;
                    return (false, Some(Do::HangUp(voice)));
                }
            }
            Talk::On(_) => c.unwanted = None,
            Talk::Asked(_) | Talk::Connecting(_) | Talk::Ending => {}
        }
        (false, None)
    }
}
