//! The switch boxes on the KVM's LINK chains (link-protocol.md §12): one [`Master`] per place a chain can start
//! ([`ChainPort`]: a middle rear port through its AT32F405, a front port through Hub-0). The firmware and the simulator
//! shuttle each chain's reports; the engine decides what the boxes show.
//!
//! - **On a switch** every box with a video unit selects the input its settings ([`BoxSetting`], by UID; a box without
//!   any has [`BoxSetting::DEFAULT`]) give the new host, and its LED takes the host's colour. A box with no input for
//!   that host keeps the one it has.
//! - **A box's button** moves the KVM to the host of the box's next input that has one the KVM can select
//!   ([`Boxes::next_host`]).
//! - The list the host software reads ([`Boxes::info`]) numbers the boxes over the chains in [`ChainPort`] order, then
//!   by hop: at most [`MAX_BOXES`] of them.

use kvm_proto::ctrl::{BOX_INPUTS, BoxInfo, BoxSetting, BoxVideo, CHAIN_PORTS, ChainPort, Host, MAX_BOXES};
use kvm_proto::ext::Uid;
use kvm_proto::ext::master::{Known, Master, MasterEvent};
use kvm_proto::ext::msg::{EventKind, NO_INPUT};
use kvm_proto::ext::usb::REPORT_LEN;
use kvm_proto::place::each;

/// What happened on the chains, for the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxNews {
    /// A box came, went or was read: the list changed (the new one gets the active host's input and colour).
    Changed,
    /// A box's video state changed (its input, its monitor, a PC on an input).
    Video,
    /// Someone pressed the button of the box `uid`.
    Pressed { chain: ChainPort, hop: u8, uid: Uid },
}

pub struct Boxes {
    chains: [Master; CHAIN_PORTS],
    /// The chain whose report goes first next time: each gets its turn.
    turn: usize,
}

impl Default for Boxes {
    fn default() -> Self {
        Self::new()
    }
}

/// `uid`'s settings: its slot's, or the default.
pub fn setting_of(settings: &[BoxSetting], uid: &Uid) -> BoxSetting {
    settings
        .iter()
        .find(|b| !b.is_free() && b.uid == *uid)
        .copied()
        .unwrap_or(BoxSetting { uid: *uid, ..BoxSetting::DEFAULT })
}

/// Every box on one chain shows `host`: the input its settings give that host (if one does), and `rgb` on its LED.
/// The KVM's chains ([`Boxes::follow`]) and a chain on a PC's own USB (the host software's direct mode) alike.
pub fn follow_chain(m: &mut Master, host: Host, rgb: [u8; 3], settings: &[BoxSetting]) {
    let mut todo: heapless::Vec<(u8, Uid, Option<u8>), { kvm_proto::ext::master::MAX_DEVICES }> = heapless::Vec::new();
    for d in m.devices().iter().filter(|d| d.ready()) {
        let _ = todo.push((d.hop, d.uid, d.video.map(|v| v.input)));
    }
    for (hop, uid, input) in todo {
        let s = setting_of(settings, &uid);
        if let Some(i) = s.input_of(host)
            && input != Some(i)
        {
            m.select(hop, i, s.retrain);
        }
        m.set_led(hop, rgb);
    }
}

/// The host a press on the button of the box at `hop` of chain `m` goes to: that of the box's next input after the one
/// it shows, round, which `selectable` takes; None if no input has one.
pub fn next_host_on(m: &Master, hop: u8, settings: &[BoxSetting], selectable: impl Fn(Host) -> bool) -> Option<Host> {
    let d = m.devices().iter().find(|d| d.hop == hop)?;
    let s = setting_of(settings, &d.uid);
    let inputs = d.video_unit().map_or(BOX_INPUTS as u8, |(_, n, _, _)| n.min(BOX_INPUTS as u8));
    let now = d.video.map_or(NO_INPUT, |v| v.input);
    let start = if now < inputs { now as usize + 1 } else { 0 };
    (0..inputs as usize)
        .map(|k| (start + k) % inputs as usize)
        .filter(|&i| i as u8 != now)
        .find_map(|i| s.inputs[i].filter(|h| selectable(*h)))
}

