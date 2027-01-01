//! The sound output: a USB sound card on a front port, best Aux 1. The port's task (`host.rs`) sets the card
//! up and hands it over as a [`Session`]; [`run`] then sends it a packet every USB frame.
//!
//! [`run`] is on an interrupt executor, above every other task of core 0: an engine step or a flash write's preparation
//! can take longer than a packet may wait. So it never touches the engine (`kvm::with` is for thread mode), only the
//! statics here. What to play comes from `kvm-audio`, which knows nothing of this chip.
//!
//! Each PC's sound comes over its AT32F405's link ([`received`], on core 1) into a ring of its own, from which a
//! `Source` reads at the card's speed; their mix is what the card gets. The test tone (`odkvmctl sound test`) plays
//! instead of it.
//!
//! The card's microphone goes the other way ([`microphone`]), to the PCs that may hear it and record, each through a ring
//! of its own; while nobody may hear it, it isn't even read.
//!
//! On a board with Bluetooth sound (`chip::wireless`, the ESP32-S31 port) a phone or a Bluetooth host is one more
//! source of the mix, and a headset gets the mix as well, next to the card or instead of it. Its microphone is used
//! while the card has none. The microphone may go to a Bluetooth host as well as to a PC.

use core::sync::atomic::{AtomicI32, AtomicU8, AtomicU32, Ordering};

use embassy_futures::join::join;
use embassy_futures::select::{Either, select};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Ticker, Timer};
use kvm_audio::mic::mono;
use kvm_audio::mix::{Mix, Volume, both, gain_db};
use kvm_audio::pace::{FrameClock, Pacer};
use kvm_audio::ring::Ring;
use kvm_audio::source::{Source, WIRELESS_TARGET};
use kvm_audio::tone::Tone;
use kvm_audio::uac1::{Card, Stream};
use kvm_audio::wireless::{SPEECH_HZ, Wireless};
use kvm_audio::{FRAMES_PER_MS, Frame, MAX_FRAMES, MAX_PACKET, Wide, narrow, to_bytes};
use kvm_core::engine::SoundLevels;
use kvm_proto::ctrl::{Host, PCS, Pc, Port, SoundInfo, SoundState, SoundVolume, wireless_sound};
use kvm_proto::link::msg::{AUDIO_CHUNK, Dev};

use crate::chip;
use crate::uartlog::uart_log;
use crate::usbh::{self, SoundChannels};

struct Plan {
    addr: u8,
    playback: Stream,
    /// The card's microphone.
    capture: Option<Stream>,
    /// Held until [`run`] is done with the card.
    #[allow(dead_code, reason = "held")]
    channels: SoundChannels,
}

static PLAN: Signal<CriticalSectionRawMutex, Option<Plan>> = Signal::new();
/// What is left of the test tone, in ms.
static TONE_MS: AtomicU32 = AtomicU32::new(0);

/// `SoundState`, and the port + 1 (0: none).
static STATE: AtomicU8 = AtomicU8::new(SoundState::NoCard as u8);
static PORT: AtomicU8 = AtomicU8::new(0);
/// The card's format in use, in bits: playing, and its microphone's (0: none).
static OUTPUT_BITS: AtomicU8 = AtomicU8::new(0);
static MIC_BITS: AtomicU8 = AtomicU8::new(0);
static PPM: AtomicI32 = AtomicI32::new(0);
static PACKETS: AtomicU32 = AtomicU32::new(0);
static MISSED: AtomicU32 = AtomicU32::new(0);
static ERRORS: AtomicU32 = AtomicU32::new(0);

/// 21 ms of each PC's sound: `Source` keeps about 8 ms in it. The chip has the memory for them (`chip::sound_rings`).
pub type Rings = [Ring<1024>; PCS];
/// Each PC's factor in the mix and everything's, from the KVM's settings; and from the PC's own volume control.
static GAINS: [AtomicI32; PCS] = [const { AtomicI32::new(0) }; PCS];
static PHONE_GAIN: AtomicI32 = AtomicI32::new(0);
static MASTER: AtomicI32 = AtomicI32::new(0);
static PC_GAINS: [AtomicI32; PCS] = [const { AtomicI32::new(32768) }; PCS];
/// As in `SoundInfo`.
static PLAYING: AtomicU8 = AtomicU8::new(0);
/// The PCs that record from the KVM's microphone, a bit each.
static RECORDING: AtomicU8 = AtomicU8::new(0);
static STOPS: AtomicU32 = AtomicU32::new(0);
static LOST: AtomicU32 = AtomicU32::new(0);

