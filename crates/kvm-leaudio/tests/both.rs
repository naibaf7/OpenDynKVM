//! The KVM's client ([`Group`]) against its server ([`Server`]): each was written from the specifications, and here each
//! has to do with what the other one says.

use kvm_leaudio::ascs;
use kvm_leaudio::group::{Channels, Do, Group, Member, Side};
use kvm_leaudio::pacs::{self, Setting};
use kvm_leaudio::server::{self, Do as Task, Offer, SINK_LOCATIONS, SINK_PAC, SOURCE_LOCATIONS, SOURCE_PAC, Server};

const LINK: u16 = 1;

struct Pair {
    host: Group,
    kvm: Server,
    now: u64,
    /// The streams' numbers, by the host's handle; the KVM's is 0x100 more.
    streams: Vec<(u16, u8)>,
    /// Connected streams, by the host's handle.
    up: Vec<u16>,
}

impl Pair {
    fn new(offer: Offer) -> Pair {
        let mut kvm = Server::new();
        kvm.offer(offer);
        let side = |pac: &[u8], locations, endpoints: &[u8]| {
            let mut s = Side { locations: u32::from_le_bytes(locations), ..Side::default() };
            s.records.add(pac);
            s.endpoints = endpoints.iter().copied().collect();
            s
        };
        let member = Member {
            link: LINK,
            plays: side(&SINK_PAC, SINK_LOCATIONS, &[1, 2]),
            records: side(&SOURCE_PAC, SOURCE_LOCATIONS, &[3]),
            contexts: pacs::contexts(&offer.contexts()).unwrap(),
            set_size: 1,
        };
        let mut host = Group::new();
        host.join(0, member);
        let mut p = Pair { host, kvm, now: 0, streams: vec![], up: vec![] };
        for i in 0..server::ENDPOINTS {
            p.tell(i);
        }
        p
    }

    fn tell(&mut self, i: usize) {
        self.host.endpoint(0, &self.kvm.value(i));
    }

    fn down(&mut self, handle: u16) {
        if let Some(at) = self.up.iter().position(|h| *h == handle) {
            self.up.swap_remove(at);
            assert!(self.host.disconnected(handle));
            self.kvm.disconnected(handle + 0x100);
        }
    }

    fn step(&mut self) {
        self.now += 10;
        while let Some(d) = self.host.poll(self.now) {
            match d {
                Do::Write(_, m) => {
                    let answer = self.kvm.write(&m);
                    assert_eq!(ascs::answer(&answer).unwrap().1, None, "{m:?} got {answer:?}");
                    self.host.answered(0, &answer);
                }
                Do::Make(p) => {
                    self.streams = p.streams.iter().enumerate().map(|(i, s)| (0x10 + i as u16, s.cis)).collect();
                    let handles: Vec<u16> = self.streams.iter().map(|s| s.0).collect();
                    self.host.made(Some(&handles));
                }
                Do::Connect(pairs) => {
                    self.host.connecting(true);
                    for (handle, link) in pairs {
                        assert_eq!(link, LINK);
                        let cis = self.streams.iter().find(|s| s.0 == handle).unwrap().1;
                        assert!(self.kvm.requested(1, cis, handle + 0x100), "stream {cis}");
                        self.up.push(handle);
                        self.kvm.connected(handle + 0x100, true);
                        self.host.connected(handle, true);
                    }
                }
                Do::Attach { .. } => self.host.attached(true),
                Do::Disconnect(h) => self.down(h),
                Do::Remove => self.host.removed(),
            }
            self.notify();
        }
        self.notify();
    }

    fn notify(&mut self) {
        while let Some(t) = self.kvm.poll(self.now) {
            match t {
                Task::Attach { handle, to_host } => self.kvm.attached(handle, to_host, true),
                Task::Disconnect(h) => self.down(h - 0x100),
            }
        }
        while let Some(i) = self.kvm.take_changed() {
            self.tell(i);
        }
    }

    fn run(&mut self, steps: usize) {
        for _ in 0..steps {
            self.step();
        }
    }
}

const ALL: Offer = Offer { sound: true, microphone: true };

#[test]
fn music_then_a_call_then_nothing() {
    let mut p = Pair::new(ALL);
    p.host.want(true, false);
    p.run(400);
    let (host, kvm) = (p.host.playing().expect("plays"), p.kvm.hearing().expect("hears"));
    assert_eq!(host.setting, Setting { hz: 48_000, octets: 100 });
    assert_eq!((host.setting, host.streams.len()), (kvm.setting, kvm.streams.len()));
    assert_eq!(kvm.streams[..], [(host.streams[0].0 + 0x100, Channels::Stereo)]);
    assert_eq!(kvm.microphone, None);

    p.host.want(true, true);
    p.run(400);
    let (host, kvm) = (p.host.playing().expect("plays"), p.kvm.hearing().expect("hears"));
    assert_eq!(kvm.microphone.map(|(h, s)| (h - 0x100, s.hz)), host.microphone.map(|h| (h, 16_000)));
    assert!(kvm.microphone.is_some() && kvm.setting == host.setting);

    p.host.want(false, false);
    p.run(400);
    assert_eq!((p.host.playing(), p.kvm.hearing(), p.kvm.busy(), p.up.len()), (None, None, false, 0));
}

#[test]
fn the_kvm_ends_it_and_the_host_comes_back() {
    let mut p = Pair::new(ALL);
    p.host.want(true, true);
    p.run(400);
    assert!(p.kvm.hearing().is_some());
    p.kvm.give_way();
    p.notify();
    assert!(p.up.is_empty() && p.kvm.hearing().is_none());
    // The host tries again by itself.
    p.run(3000);
    assert!(p.kvm.hearing().is_some_and(|h| h.microphone.is_some()));
}

#[test]
fn nothing_offered_nothing_played() {
    let mut p = Pair::new(Offer::default());
    p.host.want(true, true);
    p.run(400);
    assert!(p.host.playing().is_none() && p.kvm.hearing().is_none() && p.up.is_empty());
    let mut p = Pair::new(Offer { sound: true, microphone: false });
    p.host.want(true, true);
    p.run(400);
    assert!(p.kvm.hearing().is_some_and(|h| h.microphone.is_none()));
}