/// A box's video switch, from what the master knows of it.
pub fn box_video(d: &Known) -> Option<BoxVideo> {
    d.video_unit().map(|(_, inputs, interface, caps)| {
        let v = d.video;
        BoxVideo {
            inputs,
            interface,
            caps,
            input: v.map_or(NO_INPUT, |v| v.input),
            monitor: v.is_some_and(|v| v.monitor),
            edid: v.is_some_and(|v| v.edid_blocks > 0),
            inputs_hpd: v.map_or(0, |v| v.inputs_hpd),
        }
    })
}

/// A box as `Request::GetBox` gives it, from what the master knows of it.
pub fn box_info(index: u8, at: ChainPort, d: &Known) -> BoxInfo {
    let video = box_video(d);
    BoxInfo {
        index,
        at,
        hop: d.hop,
        uid: d.uid,
        kind: d.kind,
        fw: d.fw_version,
        hw_rev: d.hw_rev,
        compatible: d.compatible(),
        video,
    }
}

kvm_proto::placed! {
    impl Boxes {
        pub const fn new, place;
        chains: [const { Master::new() }; CHAIN_PORTS] => |p| each(p, Master::place),
        turn: 0,
    }
}

impl Boxes {
    /// A LINK device enumerated at `c` (the chain's first box): the master walks the chain.
    pub fn attach(&mut self, c: ChainPort, now: u32) {
        self.chains[c.index()].attach(now);
    }

    pub fn detach(&mut self, c: ChainPort) {
        self.chains[c.index()].detach();
    }

    pub fn is_attached(&self, c: ChainPort) -> bool {
        self.chains[c.index()].is_attached()
    }

    /// A report from the chain at `c`.
    pub fn report_in(&mut self, c: ChainPort, now: u32, report: &[u8]) {
        self.chains[c.index()].report_in(now, report);
    }

    /// The next report for a chain, the chains taking turns.
    pub fn report_out(&mut self, now: u32) -> Option<(ChainPort, [u8; REPORT_LEN])> {
        for k in 0..CHAIN_PORTS {
            let i = (self.turn + k) % CHAIN_PORTS;
            if let Some(r) = self.chains[i].report_out(now) {
                self.turn = (i + 1) % CHAIN_PORTS;
                return ChainPort::from_index(i).map(|c| (c, r));
            }
        }
        None
    }

    /// When [`Boxes::report_out`] has something to do next (`now` if at once).
    pub fn deadline(&self, now: u32) -> Option<u32> {
        self.chains
            .iter()
            .filter_map(Master::deadline)
            .map(|t| if t == 0 || (t.wrapping_sub(now) as i32) < 0 { now } else { t })
            .min_by_key(|t| t.wrapping_sub(now))
    }

    /// What the masters learned, one at a time.
    pub fn news(&mut self) -> Option<BoxNews> {
        for (i, m) in self.chains.iter_mut().enumerate() {
            while let Some(e) = m.event() {
                let chain = ChainPort::from_index(i)?;
                match e {
                    MasterEvent::Changed => return Some(BoxNews::Changed),
                    MasterEvent::Video { .. } => return Some(BoxNews::Video),
                    MasterEvent::Input { hop, uid, event } if event.kind == EventKind::ButtonDown => {
                        return Some(BoxNews::Pressed { chain, hop, uid });
                    }
                    MasterEvent::Input { .. } => {}
                }
            }
        }
        None
    }

    /// Every box, in list order, with its chain.
    pub fn list(&self) -> impl Iterator<Item = (ChainPort, &Known)> {
        self.chains
            .iter()
            .enumerate()
            .filter_map(|(i, m)| Some((ChainPort::from_index(i)?, m)))
            .flat_map(|(c, m)| m.devices().iter().map(move |d| (c, d)))
            .take(MAX_BOXES)
    }

    pub fn count(&self) -> usize {
        self.list().count()
    }

    fn at(&self, index: u8) -> Option<(ChainPort, u8)> {
        self.list().nth(index as usize).map(|(c, d)| (c, d.hop))
    }

    /// Box `index` of the list, as `Request::GetBox` gives it.
    pub fn info(&self, index: u8) -> Option<BoxInfo> {
        let (at, d) = self.list().nth(index as usize)?;
        Some(box_info(index, at, d))
    }

    /// The UID of box `index`.
    pub fn uid(&self, index: u8) -> Option<Uid> {
        self.list().nth(index as usize).map(|(_, d)| d.uid)
    }