/// The microphone, on its way to the links of the PCs that hear it.
static MIC: [Ring<512>; PCS] = [const { Ring::new() }; PCS];
static MIC_GAIN: AtomicI32 = AtomicI32::new(0);
/// Who may hear it ([`SoundInfo::listeners`]).
static LISTENERS: AtomicU8 = AtomicU8::new(0);
/// There is a message's worth for a PC on AT32F405 n.
pub static MIC_READY: [Signal<CriticalSectionRawMutex, ()>; 2] = [const { Signal::new() }; 2];
/// Samples in a link message.
const MIC_CHUNK: usize = AUDIO_CHUNK / 2;

/// Those who hear the microphone: they may, and they record.
fn hearing() -> impl Iterator<Item = Host> {
    let may = LISTENERS.load(Ordering::Relaxed);
    Host::ALL.iter().copied().filter(move |h| may & 1 << h.index() != 0 && recording(*h))
}

/// Whether `h` records.
fn recording(h: Host) -> bool {
    match (h.as_pc(), h.bt_slot()) {
        (Some(pc), _) => RECORDING.load(Ordering::Relaxed) & 1 << pc.index() != 0,
        (_, Some(n)) => chip::wireless().is_some_and(|w| w.recording(n as usize - 1)),
        _ => false,
    }
}

/// A piece of the microphone, its volume applied, to everyone who hears it. (Without a reader it would only grow old.)
fn hear(samples: impl Iterator<Item = Frame> + Clone) {
    for h in hearing() {
        if let Some(pc) = h.as_pc() {
            let ring = &MIC[pc.index()];
            ring.push(samples.clone());
            if ring.len() >= MIC_CHUNK {
                MIC_READY[crate::link::at(pc).0].signal(());
            }
        } else if let Some(w) = chip::wireless() {
            // Never more than one of those: they share the ring.
            w.host_microphone.push(samples.clone());
        }
    }
}

/// The next piece of the microphone for a PC on AT32F405 `k`, as 16-bit mono (core 1).
pub fn microphone(k: usize, buf: &mut [u8; AUDIO_CHUNK]) -> Option<Dev> {
    for pc in Pc::PANEL {
        let (link, dev) = crate::link::at(pc);
        if link != k {
            continue;
        }
        let ring = &MIC[pc.index()];
        // What waited while the link was down is old.
        if ring.len() > 6 * MIC_CHUNK {
            ring.skip_to(MIC_CHUNK);
        }
        if ring.len() < MIC_CHUNK {
            continue;
        }
        for b in buf.as_chunks_mut::<2>().0 {
            *b = ring.pop()?[0].to_le_bytes();
        }
        return Some(dev);
    }
    None
}

/// Sound from `pc` (core 1).
#[cfg_attr(target_arch = "arm", unsafe(link_section = ".data.ram_func"))]
#[inline(never)]
pub fn received(pc: Pc, data: &[u8]) {
    let frames =
        data.as_chunks::<4>().0.iter().map(|&[a, b, c, d]| [i16::from_le_bytes([a, b]), i16::from_le_bytes([c, d])]);
    let n = frames.len();
    // Without an output nobody reads, and nothing is lost by that.
    if chip::sound_rings()[pc.index()].push(frames) < n && (PORT.load(Ordering::Relaxed) != 0 || headset().is_some()) {
        LOST.fetch_add(1, Ordering::Relaxed);
    }
}

/// Bluetooth's side of the sound, while a headset is connected.
fn headset() -> Option<&'static Wireless> {
    chip::wireless().filter(|w| w.headset.connected())
}

pub fn pc_volume(pc: Pc, muted: bool, volume: i16, recording: bool) {
    let bit = 1 << pc.index();
    if recording {
        RECORDING.fetch_or(bit, Ordering::Relaxed);
    } else {
        RECORDING.fetch_and(!bit, Ordering::Relaxed);
    }
    PC_GAINS[pc.index()].store(if muted { 0 } else { gain_db(volume) }, Ordering::Relaxed);
}

pub fn set_levels(l: SoundLevels) {
    let gain = |v: SoundVolume| Volume { percent: v.percent, muted: v.muted }.gain();
    MASTER.store(gain(l.master), Ordering::Relaxed);
    PHONE_GAIN.store(gain(l.phone), Ordering::Relaxed);
    MIC_GAIN.store(gain(l.mic), Ordering::Relaxed);
    LISTENERS.store(l.listeners, Ordering::Relaxed);
    if let Some(w) = chip::wireless() {
        w.offer(l.card, l.microphone);
    }
    for (g, v) in GAINS.iter().zip(l.pcs) {
        g.store(gain(v), Ordering::Relaxed);
    }
}

