//! [`Group`] against simulated devices and a simulated controller, which hold it to the rules of ASCS and HCI: each
//! panics at what a real one would refuse.

use std::collections::VecDeque;

use kvm_leaudio::ascs::State;
use kvm_leaudio::group::{Channels, Do, Fault, Group, Member, Parameters, Side, Step};
use kvm_leaudio::pacs::Setting;

const MEDIA_AND_CALLS: u16 = 0x0007;

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// An endpoint of a device.
#[derive(Clone, Debug)]
struct Ase {
    id: u8,
    plays: bool,
    state: State,
    codec: Vec<u8>,
    qos: Vec<u8>,
    context: u16,
    /// The client is ready for its data.
    ready: bool,
}

#[derive(Clone)]
struct Device {
    link: u16,
    rates: u16,
    channels: u8,
    locations: u32,
    set_size: u8,
    ases: Vec<Ase>,
    /// Refuses codec settings above this rate's bit.
    refuses: u16,
    /// Keeps its codec configured when released.
    caches: bool,
    /// Delay it plays with, µs.
    delay: (u32, u32),
    says: VecDeque<Vec<u8>>,
    answers: VecDeque<Vec<u8>>,
}

fn device(link: u16, locations: u32, channels: u8, plays: u8, records: u8) -> Device {
    let ase = |id, plays| Ase { id, plays, state: State::Idle, codec: vec![], qos: vec![], context: 0, ready: false };
    Device {
        link,
        rates: 0b1011_0100,
        channels,
        locations,
        set_size: 1,
        ases: (1..=plays).map(|i| ase(i, true)).chain((1..=records).map(|i| ase(plays + i, false))).collect(),
        refuses: 0,
        caches: true,
        delay: (20_000, 40_000),
        says: VecDeque::new(),
        answers: VecDeque::new(),
    }
}

fn pac(rates: u16, channels: u8) -> Vec<u8> {
    let [a, b] = rates.to_le_bytes();
    let mut v = vec![1, 6, 0, 0, 0, 0, 19, 3, 1, a, b, 2, 2, 3, 2, 3, channels, 5, 4, 26, 0, 155, 0, 2, 5, 2];
    v[6] = (v.len() - 7) as u8;
    v.push(0);
    v
}

impl Device {
    fn member(&self) -> Member {
        let side = |plays: bool, rates, channels, locations| {
            let mut s = Side { locations, ..Side::default() };
            s.records.add(&pac(rates, channels));
            s.endpoints = self.ases.iter().filter(|a| a.plays == plays).map(|a| a.id).collect();
            s
        };
        Member {
            link: self.link,
            plays: side(true, self.rates, self.channels, self.locations),
            records: side(false, 0b100, 1, 1),
            contexts: (MEDIA_AND_CALLS, MEDIA_AND_CALLS),
            set_size: self.set_size,
        }
    }

    fn value(&self, a: &Ase) -> Vec<u8> {
        let mut v = vec![a.id, a.state as u8];
        if a.state == State::CodecConfigured {
            let ([a, b, c, _], [d, e, f, _]) = (self.delay.0.to_le_bytes(), self.delay.1.to_le_bytes());
            v.extend([0, 3, 5, 100, 0, a, b, c, d, e, f, 0, 0, 0, 0, 0, 0, 6, 0, 0, 0, 0, 0]);
        }
        v
    }

    fn go(&mut self, i: usize, state: State) {
        self.ases[i].state = state;
        let v = self.value(&self.ases[i]);
        self.says.push_back(v);
    }