    /// Box `index` selects `input` (`NO_INPUT`: none).
    pub fn select(&mut self, index: u8, input: u8, retrain: bool) -> bool {
        let Some((c, hop)) = self.at(index) else { return false };
        self.chains[c.index()].select(hop, input, retrain)
    }

    /// Box `index` blinks its indicator for `seconds` (0: stops).
    pub fn identify(&mut self, index: u8, seconds: u8) -> bool {
        let Some((c, hop)) = self.at(index) else { return false };
        self.chains[c.index()].identify(hop, seconds)
    }

    /// Every box shows `host`: the input its settings give that host (if one does), and `rgb` on its LED.
    pub fn follow(&mut self, host: Host, rgb: [u8; 3], settings: &[BoxSetting; MAX_BOXES]) {
        for m in self.chains.iter_mut() {
            follow_chain(m, host, rgb, settings);
        }
    }

    /// The host a press on the button of box `uid` (at `chain`, `hop`) goes to: that of the box's next input after
    /// the one it shows, round, which `selectable` takes; None if no input has one.
    pub fn next_host(
        &self,
        chain: ChainPort,
        hop: u8,
        settings: &[BoxSetting; MAX_BOXES],
        selectable: impl Fn(Host) -> bool,
    ) -> Option<Host> {
        next_host_on(&self.chains[chain.index()], hop, settings, selectable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kvm_proto::ext::sim::Chain;

    const A: Uid = [1; 12];
    const B: Uid = [2; 12];

    /// Runs the master and the simulated chain against each other until it settles.
    fn run(b: &mut Boxes, c: ChainPort, chain: &mut Chain<4>, now: &mut u32, ms: u32) {
        for _ in 0..ms {
            *now += 1;
            chain.tick(*now);
            while let Some(r) = chain.report_out() {
                b.report_in(c, *now, &r);
            }
            while let Some((at, r)) = b.report_out(*now) {
                assert_eq!(at, c);
                chain.report_in(*now, &r);
            }
        }
    }

    #[test]
    fn boxes_follow_the_host_and_a_press_names_the_next_input() {
        let mut b = Boxes::new();
        let mut chain: Chain<4> = Chain::new(&[A, B]);
        let mut now = 0;
        b.attach(ChainPort::Pc3, now);
        run(&mut b, ChainPort::Pc3, &mut chain, &mut now, 200);
        assert_eq!(b.count(), 2);
        let info = b.info(1).unwrap();
        assert_eq!((info.at, info.hop, info.uid, info.video.unwrap().inputs), (ChainPort::Pc3, 1, B, 3));
        while b.news().is_some() {}

        // Box B has input A on PC2; box A the default (PC2 on input B).
        let mut settings = [BoxSetting::free(); MAX_BOXES];
        settings[0] = BoxSetting { uid: B, inputs: [Some(Host::Pc2), None, Some(Host::Pc1)], retrain: false };
        b.follow(Host::Pc2, [9, 8, 7], &settings);
        run(&mut b, ChainPort::Pc3, &mut chain, &mut now, 100);
        assert_eq!((chain.input(0), chain.input(1)), (1, 0));
        assert_eq!(chain.led(1), [9, 8, 7]);
        // A host neither maps keeps the input.
        b.follow(Host::Bt1, [1, 1, 1], &settings);
        run(&mut b, ChainPort::Pc3, &mut chain, &mut now, 100);
        assert_eq!((chain.input(0), chain.input(1)), (1, 0));

        // B's button: its next input (B) has no host, the one after (C) is PC1.
        while b.news().is_some() {}
        chain.press(1, 0);
        run(&mut b, ChainPort::Pc3, &mut chain, &mut now, 300);
        let pressed = core::iter::from_fn(|| b.news()).find(|n| matches!(n, BoxNews::Pressed { .. }));
        let Some(BoxNews::Pressed { chain: c, hop, uid }) = pressed else { panic!("no press") };
        assert_eq!((c, hop, uid), (ChainPort::Pc3, 1, B));
        assert_eq!(b.next_host(c, hop, &settings, |_| true), Some(Host::Pc1));
        assert_eq!(b.next_host(c, hop, &settings, |h| h != Host::Pc1), None, "never the input it shows");

        // Unplugged: the list empties.
        b.detach(ChainPort::Pc3);
        assert_eq!(b.count(), 0);
        assert_eq!(b.news(), Some(BoxNews::Changed));
    }
}