/// When in its frame the USB controller gets the next packet, in µs; it waits there for its SOF. Before that are the last
/// packet (out after 0.2 ms with 24 bits), the microphone's (in at 0.5 ms), the control transfers, and the polls of the
/// mouse and keyboard, which the RP2354B's controller does only while it has no packet (datasheet §12.7.3.9).
const READY_US: u64 = 650;
/// The least time between two readings of the card's clock.
const FEEDBACK_MS: u16 = 4;

/// The USB host's channels for `card`, and what of it is used with them: where they aren't enough for its microphone,
/// it plays without. None: not even that. With a `usbh::opening` held.
pub fn claim(card: &Card) -> Option<(SoundChannels, Card)> {
    let play = 1 + card.playback.feedback.is_some() as u8;
    if card.capture.is_some() {
        if let Some(c) = usbh::sound_channels(play + 1) {
            return Some((c, *card));
        }
        uart_log!("sound card: no USB channel left for its microphone");
    }
    Some((usbh::sound_channels(play)?, Card { capture: None, ..*card }))
}

/// A card being played to, until dropped.
pub struct Session(());

impl Session {
    pub fn start(port: Port, addr: u8, card: &Card, channels: SoundChannels) -> Session {
        for c in [&PACKETS, &MISSED, &ERRORS, &STOPS, &LOST, &TONE_MS] {
            c.store(0, Ordering::Relaxed);
        }
        PPM.store(0, Ordering::Relaxed);
        OUTPUT_BITS.store(card.playback.bits, Ordering::Relaxed);
        MIC_BITS.store(card.capture.map_or(0, |c| c.bits), Ordering::Relaxed);
        PORT.store(port as u8 + 1, Ordering::Relaxed);
        STATE.store(SoundState::Starting as u8, Ordering::Relaxed);
        PLAN.signal(Some(Plan { addr, playback: card.playback, capture: card.capture, channels }));
        Session(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        PLAN.signal(None);
        OUTPUT_BITS.store(0, Ordering::Relaxed);
        MIC_BITS.store(0, Ordering::Relaxed);
        PORT.store(0, Ordering::Relaxed);
        STATE.store(SoundState::NoCard as u8, Ordering::Relaxed);
    }
}

/// The card on `port` didn't take its settings.
pub fn refused(port: Port) {
    PORT.store(port as u8 + 1, Ordering::Relaxed);
    STATE.store(SoundState::Failed as u8, Ordering::Relaxed);
}

/// The card on `port` got no channel of the USB host: other devices have them all. It is tried again.
pub fn no_room(port: Port) {
    PORT.store(port as u8 + 1, Ordering::Relaxed);
    STATE.store(SoundState::NoRoom as u8, Ordering::Relaxed);
}

/// The card that refused (or got no room) is unplugged, or no longer the sound output.
pub fn gone(port: Port) {
    if PORT.load(Ordering::Relaxed) == port as u8 + 1 {
        PORT.store(0, Ordering::Relaxed);
        STATE.store(SoundState::NoCard as u8, Ordering::Relaxed);
    }
}

pub fn test_tone(seconds: u8) {
    TONE_MS.store(seconds as u32 * 1000, Ordering::Relaxed);
}

pub fn info() -> SoundInfo {
    let port = PORT.load(Ordering::Relaxed).checked_sub(1).and_then(|p| Port::from_index(p as usize));
    let mut state = SoundState::from_u8(STATE.load(Ordering::Relaxed)).unwrap_or(SoundState::NoCard);
    let packets = PACKETS.load(Ordering::Relaxed);
    if state == SoundState::Starting && packets > 0 {
        state = SoundState::Playing;
    }
    let wireless = chip::wireless().map_or(0, |w| {
        let bit = |on: bool, bit: u8| if on { bit } else { 0 };
        bit(w.phone.connected(), wireless_sound::PHONE)
            | bit(w.phone.streaming(), wireless_sound::PHONE_PLAYS)
            | bit(w.headset.connected(), wireless_sound::HEADSET)
            | bit(w.headset.streaming(), wireless_sound::HEADSET_PLAYS)
            | bit(w.voice(), wireless_sound::HEADSET_TALKS)
    });
    if port.is_none() && wireless == 0 {
        return SoundInfo::NONE;
    }
    SoundInfo {
        state,
        port,
        wireless,
        microphone: MIC_BITS.load(Ordering::Relaxed) != 0 || headset().is_some_and(|w| w.has_microphone()),
        ppm: PPM.load(Ordering::Relaxed).clamp(i16::MIN as i32, i16::MAX as i32) as i16,
        packets,
        missed: MISSED.load(Ordering::Relaxed),
        errors: ERRORS.load(Ordering::Relaxed),
        playing: PLAYING.load(Ordering::Relaxed),
        stops: STOPS.load(Ordering::Relaxed),
        lost: LOST.load(Ordering::Relaxed),
        // The engine knows.
        listeners: 0,
        output_bits: OUTPUT_BITS.load(Ordering::Relaxed),
        microphone_bits: MIC_BITS.load(Ordering::Relaxed),
    }
}

#[embassy_executor::task]
pub async fn run() -> ! {
    let mut plan = None;
    loop {
        plan = match plan {
            Some(p) => {
                let next = play(&p).await;
                usbh::iso_close();
                next
            }
            None => match chip::wireless() {
                None => PLAN.wait().await,
                Some(w) => match select(PLAN.wait(), Timer::after_millis(200)).await {
                    Either::First(p) => p,
                    Either::Second(()) if w.headset.connected() => play_wireless(w).await,
                    Either::Second(()) => None,
                },
            },
        };
    }
}

/// Everything that is heard: the PCs, a phone or a Bluetooth host, the test tone.
struct Sound {
    sources: [Source; PCS],
    phone: Source<WIRELESS_TARGET>,
    /// A headset's microphone.
    speech: Source,
    mix: Mix,
    tone: Tone,
}

impl Sound {
    /// What waits from before is old.
    fn new() -> Sound {
        for r in chip::sound_rings() {
            r.skip_to(0);
        }
        if let Some(w) = chip::wireless() {
            w.input.skip_to(0);
            w.microphone.skip_to(0);
        }
        Sound {
            sources: [const { Source::new() }; PCS],
            phone: Source::new(),
            speech: Source::new(),
            mix: Mix::new(),
            tone: Tone::new(),
        }
    }

