//! RFCOMM (TS 07.10 as Bluetooth uses it) as far as a headset's calls need it: one multiplexer with one serial channel,
//! opened by either side, credit-based flow control. The ESP32-S31 port only.

use heapless::Vec;

/// A frame, the payload of an L2CAP PDU.
pub type Frame = Vec<u8, 140>;
pub type Frames = Vec<Frame, 6>;

const SABM: u8 = 0x2F;
const UA: u8 = 0x63;
const DM: u8 = 0x0F;
const DISC: u8 = 0x43;
const UIH: u8 = 0xEF;
/// Poll/final; in a UIH frame: a byte of credits comes first.
const PF: u8 = 0x10;

/// The multiplexer's own commands (their type, without the command bit).
mod mux {
    pub const PN: u8 = 0x81;
    pub const MSC: u8 = 0xE1;
    pub const RPN: u8 = 0x91;
    pub const RLS: u8 = 0x51;
    pub const TEST: u8 = 0x21;
    pub const FCON: u8 = 0xA1;
    pub const FCOFF: u8 = 0x61;
    pub const NSC: u8 = 0x11;
    /// Set in a command, clear in its answer.
    pub const COMMAND: u8 = 0x02;
}

/// Data bytes in a frame: what every device takes.
const N1: usize = 127;
/// Frames the other side may send before it gets new credits.
const CREDITS: u8 = 7;
/// Ready to communicate, ready to receive, data valid.
const MODEM: u8 = 0x8D;