    fn write(&mut self, m: &[u8]) {
        use State::*;
        let (op, id) = (m[0], m[2]);
        assert_eq!(m[1], 1);
        let i = self.ases.iter().position(|a| a.id == id).expect("an endpoint of this device");
        let state = self.ases[i].state;
        let allowed = match op {
            1 => matches!(state, Idle | CodecConfigured | QosConfigured),
            2 => matches!(state, CodecConfigured | QosConfigured),
            3 => state == QosConfigured,
            4 => state == Enabling && !self.ases[i].plays,
            8 => !matches!(state, Idle | Releasing),
            _ => panic!("operation {op}"),
        };
        assert!(allowed, "operation {op} in {state:?}");
        if op == 1 && 1 << (m[13] - 1) & self.refuses != 0 {
            self.answers.push_back(vec![op, 1, id, 8, 1]);
            return;
        }
        self.answers.push_back(vec![op, 1, id, 0, 0]);
        match op {
            1 => {
                self.ases[i].codec = m[3..].to_vec();
                self.go(i, CodecConfigured);
            }
            2 => {
                self.ases[i].qos = m[3..].to_vec();
                let delay = u32::from_le_bytes([m[15], m[16], m[17], 0]);
                assert!((self.delay.0..=self.delay.1).contains(&delay), "delay {delay}");
                self.go(i, QosConfigured);
            }
            3 => {
                assert_eq!(m[3..6], [4, 3, 2]);
                self.ases[i].context = u16::from_le_bytes([m[6], m[7]]);
                self.ases[i].ready = false;
                self.go(i, Enabling);
            }
            4 => self.ases[i].ready = true,
            _ => self.go(i, Releasing),
        }
    }

