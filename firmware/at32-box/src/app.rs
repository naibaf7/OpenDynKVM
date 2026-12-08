//! The box's units on the LINK chain (link-protocol.md §6): 0 = video switch, 1 = the button, 2 = the status LED.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use kvm_proto::ext::msg::{
    AckStatus, HPD_LOW_DEFAULT_MS, HPD_LOW_UNIT_MS, InputMode, Interface, LinkStatus, Msg, NO_INPUT, Retrain, UnitInfo,
    VideoState, status_flags, video_caps,
};
use kvm_proto::ext::App;

use crate::board::{self, Board};
use crate::{edid, video};

pub const UNIT_VIDEO: u8 = 0;
pub const UNIT_BUTTON: u8 = 1;
pub const UNIT_LED: u8 = 2;
pub const INPUTS: u8 = 3;

/// The master's LED colour (`LED_SET`), packed RGB with bit 24 set; 0 = the box shows its input itself.
pub static LED_RGB: AtomicU32 = AtomicU32::new(0);
pub static BRIGHTNESS: AtomicU8 = AtomicU8::new(64);
/// The identify blink runs until this time (ms since boot).
pub static IDENTIFY_UNTIL: AtomicU32 = AtomicU32::new(0);
pub static IDENTIFY: AtomicBool = AtomicBool::new(false);
/// The device on Port B came or went since the master last polled (`STATUS.flags` CHAIN).
pub static CHAIN_CHANGED: AtomicBool = AtomicBool::new(false);
/// A power switch had tripped when the master last polled.
static FAULT_SEEN: AtomicBool = AtomicBool::new(false);

fn fault() -> bool {
    !board::FAULT_A.is_high() || !board::FAULT_B.is_high()
}

/// What the master hasn't seen yet, as `STATUS.flags` bits: while any is set the box sends `NOTIFY` (`MORE` stands
/// for queued events, which the caller adds).
pub fn notify_flags() -> u8 {
    let mut f = 0;
    if video::state(|s| s.changed) {
        f |= status_flags::VIDEO_CHANGED;
    }
    if fault() != FAULT_SEEN.load(Ordering::Relaxed) {
        f |= status_flags::FAULT;
    }
    if CHAIN_CHANGED.load(Ordering::Relaxed) {
        f |= status_flags::CHAIN;
    }
    f
}

pub struct BoxApp {
    units: [UnitInfo; 3],
    board: Board,
}

impl BoxApp {
    pub fn new(board: Board) -> Self {
        let (interface, caps) = match board {
            Board::TypeB => (Interface::TypeB, video_caps::RETRAIN),
            Board::TypeA => (Interface::TypeA, video_caps::RETRAIN | video_caps::EDID_EMULATION),
        };
        Self {
            units: [
                UnitInfo::Video { inputs: INPUTS, outputs: 1, interface, caps },
                UnitInfo::Input { buttons: 1, encoders: 0, axes: 0 },
                UnitInfo::Indicator { leds: 1 },
            ],
            board,
        }
    }

    fn video_state(&self) -> VideoState {
        let (blocks, cut) = match self.board {
            Board::TypeA => critical_section::with(|cs| {
                let c = edid::CACHE.borrow_ref(cs);
                (c.blocks, c.cut)
            }),
            Board::TypeB => (0, false),
        };
        video::state(|s| VideoState {
            unit: UNIT_VIDEO,
            input: s.input,
            monitor: s.monitor,
            edid_blocks: blocks,
            edid_cut: cut,
            inputs_hpd: s.inputs_hpd,
            // not read yet: the monitor's SCDC status and the inputs' SCDC writes (link-protocol.md §9)
            link: LinkStatus::Unknown,
            modes: [InputMode::Unknown; 3],
        })
    }
}

fn reply(m: Msg<'_>, out: &mut [u8]) -> Result<(u8, usize), AckStatus> {
    let n = m.encode(out).map_err(|_| AckStatus::Malformed)?;
    Ok((m.ty(), n))
}

fn ok(out: &mut [u8]) -> Result<(u8, usize), AckStatus> {
    reply(Msg::Ack(AckStatus::Ok), out)
}

impl App for BoxApp {
    fn units(&self) -> &[UnitInfo] {
        &self.units
    }