/// The check sequence: CRC-8, bits reversed.
const fn fcs(data: &[u8]) -> u8 {
    let (mut c, mut i) = (0xFFu8, 0);
    while i < data.len() {
        c ^= data[i];
        let mut b = 0;
        while b < 8 {
            c = if c & 1 != 0 { c >> 1 ^ 0xE0 } else { c >> 1 };
            b += 1;
        }
        i += 1;
    }
    !c
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Happened {
    /// The serial channel is open.
    Open,
    /// It went, or was refused.
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Waiting for the multiplexer (its SABM, or the UA to ours).
    Start,
    /// It is up; the channel isn't.
    Up,
    Open,
    Closed,
}

#[derive(Debug)]
pub struct Rfcomm {
    /// The KVM opened the multiplexer.
    initiator: bool,
    /// The serial channel's address: the server channel, and whose server it is.
    dlci: u8,
    state: State,
    /// Frames the KVM may send; None: the other side doesn't count.
    credits: Option<u16>,
    /// Frames the other side may still send.
    given: u8,
    frame: usize,
    /// Waiting for credits.
    waiting: Vec<u8, 512>,
}

impl Rfcomm {
    /// To server channel `channel` of the other side: the first frame.
    pub fn connect(channel: u8) -> (Rfcomm, Frame) {
        let r = Rfcomm::new(true, channel);
        let f = r.frame(0, SABM | PF, None, &[], true);
        (r, f)
    }

    /// Waits for the other side to connect to the KVM's server channel `channel`.
    pub fn accept(channel: u8) -> Rfcomm {
        Rfcomm::new(false, channel)
    }

    fn new(initiator: bool, channel: u8) -> Rfcomm {
        Rfcomm {
            initiator,
            // The last bit is the initiator's: a server of the side that didn't open the multiplexer has 0.
            dlci: channel << 1,
            state: State::Start,
            credits: Some(0),
            given: CREDITS,
            frame: N1,
            waiting: Vec::new(),
        }
    }

    pub fn open(&self) -> bool {
        self.state == State::Open
    }

    fn frame(&self, dlci: u8, control: u8, credits: Option<u8>, info: &[u8], command: bool) -> Frame {
        // Set in the initiator's commands and in the answers to them; data counts as a command.
        let cr = command == self.initiator;
        let mut f = Frame::new();
        let len = info.len();
        let _ = f.extend_from_slice(&[dlci << 2 | (cr as u8) << 1 | 1, control]);
        if len <= 127 {
            let _ = f.push((len as u8) << 1 | 1);
        } else {
            let _ = f.extend_from_slice(&[(len as u8) << 1, (len >> 7) as u8]);
        }
        let check = if control & !PF == UIH { fcs(&f[..2]) } else { fcs(&f) };
        if let Some(c) = credits {
            let _ = f.push(c);
        }
        let _ = f.extend_from_slice(info);
        let _ = f.push(check);
        f
    }

    fn mux(&self, kind: u8, value: &[u8]) -> Frame {
        let mut b = Vec::<u8, 64>::new();
        let _ = b.extend_from_slice(&[kind, (value.len() as u8) << 1 | 1]);
        let _ = b.extend_from_slice(value);
        self.frame(0, UIH, None, &b, true)
    }

    fn negotiation(&self, kind: u8, flow: u8) -> Frame {
        let n1 = (self.frame as u16).to_le_bytes();
        self.mux(kind, &[self.dlci, flow, 7, 0, n1[0], n1[1], 0, CREDITS])
    }

    /// Sends `data` over the channel, as far as there are credits; the rest as they come.
    pub fn send(&mut self, data: &[u8], out: &mut Frames) {
        // An answer nobody waits for any more is no loss.
        let _ = self.waiting.extend_from_slice(data);
        self.pump(out);
    }

    fn pump(&mut self, out: &mut Frames) {
        while self.state == State::Open && !self.waiting.is_empty() && self.credits != Some(0) && !out.is_full() {
            let n = self.waiting.len().min(self.frame);
            let f = self.frame(self.dlci, UIH, None, &self.waiting[..n], true);
            let _ = out.push(f);
            self.waiting.drain(..n);
            if let Some(c) = &mut self.credits {
                *c -= 1;
            }
        }
    }

    /// Takes a frame; the channel's data goes to `data`.
    pub fn receive(&mut self, f: &[u8], out: &mut Frames, mut data: impl FnMut(&[u8])) -> Option<Happened> {
        let &[address, control, l, ..] = f else { return None };
        let (len, mut at) = match l & 1 {
            1 => ((l >> 1) as usize, 3),
            _ => ((l >> 1) as usize | (*f.get(3)? as usize) << 7, 4),
        };
        let kind = control & !PF;
        let check = if kind == UIH { fcs(&f[..2]) } else { fcs(&f[..at]) };
        let mut credits = 0;
        let dlci = address >> 2;
        if kind == UIH && control & PF != 0 && dlci != 0 {
            credits = *f.get(at)?;
            at += 1;
        }
        let info = f.get(at..at + len)?;
        if *f.get(at + len)? != check {
            return None;
        }
        let before = self.state;
        match kind {
            SABM if dlci == 0 && !self.initiator => {
                *self = Rfcomm::new(false, self.dlci >> 1);
                self.state = State::Up;
                let _ = out.push(self.frame(0, UA | PF, None, &[], false));
            }
            SABM if dlci == self.dlci && self.state != State::Start => {
                let _ = out.push(self.frame(dlci, UA | PF, None, &[], false));
                self.opened(out);
            }
            SABM => {
                let _ = out.push(self.frame(dlci, DM | PF, None, &[], false));
            }
            UA if dlci == 0 && self.state == State::Start => {
                self.state = State::Up;
                let _ = out.push(self.negotiation(mux::PN | mux::COMMAND, 0xF0));
            }
            UA if dlci == self.dlci && self.state == State::Up => self.opened(out),
            DISC => {
                let _ = out.push(self.frame(dlci, UA | PF, None, &[], false));
                if dlci == 0 || dlci == self.dlci {
                    self.state = State::Closed;
                }
            }
            DM if dlci == 0 || dlci == self.dlci => self.state = State::Closed,
            UIH if dlci == 0 => self.command(info, out),
            UIH if dlci == self.dlci && self.state == State::Open => {
                if let Some(c) = &mut self.credits {
                    *c += credits as u16;
                }
                if !info.is_empty() {
                    data(info);
                    self.given = self.given.saturating_sub(1);
                    if self.credits.is_some() && self.given <= CREDITS / 2 {
                        let f = self.frame(self.dlci, UIH | PF, Some(CREDITS - self.given), &[], true);
                        let _ = out.push(f);
                        self.given = CREDITS;
                    }
                }
                self.pump(out);
            }
            _ => {}
        }
        match (before, self.state) {
            (a, b) if a == b => None,
            (_, State::Open) => Some(Happened::Open),
            (_, State::Closed) => Some(Happened::Closed),
            _ => None,
        }
    }

    fn opened(&mut self, out: &mut Frames) {
        self.state = State::Open;
        let _ = out.push(self.mux(mux::MSC | mux::COMMAND, &[self.dlci << 2 | 3, MODEM]));
    }

    /// The multiplexer's commands and answers.
    fn command(&mut self, info: &[u8], out: &mut Frames) {
        let &[kind, l, ref rest @ ..] = info else { return };
        let Some(v) = rest.get(..(l >> 1) as usize) else { return };
        let answer = kind & !mux::COMMAND;
        if kind & mux::COMMAND == 0 {
            // The other side agrees to the channel's parameters.
            if kind == mux::PN && self.state == State::Up {
                self.agreed(v, 0xE0);
                let _ = out.push(self.frame(self.dlci, SABM | PF, None, &[], true));
            }
            return;
        }
        match answer {
            mux::PN if v.first() == Some(&self.dlci) => {
                let counts = self.agreed(v, 0xF0);
                let _ = out.push(self.negotiation(mux::PN, if counts { 0xE0 } else { 0 }));
            }
            // A channel the KVM doesn't have.
            mux::PN => {
                let _ = out.push(self.frame(v.first().copied().unwrap_or(0), DM | PF, None, &[], false));
            }
            // Its modem lines, a port's settings (all of them are fine), a line error, a test: said back.
            mux::MSC | mux::RPN | mux::RLS | mux::TEST | mux::FCON | mux::FCOFF => {
                let _ = out.push(self.mux(answer, &v[..v.len().min(32)]));
            }
            _ => {
                let _ = out.push(self.mux(mux::NSC, &[kind]));
            }
        }
    }

    /// Takes the other side's parameters; whether it counts credits.
    fn agreed(&mut self, v: &[u8], flow: u8) -> bool {
        let &[_, f, _, _, a, b, _, credits, ..] = v else { return false };
        self.frame = (u16::from_le_bytes([a, b]) as usize).clamp(16, N1);
        let counts = f & 0xF0 == flow;
        self.credits = counts.then_some((credits & 7) as u16);
        counts
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn carry(from: &mut Frames, to: &mut Rfcomm, got: &mut std::vec::Vec<u8>) -> (Frames, Option<Happened>) {
        let (mut out, mut happened) = (Frames::new(), None);
        for f in from.iter() {
            let h = to.receive(f, &mut out, |d| got.extend_from_slice(d));
            happened = happened.or(h);
        }
        from.clear();
        (out, happened)
    }

    #[test]
    fn frames_as_on_the_air() {
        // The multiplexer's start and its answer, as every trace has them.
        let (r, f) = Rfcomm::connect(1);
        assert_eq!(&f[..], [0x03, 0x3F, 0x01, 0x1C]);
        let a = Rfcomm::accept(1);
        assert_eq!(&a.frame(0, UA | PF, None, &[], false)[..], [0x03, 0x73, 0x01, 0xD7]);
        // Data of the initiator on channel 1.
        assert_eq!(&r.frame(2, UIH, None, b"AT\r", true)[..], [0x0B, 0xEF, 0x07, b'A', b'T', b'\r', 0x9A]);
        assert_eq!(fcs(&[0x0B, 0xEF]), 0x9A);
    }

    #[test]
    fn both_sides_talk() {
        let (mut a, first) = Rfcomm::connect(5);
        let mut b = Rfcomm::accept(5);
        let (mut to_a, mut to_b) = (std::vec::Vec::new(), std::vec::Vec::new());
        let mut wire = Frames::new();
        wire.push(first).unwrap();
        let (mut open_a, mut open_b) = (false, false);
        for _ in 0..10 {
            let (mut back, h) = carry(&mut wire, &mut b, &mut to_b);
            open_b |= h == Some(Happened::Open);
            let (next, h) = carry(&mut back, &mut a, &mut to_a);
            open_a |= h == Some(Happened::Open);
            wire = next;
        }
        assert!(open_a && open_b && wire.is_empty());
        // Far more than the first credits allow, both ways.
        let text: std::vec::Vec<u8> = (0..60_000u32).map(|i| (i * 7 / 3) as u8).collect();
        let (mut sent, mut quiet) = (0, 0);
        let mut back = Frames::new();
        while quiet < 3 {
            if sent < text.len() && a.waiting.is_empty() && wire.is_empty() {
                let n = 400.min(text.len() - sent);
                a.send(&text[sent..sent + n], &mut wire);
                sent += n;
            }
            b.pump(&mut back);
            let (more, _) = carry(&mut wire, &mut b, &mut to_b);
            back.extend(more);
            let (next, _) = carry(&mut back, &mut a, &mut to_a);
            wire = next;
            a.pump(&mut wire);
            quiet = if wire.is_empty() && sent == text.len() { quiet + 1 } else { 0 };
        }
        assert_eq!(to_b, text);
        b.send(b"\r\nOK\r\n", &mut back);
        carry(&mut back, &mut a, &mut to_a);
        assert_eq!(to_a, b"\r\nOK\r\n");
        // The end.
        let mut wire = Frames::new();
        wire.push(a.frame(10, DISC | PF, None, &[], true)).unwrap();
        assert_eq!(carry(&mut wire, &mut b, &mut to_b).1, Some(Happened::Closed));
    }

    #[test]
    fn a_channel_it_does_not_have_and_damage() {
        let mut b = Rfcomm::accept(5);
        let (a, first) = Rfcomm::connect(4);
        let mut out = Frames::new();
        b.receive(&first, &mut out, |_| {});
        out.clear();
        b.receive(&a.negotiation(mux::PN | mux::COMMAND, 0xF0), &mut out, |_| {});
        // Disconnected mode, for channel 4.
        assert_eq!((out[0][0] >> 2, out[0][1]), (8, DM | PF));
        out.clear();
        let mut x = 7u32;
        for len in 0..200 {
            let mut f = [0u8; 200];
            for v in &mut f[..len] {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                *v = (x >> 16) as u8;
            }
            b.receive(&f[..len], &mut out, |_| {});
            out.clear();
        }
    }
}