    /// The next frames for the output, and the same for a headset.
    fn read(&mut self, frames: &mut [Wide]) {
        self.mix.clear();
        let (mut playing, mut stops) = (0, 0);
        for (i, s) in self.sources.iter_mut().enumerate() {
            // Read even while muted, so that it goes on where the PC is.
            if s.read(&chip::sound_rings()[i], frames) {
                playing |= 1 << i;
                self.mix.add(frames, both(GAINS[i].load(Ordering::Relaxed), PC_GAINS[i].load(Ordering::Relaxed)));
            }
            stops += s.underruns;
        }
        let wireless = chip::wireless();
        let mut sounding = playing != 0;
        if let Some(w) = wireless {
            self.phone.set_rate(w.input_rate());
            if self.phone.read(&w.input, frames) {
                sounding = true;
                self.mix.add(frames, both(PHONE_GAIN.load(Ordering::Relaxed), w.input_gain()));
            }
        }
        self.mix.finish(MASTER.load(Ordering::Relaxed), frames);
        PLAYING.store(playing, Ordering::Relaxed);
        STOPS.store(stops, Ordering::Relaxed);
        let left = TONE_MS.load(Ordering::Relaxed);
        if left > 0 {
            sounding = true;
            self.tone.read(frames);
            // Unless a new request came just now.
            let _ = TONE_MS.compare_exchange(left, left - 1, Ordering::Relaxed, Ordering::Relaxed);
        } else {
            self.tone = Tone::new();
        }
        if let Some(w) = wireless {
            // The card's microphone comes first; and a headset's costs it the music's quality, so only while
            // somebody records.
            let card = MIC_BITS.load(Ordering::Relaxed) != 0;
            w.ask(sounding, hearing().next().is_some() && !card);
            if w.headset.connected() {
                // What doesn't fit is lost: the radio is behind.
                w.output.push(frames.iter().map(|f| f.map(narrow)));
            }
        }
    }