    fn status_flags(&mut self) -> u8 {
        let mut f = 0;
        if video::state(|s| core::mem::replace(&mut s.changed, false)) {
            f |= status_flags::VIDEO_CHANGED;
        }
        let fault = fault();
        FAULT_SEEN.store(fault, Ordering::Relaxed);
        if fault {
            f |= status_flags::FAULT;
        }
        if CHAIN_CHANGED.swap(false, Ordering::Relaxed) {
            f |= status_flags::CHAIN;
        }
        if IDENTIFY.load(Ordering::Relaxed) {
            f |= status_flags::IDENTIFY;
        }
        f
    }

    fn request(&mut self, req: &Msg<'_>, out: &mut [u8]) -> Result<(u8, usize), AckStatus> {
        let type_a = self.board == Board::TypeA;
        match *req {
            Msg::VideoSelect { unit: UNIT_VIDEO, input, retrain, hpd_low } => {
                if input >= INPUTS && input != NO_INPUT {
                    return Err(AckStatus::Range);
                }
                // Type A pulses every switch whatever the policy: it doesn't know the inputs' modes yet, and a source
                // that never set the monitor up (its SCDC writes went to this box) shows nothing (`Retrain`).
                let retrain = match self.board {
                    Board::TypeA => true,
                    Board::TypeB => retrain != Retrain::Never,
                };
                let hpd_low_ms = if hpd_low == 0 { HPD_LOW_DEFAULT_MS } else { hpd_low as u16 * HPD_LOW_UNIT_MS };
                video::CMD.signal(video::Cmd::Select { input, retrain, hpd_low_ms });
                // the reply already names the new input; the switch itself takes up to 100 ms (the retrain pulse)
                let mut s = self.video_state();
                s.input = input;
                reply(Msg::VideoState(s), out)
            }
            Msg::VideoGet { unit: UNIT_VIDEO } => reply(Msg::VideoState(self.video_state()), out),
            Msg::EdidRead { unit: UNIT_VIDEO, offset, len } if type_a => {
                let (offset, len) = (offset as usize, len as usize);
                if len > 120 || offset + len > edid::MAX_LEN {
                    return Err(AckStatus::Range);
                }
                // the EDID the inputs get (cut where the monitor's is longer than the box serves)
                let mut data = [0u8; 120];
                critical_section::with(|cs| {
                    data[..len].copy_from_slice(&edid::CACHE.borrow_ref(cs).served[offset..offset + len])
                });
                reply(Msg::EdidData { unit: UNIT_VIDEO, offset: offset as u16, data: &data[..len] }, out)
            }
            Msg::EdidWrite { unit: UNIT_VIDEO, offset, data } if type_a => {
                let offset = offset as usize;
                if offset + data.len() > edid::MAX_LEN {
                    return Err(AckStatus::Range);
                }
                // The master writes it in pieces: served as far as it checks after each (`Cache::settle`), so a block
                // written later is served once it is complete. The inputs read it at their next HPD edge.
                let changed = critical_section::with(|cs| {
                    let mut c = edid::CACHE.borrow_ref_mut(cs);
                    c.raw[offset..offset + data.len()].copy_from_slice(data);
                    c.settle()
                });
                if changed {
                    video::state(|s| s.changed = true);
                }
                ok(out)
            }
            Msg::EdidLearn { unit: UNIT_VIDEO } if type_a => {
                video::CMD.signal(video::Cmd::Learn);
                ok(out)
            }
            Msg::EdidRead { unit: UNIT_VIDEO, .. }
            | Msg::EdidWrite { unit: UNIT_VIDEO, .. }
            | Msg::EdidLearn { unit: UNIT_VIDEO } => Err(AckStatus::Unsupported),
            Msg::LedSet { unit: UNIT_LED, first: 0, rgb } if rgb.len() == 3 => {
                LED_RGB.store(1 << 24 | (rgb[0] as u32) << 16 | (rgb[1] as u32) << 8 | rgb[2] as u32, Ordering::Relaxed);
                ok(out)
            }
            Msg::LedSet { unit: UNIT_LED, .. } => Err(AckStatus::Range),
            Msg::LedBrightness { unit: UNIT_LED, level } => {
                BRIGHTNESS.store(level, Ordering::Relaxed);
                ok(out)
            }
            Msg::VideoSelect { .. } | Msg::VideoGet { .. } | Msg::LedBrightness { .. } => Err(AckStatus::NoUnit),
            _ => Err(AckStatus::Unsupported),
        }
    }
}

/// `INFO.kind` per board.
pub fn kind(board: Board) -> u32 {
    match board {
        Board::TypeB => kvm_proto::ext::kind::TYPE_B_BOX,
        Board::TypeA => kvm_proto::ext::kind::TYPE_A_BOX,
    }
}
