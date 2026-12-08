//! A simulated LINK chain of Type B switch boxes, without I/O: the device side ([`super::Device`]) of each box, the
//! hop forwarding and the `NOTIFY`s of the real box firmware, behind one USB report pipe. The master's tests and the
//! KVM simulator (`odkvmctl`) plug it in where a box's Port A would be.

use heapless::{Deque, Vec};

use super::device::{App, Device, Identity};
use super::msg::{AckStatus, Event, EventKind, Interface, Msg, NO_INPUT, UnitInfo, VideoState, status_flags, ty, video_caps};
use super::usb::{self, Answer, Assembler, Notify, REPORT_LEN, Status, Transact, op};
use super::{MAX_PAYLOAD, NOTIFY_REPEAT_MS, Uid, kind};

/// One simulated Type B box: video switch (3 inputs), side button, status LED.
pub struct SimBox {
    units: [UnitInfo; 3],
    pub input: u8,
    /// Bit n: a PC drives input n.
    pub inputs_hpd: u8,
    pub monitor: bool,
    pub led: [u8; 3],
    pub identify: u8,
    changed: bool,
}

impl SimBox {
    pub const fn new() -> Self {
        Self {
            units: [
                UnitInfo::Video { inputs: 3, outputs: 1, interface: Interface::TypeB, caps: video_caps::RETRAIN },
                UnitInfo::Input { buttons: 1, encoders: 0, axes: 0 },
                UnitInfo::Indicator { leds: 1 },
            ],
            input: 0,
            inputs_hpd: 0b011,
            monitor: true,
            led: [0; 3],
            identify: 0,
            changed: false,
        }
    }

    fn state(&self) -> VideoState {
        VideoState::plain(0, self.input, self.monitor, self.inputs_hpd)
    }
}

impl Default for SimBox {
    fn default() -> Self {
        Self::new()
    }
}

impl App for SimBox {
    fn units(&self) -> &[UnitInfo] {
        &self.units
    }

    fn status_flags(&mut self) -> u8 {
        if core::mem::take(&mut self.changed) { status_flags::VIDEO_CHANGED } else { 0 }
    }

    fn request(&mut self, req: &Msg<'_>, out: &mut [u8]) -> Result<(u8, usize), AckStatus> {
        let state = |s: &Self, out: &mut [u8]| {
            Msg::VideoState(s.state()).encode(out).map(|n| (ty::VIDEO_STATE, n)).map_err(|_| AckStatus::Malformed)
        };
        match *req {
            Msg::VideoSelect { unit: 0, input, .. } if input < 3 || input == NO_INPUT => {
                self.input = input;
                state(self, out)
            }
            Msg::VideoSelect { unit: 0, .. } => Err(AckStatus::Range),
            Msg::VideoGet { unit: 0 } => state(self, out),
            Msg::LedSet { unit: 2, first: 0, rgb } if rgb.len() >= 3 => {
                self.led.copy_from_slice(&rgb[..3]);
                Msg::Ack(AckStatus::Ok).encode(out).map(|n| (ty::ACK, n)).map_err(|_| AckStatus::Malformed)
            }
            Msg::LedBrightness { unit: 2, .. } => {
                Msg::Ack(AckStatus::Ok).encode(out).map(|n| (ty::ACK, n)).map_err(|_| AckStatus::Malformed)
            }
            Msg::VideoSelect { .. } | Msg::VideoGet { .. } | Msg::LedSet { .. } => Err(AckStatus::NoUnit),
            _ => Err(AckStatus::Unsupported),
        }
    }
}

struct Node {
    dev: Device<16>,
    app: SimBox,
    last_notify: Option<u32>,
}

/// A chain of up to `N` simulated boxes; hop 0 is the one on the master's port.
pub struct Chain<const N: usize> {
    nodes: Vec<Node, N>,
    asm: Assembler,
    out: Deque<[u8; REPORT_LEN], 32>,
    muted: bool,
    /// A box's downstream port changed: it says so in its next `STATUS` / `NOTIFY` (by hop).
    chain_changed: Option<u8>,
}

impl<const N: usize> Chain<N> {
    pub fn new(uids: &[Uid]) -> Self {
        let mut c = Self { nodes: Vec::new(), asm: Assembler::new(), out: Deque::new(), muted: false, chain_changed: None };
        for u in uids {
            c.push(*u);
        }
        c.chain_changed = None;
        c
    }

    /// A box plugged into the last one's Port B.
    pub fn push(&mut self, uid: Uid) {
        let id = Identity { uid, kind: kind::TYPE_B_BOX, fw_version: crate::version_u32(0, 1, 68), hw_rev: 1 };
        if self.nodes.push(Node { dev: Device::new(id), app: SimBox::new(), last_notify: None }).is_ok() {
            self.chain_changed = (self.nodes.len() >= 2).then(|| self.nodes.len() as u8 - 2);
        }
    }