    /// `n` frames of the headset's microphone, to everyone who hears it.
    fn wireless_microphone(&mut self, w: &Wireless, n: usize) {
        let mut frames = [[0i16; 2]; MAX_FRAMES];
        let frames = &mut frames[..n];
        // Read even while nobody hears it, so that it is never old.
        self.speech.set_rate(SPEECH_HZ);
        let speaks = self.speech.read(&w.microphone, frames);
        if !speaks {
            return;
        }
        let gain = MIC_GAIN.load(Ordering::Relaxed);
        hear(frames.iter().map(|[s, _]| [((*s as i32 * gain) >> 15) as i16; 2]));
    }
}

/// Without a card: the mix every millisecond by the chip's own clock, for the headset, which follows it. Returns when
/// the headset goes, or with a card's plan.
async fn play_wireless(w: &'static Wireless) -> Option<Plan> {
    let mut sound = Sound::new();
    let mut ticker = Ticker::every(Duration::from_millis(1));
    loop {
        if let Some(next) = PLAN.try_take() {
            return next;
        }
        if !w.headset.connected() {
            PLAYING.store(0, Ordering::Relaxed);
            w.ask(false, false);
            return None;
        }
        let mut frames = [[0; 2]; FRAMES_PER_MS];
        sound.read(&mut frames);
        sound.wireless_microphone(w, FRAMES_PER_MS);
        ticker.next().await;
    }
}

/// Plays until there is another plan, and returns it.
///
/// The next packet is mixed right after the last one went out, and then waits for [`READY_US`]: one that comes after its
/// SOF costs a whole frame, a crackle. Mixed after the wait, a playing PC's took longer than what was left of the frame,
/// and every other frame went without a packet (2026-12-30). The wait used to be 0.6 ms from the end of the last packet:
/// with 24 bits that was so late that about two packets a second missed their frame while the mouse moved (2027-01-02).
async fn play(plan: &Plan) -> Option<Plan> {
    let mut pacer = Pacer::new();
    let mut clock = FrameClock::new();
    let mut sound = Sound::new();
    let mut last: Option<u16> = None;
    let mut since_feedback = 0;
    let mut frames = [[0i32; 2]; MAX_FRAMES];
    let mut packet = [0u8; MAX_PACKET];
    let bytes = plan.playback.bytes;
    let mut n = pacer.next_frame();
    sound.read(&mut frames[..n]);
    let mut len = to_bytes(&frames[..n], bytes, &mut packet);
    loop {
        if let Some(next) = PLAN.try_take() {
            PLAYING.store(0, Ordering::Relaxed);
            if let Some(w) = chip::wireless() {
                w.ask(false, false);
            }
            return next;
        }
        let mut gone = 1;
        match usbh::iso_out(plan.addr, plan.playback.ep, &packet[..len]).await {
            Ok(()) => {
                PACKETS.fetch_add(1, Ordering::Relaxed);
                let now = usbh::frame();
                if let Some(last) = last {
                    gone = now.wrapping_sub(last) & 0x7FF;
                    MISSED.fetch_add(gone.saturating_sub(1) as u32, Ordering::Relaxed);
                    since_feedback += gone;
                }
                last = Some(now);
            }
            Err(_) => {
                ERRORS.fetch_add(1, Ordering::Relaxed);
            }
        }
        let start = clock.sent(Instant::now().as_micros(), gone, len);
        if let Some(f) = plan.playback.feedback
            && since_feedback >= f.period_ms.max(FEEDBACK_MS)
        {
            since_feedback = 0;
            let mut b = [0u8; 4];
            match usbh::iso_in(plan.addr, f.ep, &mut b).await {
                Ok(n) => {
                    // An empty one is no error: the card has nothing new to say.
                    if pacer.feedback(&b[..n]) {
                        PPM.store(pacer.ppm(), Ordering::Relaxed);
                    }
                }
                Err(_) => {
                    ERRORS.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        if plan.capture.is_none()
            && let Some(w) = chip::wireless()
        {
            sound.wireless_microphone(w, n);
        }
        let microphone = async {
            let Some(c) = plan.capture.filter(|_| LISTENERS.load(Ordering::Relaxed) != 0) else { return };
            let mut b = [0u8; MAX_PACKET];
            let room = (c.max_packet as usize).min(MAX_PACKET);
            match usbh::iso_in(plan.addr, c.ep, &mut b[..room]).await {
                Ok(n) => hear(mono(&b[..n], c.channels, c.bytes, MIC_GAIN.load(Ordering::Relaxed))),
                Err(_) => {
                    ERRORS.fetch_add(1, Ordering::Relaxed);
                }
            }
        };
        let next = async {
            n = pacer.next_frame();
            sound.read(&mut frames[..n]);
            len = to_bytes(&frames[..n], bytes, &mut packet);
        };
        // In this order: the transfer starts, and runs by itself while the CPU mixes.
        join(microphone, next).await;
        Timer::at(Instant::from_micros(start + READY_US)).await;
    }
}