    /// What it does by itself, `up` telling whether a stream of it is connected and attached.
    fn run(&mut self, up: impl Fn(u8) -> bool) {
        for i in 0..self.ases.len() {
            let a = &self.ases[i];
            let up = a.qos.get(1).is_some_and(|cis| up(*cis));
            match a.state {
                State::Enabling if up && (a.plays || a.ready) => self.go(i, State::Streaming),
                State::Streaming if !up => self.go(i, State::QosConfigured),
                State::Releasing if !up => {
                    self.ases[i].qos.clear();
                    self.go(i, if self.caches { State::CodecConfigured } else { State::Idle });
                }
                _ => {}
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Cis {
    Down,
    Coming,
    Up,
}

/// The simulation: one of the group's devices each in `devices`.
struct World {
    group: Group,
    devices: [Option<Device>; 2],
    made: Option<Parameters>,
    streams: Vec<(Cis, u16, usize)>,
    now: u64,
    rng: Rng,
    /// Settings the controller has no room for.
    refuse_sdu: u16,
    /// A stream never comes.
    deaf: bool,
    did: Vec<Do>,
    faults: Vec<Fault>,
}

impl World {
    fn new(seed: u64) -> World {
        World {
            group: Group::new(),
            devices: [None, None],
            made: None,
            streams: vec![],
            now: 0,
            rng: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
            refuse_sdu: u16::MAX,
            deaf: false,
            did: vec![],
            faults: vec![],
        }
    }

    fn join(&mut self, m: usize, mut d: Device) {
        self.group.join(m, d.member());
        for a in &d.ases {
            self.group.endpoint(m, &d.value(a));
        }
        d.says.clear();
        self.devices[m] = Some(d);
    }

    fn leave(&mut self, m: usize) {
        let d = self.devices[m].take().unwrap();
        self.group.leave(m);
        for (i, s) in self.streams.iter_mut().enumerate() {
            if s.1 == d.link && s.0 != Cis::Down {
                s.0 = Cis::Down;
                self.group.disconnected(0x60 + i as u16);
            }
        }
    }

    fn act(&mut self, d: Do) {
        match &d {
            Do::Write(m, msg) => match &mut self.devices[*m] {
                Some(d) => d.write(msg),
                None => self.group.write_failed(*m),
            },
            Do::Make(p) => {
                assert!(self.made.is_none(), "the group exists");
                assert!(!p.streams.is_empty() && (5..=4000).contains(&p.latency_out) && p.latency_in >= 5);
                if p.streams.iter().any(|s| s.sdu_out > self.refuse_sdu) {
                    self.group.made(None);
                } else {
                    self.streams = p.streams.iter().map(|_| (Cis::Down, 0, 0)).collect();
                    self.made = Some(p.clone());
                    let h: Vec<u16> = (0..p.streams.len()).map(|i| 0x60 + i as u16).collect();
                    self.group.made(Some(&h));
                }
            }
            Do::Connect(pairs) => {
                assert_eq!(pairs.len(), self.streams.len());
                for (h, link) in pairs {
                    let s = &mut self.streams[*h as usize - 0x60];
                    assert_eq!(s.0, Cis::Down);
                    // A device that left in the meantime: its stream fails at once.
                    if self.devices.iter().flatten().any(|d| d.link == *link) {
                        *s = (Cis::Coming, *link, 0);
                    } else {
                        self.group.connecting(false);
                        return;
                    }
                }
                self.group.connecting(true);
            }
            Do::Attach { handle, out } => {
                let s = &mut self.streams[*handle as usize - 0x60];
                let p = &self.made.as_ref().unwrap().streams[*handle as usize - 0x60];
                assert!(if *out { p.sdu_out } else { p.sdu_in } > 0);
                if s.0 == Cis::Up {
                    s.2 += 1;
                }
                self.group.attached(s.0 == Cis::Up);
            }
            Do::Disconnect(h) => {
                let s = &mut self.streams[*h as usize - 0x60];
                if s.0 != Cis::Down {
                    *s = (Cis::Down, 0, 0);
                    self.group.disconnected(*h);
                }
            }
            Do::Remove => {
                assert!(self.streams.iter().all(|s| s.0 == Cis::Down), "a stream is still connected");
                self.made = None;
                self.streams.clear();
                self.group.removed();
            }
        }
        self.did.push(d);
    }

    fn step(&mut self) {
        self.now += 1 + self.rng.below(20);
        let made = self.made.clone();
        for m in 0..2 {
            let Some(d) = &mut self.devices[m] else { continue };
            let (streams, link) = (&self.streams, d.link);
            if self.rng.below(2) == 0 {
                d.run(|cis| {
                    let ways = made.as_ref().map(|p| {
                        let s = &p.streams[cis as usize];
                        (s.sdu_out > 0) as usize + (s.sdu_in > 0) as usize
                    });
                    streams.get(cis as usize).is_some_and(|s| s.0 == Cis::Up && s.1 == link && Some(s.2) == ways)
                });
            }
            if self.rng.below(2) == 0
                && let Some(v) = d.says.pop_front()
            {
                self.group.endpoint(m, &v);
            }
            if self.rng.below(2) == 0
                && let Some(v) = d.answers.pop_front()
            {
                self.group.answered(m, &v);
            }
        }
        for i in 0..self.streams.len() {
            if self.streams[i].0 == Cis::Coming && !self.deaf && self.rng.below(5) == 0 {
                self.streams[i].0 = Cis::Up;
                assert!(self.group.connected(0x60 + i as u16, true));
            }
        }
        if let Some(d) = self.group.poll(self.now) {
            self.act(d);
        }
        self.faults.extend(self.group.take_fault());
    }

    fn run_for(&mut self, ms: u64) {
        let end = self.now + ms;
        while self.now < end {
            self.step();
        }
    }

    /// Runs until it streams, and checks that everybody agrees.
    fn streams(&mut self) -> Vec<Channels> {
        let end = self.now + 60_000;
        while self.group.playing().is_none() {
            assert!(self.now < end, "stuck in {:?}, {:?}", self.group.step(), self.faults);
            self.step();
        }
        let p = self.group.playing().unwrap();
        for d in self.devices.iter().flatten() {
            let used = d.ases.iter().filter(|a| a.state == State::Streaming);
            assert!(used.clone().any(|a| a.plays), "a device that hears nothing");
            for a in used {
                let cis = &self.made.as_ref().unwrap().streams[a.qos[1] as usize];
                let sdu = u16::from_le_bytes([a.qos[7], a.qos[8]]);
                assert_eq!(sdu, if a.plays { cis.sdu_out } else { cis.sdu_in });
            }
        }
        assert_eq!(p.streams.len(), self.streams.len());
        p.streams.iter().map(|s| s.1).collect()
    }
}

fn hz(w: &World) -> u32 {
    w.group.playing().unwrap().setting.hz
}

#[test]
fn a_stereo_headset_gets_one_stream() {
    for seed in 1..200 {
        let mut w = World::new(seed);
        w.join(0, device(1, 3, 3, 1, 1));
        w.run_for(1000);
        assert_eq!(w.group.step(), Step::Idle);
        w.group.want(true, false);
        assert_eq!(w.streams(), [Channels::Stereo]);
        assert_eq!(w.group.playing().unwrap().setting, Setting { hz: 48_000, octets: 100 });
        assert_eq!(w.made.as_ref().unwrap().streams[0].sdu_out, 200);
        assert_eq!(w.devices[0].as_ref().unwrap().ases[0].context, 4);
        assert_eq!(w.group.playing().unwrap().microphone, None);
        assert!(w.faults.is_empty());
        // Silence: everything is let go.
        w.group.want(false, false);
        w.run_for(3000);
        assert_eq!((w.group.step(), w.made.is_none()), (Step::Idle, true));
        assert!(w.faults.is_empty());
    }
}

#[test]
fn a_headset_with_two_endpoints_gets_two_streams() {
    let mut w = World::new(1);
    w.join(0, device(1, 3, 1, 2, 1));
    w.group.want(true, true);
    assert_eq!(w.streams(), [Channels::Left, Channels::Right]);
    let d = w.devices[0].as_ref().unwrap();
    assert_eq!((d.ases[0].codec[16], d.ases[1].codec[16]), (1, 2));
    assert_eq!(w.group.playing().unwrap().microphone, Some(0x60));
}

#[test]
fn a_mono_speaker_gets_both_channels_mixed() {
    for locations in [0, 1, 3] {
        let mut w = World::new(1);
        w.join(0, device(1, locations, 1, 1, 0));
        w.group.want(true, true);
        assert_eq!(w.streams(), [Channels::Mono]);
        assert!(!w.group.has_microphone());
        assert_eq!(w.group.playing().unwrap().microphone, None);
        assert_eq!(hz(&w), 48_000);
    }
}

#[test]
fn the_microphone_comes_and_goes() {
    for seed in 1..200 {
        let mut w = World::new(seed);
        w.join(0, device(1, 3, 3, 1, 1));
        w.group.want(true, false);
        w.streams();
        w.group.want(true, true);
        w.step();
        w.streams();
        assert_eq!((hz(&w), w.group.playing().unwrap().microphone), (32_000, Some(0x60)));
        let d = w.devices[0].as_ref().unwrap();
        assert_eq!((d.ases[0].context, d.ases[1].context), (2, 2));
        assert_eq!(w.made.as_ref().unwrap().streams[0].sdu_in, 40);
        w.group.want(true, false);
        w.step();
        w.streams();
        assert_eq!((hz(&w), w.group.playing().unwrap().microphone), (48_000, None));
        assert!(w.faults.is_empty(), "{:?}", w.faults);
    }
}

fn earbuds() -> [Device; 2] {
    let mut pair = [device(1, 1, 1, 1, 1), device(2, 2, 1, 1, 1)];
    pair.iter_mut().for_each(|d| d.set_size = 2);
    pair[1].delay = (30_000, 60_000);
    pair
}

#[test]
fn earbuds_get_a_side_each_and_the_same_delay() {
    for seed in 1..200 {
        let mut w = World::new(seed);
        let [left, right] = earbuds();
        w.group.want(true, true);
        w.join(1, right);
        w.run_for(1000);
        assert!(w.did.is_empty(), "it waits for the other one");
        w.join(0, left);
        assert_eq!(w.streams(), [Channels::Left, Channels::Right]);
        assert!(w.faults.is_empty());
        let delays: Vec<_> = w.devices.iter().flatten().map(|d| d.ases[0].qos[12..15].to_vec()).collect();
        assert_eq!(delays[0], delays[1]);
    }
}

#[test]
fn a_lone_earbud_plays_both_channels_until_the_other_one_comes() {
    for seed in 1..200 {
        let mut w = World::new(seed);
        let [left, right] = earbuds();
        w.join(0, left);
        w.group.want(true, false);
        assert_eq!(w.streams(), [Channels::Mono]);
        w.join(1, right.clone());
        w.step();
        assert_eq!(w.streams(), [Channels::Left, Channels::Right]);
        // And after it left, out of reach.
        w.leave(1);
        assert_eq!(w.streams(), [Channels::Mono]);
        w.join(1, right);
        w.step();
        assert_eq!(w.streams(), [Channels::Left, Channels::Right]);
    }
}

#[test]
fn what_is_refused_is_tried_with_less() {
    let mut w = World::new(1);
    let mut d = device(1, 3, 3, 1, 1);
    d.refuses = 1 << 7;
    w.join(0, d);
    w.group.want(true, false);
    w.streams();
    assert_eq!(hz(&w), 32_000);
    assert_eq!(w.faults, [Fault::Refused { operation: 1, endpoint: 1, code: 8, reason: 1 }]);

    let mut w = World::new(1);
    w.refuse_sdu = 120;
    w.join(0, device(1, 3, 3, 1, 1));
    w.group.want(true, false);
    w.streams();
    assert_eq!(hz(&w), 24_000);
    assert_eq!(w.faults, [Fault::Controller(Step::Make); 2]);
}

#[test]
fn a_stream_that_never_comes_is_tried_less_and_less() {
    let mut w = World::new(1);
    w.deaf = true;
    w.join(0, device(1, 3, 3, 1, 1));
    w.group.want(true, false);
    w.run_for(180_000);
    assert!(w.faults.iter().all(|f| *f == Fault::Late(Step::Connect)));
    assert!((6..=9).contains(&w.faults.len()), "{}", w.faults.len());
    w.deaf = false;
    w.streams();
}

#[test]
fn a_lost_stream_comes_back() {
    let mut w = World::new(1);
    w.join(0, device(1, 3, 3, 1, 1));
    w.group.want(true, false);
    w.streams();
    w.streams[0] = (Cis::Down, 0, 0);
    assert!(w.group.disconnected(0x60));
    w.step();
    assert_eq!(w.faults, [Fault::Lost]);
    w.streams();
    assert!(!w.group.disconnected(0x40), "somebody else's");
}

/// The KVM restarted while a headset streamed.
#[test]
fn endpoints_left_running_are_let_go_first() {
    let mut w = World::new(1);
    let mut d = device(1, 3, 3, 1, 1);
    d.ases[0].state = State::Streaming;
    d.ases[0].qos = vec![1, 0];
    w.join(0, d);
    w.group.want(true, false);
    w.streams();
    assert!(w.faults.is_empty());
}

#[test]
fn a_device_without_room_for_the_kvm_is_left_alone() {
    let mut w = World::new(1);
    let mut d = device(1, 3, 3, 1, 1);
    d.rates = 1;
    w.join(0, d);
    w.group.want(true, true);
    w.run_for(20_000);
    assert!(w.did.is_empty());
    // Busy with a phone: it says when it is available again.
    let mut w = World::new(1);
    w.join(0, device(1, 3, 3, 1, 1));
    w.group.contexts(0, &[0, 0, 0, 0]);
    w.group.want(true, true);
    w.run_for(20_000);
    assert!(w.did.is_empty());
    w.group.contexts(0, &[1, 0, 1, 0]);
    w.streams();
    assert_eq!(w.devices[0].as_ref().unwrap().ases[0].context, 1);
}

/// Whatever happens in whatever order: no rule is broken, and it streams once things are quiet.
#[test]
fn anything_can_happen() {
    for seed in 1..3000 {
        let mut w = World::new(seed);
        let pair = earbuds();
        for _ in 0..12 {
            match w.rng.below(6) {
                0 => w.group.want(true, true),
                1 => w.group.want(true, false),
                2 => w.group.want(false, false),
                3 | 4 => {
                    let m = w.rng.below(2) as usize;
                    if w.devices[m].is_some() {
                        w.leave(m);
                    } else {
                        let mut d = pair[m].clone();
                        d.caches = w.rng.below(2) == 0;
                        w.join(m, d);
                    }
                }
                _ => {
                    if let Some(i) = w.streams.iter().position(|s| s.0 == Cis::Up) {
                        w.streams[i] = (Cis::Down, 0, 0);
                        w.group.disconnected(0x60 + i as u16);
                    }
                }
            }
            let ms = w.rng.below(800);
            w.run_for(ms);
        }
        for (m, d) in pair.iter().enumerate() {
            if w.devices[m].is_none() {
                w.join(m, d.clone());
            }
        }
        w.group.want(true, true);
        // The way it was is still up until the next step.
        w.run_for(100);
        assert_eq!(w.streams(), [Channels::Left, Channels::Right], "seed {seed}");
    }
}