    /// Keeps the first `n` boxes (the one at hop `n` was unplugged, with everything behind it).
    pub fn truncate(&mut self, n: usize) {
        if n < self.nodes.len() {
            self.nodes.truncate(n);
            self.chain_changed = n.checked_sub(1).map(|h| h as u8);
        }
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The box at `hop` answers nothing any more (unpowered in the middle of the chain).
    pub fn mute(&mut self, muted: bool) {
        self.muted = muted;
    }

    pub fn input(&self, hop: usize) -> u8 {
        self.nodes.get(hop).map_or(NO_INPUT, |n| n.app.input)
    }

    pub fn led(&self, hop: usize) -> [u8; 3] {
        self.nodes.get(hop).map_or([0; 3], |n| n.app.led)
    }

    pub fn uid(&self, hop: usize) -> Option<Uid> {
        self.nodes.get(hop).map(|n| n.dev.identity().uid)
    }

    /// Someone pressed (and released) the side button of the box at `hop`.
    pub fn press(&mut self, hop: usize, button: u8) {
        if let Some(n) = self.nodes.get_mut(hop) {
            for kind in [EventKind::ButtonDown, EventKind::ButtonUp] {
                n.dev.push_event(Event { unit: 1, kind, index: button, value: 0 });
            }
        }
    }

    /// A PC on input `input` of the box at `hop` started or stopped driving it.
    pub fn set_hpd(&mut self, hop: usize, input: u8, on: bool) {
        if let Some(n) = self.nodes.get_mut(hop) {
            n.app.inputs_hpd = if on { n.app.inputs_hpd | 1 << input } else { n.app.inputs_hpd & !(1 << input) };
            n.app.changed = true;
        }
    }

    /// One report from the master.
    pub fn report_in(&mut self, now: u32, report: &[u8]) {
        if self.muted {
            return;
        }
        let Ok(Some((o, id, data))) = self.asm.push(report) else { return };
        if o != op::TRANSACT {
            return;
        }
        let mut msg = [0u8; usb::MAX_MESSAGE];
        msg[..data.len()].copy_from_slice(data);
        let len = data.len();
        let mut payload = [0u8; MAX_PAYLOAD];
        let mut reply = [0u8; usb::MAX_MESSAGE];
        let n = match Transact::decode(&msg[..len]) {
            Ok(t) => match self.nodes.get_mut(t.hop as usize) {
                Some(node) => {
                    let (rt, n, _) = node.dev.handle(t.ty, t.payload, now, &mut node.app, &mut payload);
                    if Msg::decode(t.ty, t.payload).is_ok_and(|m| matches!(m, Msg::Poll { .. })) {
                        // the news went out with this STATUS
                        node.last_notify = None;
                        if self.chain_changed == Some(t.hop) {
                            self.chain_changed = None;
                            payload[0] |= status_flags::CHAIN;
                        }
                    }
                    Answer { status: Status::Ok, ty: rt, payload: &payload[..n] }.encode(&mut reply)
                }
                None => Answer::failed(Status::NoDevice).encode(&mut reply),
            },
            Err(_) => Answer::failed(Status::BadRequest).encode(&mut reply),
        };
        if let Ok(n) = n {
            for r in usb::reports(op::TRANSACT | op::REPLY, id, &reply[..n]) {
                let _ = self.out.push_back(r);
            }
        }
    }

    /// Each box's `NOTIFY` while it holds news its master hasn't fetched.
    pub fn tick(&mut self, now: u32) {
        if self.muted {
            return;
        }
        let changed = self.chain_changed;
        for (hop, node) in self.nodes.iter_mut().enumerate() {
            node.dev.tick(now);
            let mut flags = if node.dev.queued_events() > 0 { status_flags::MORE } else { 0 };
            if node.app.changed {
                flags |= status_flags::VIDEO_CHANGED;
            }
            if changed == Some(hop as u8) {
                flags |= status_flags::CHAIN;
            }
            if flags == 0 || !node.dev.master_present() {
                continue;
            }
            if node.last_notify.is_some_and(|t| now.wrapping_sub(t) < NOTIFY_REPEAT_MS) {
                continue;
            }
            node.last_notify = Some(now);
            for r in usb::reports(op::NOTIFY, 0, &Notify { hop: hop as u8, flags }.encode()) {
                let _ = self.out.push_back(r);
            }
        }
    }

    /// The next report for the master.
    pub fn report_out(&mut self) -> Option<[u8; REPORT_LEN]> {
        self.out.pop_front()
    }
}
