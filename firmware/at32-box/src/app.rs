//! The box's units on the LINK bus (link-protocol.md §6): 0 = video switch, 1 = the button, 2 = the status LED.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use kvm_proto::ext::msg::{
    AckStatus, Interface, Msg, NO_INPUT, UnitInfo, VideoState, select_flags, status_flags, video_caps,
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
        let edid = critical_section::with(|cs| edid::CACHE.borrow_ref(cs).valid);
        video::state(|s| VideoState {
            unit: UNIT_VIDEO,
            input: s.input,
            monitor: s.monitor,
            edid: self.board == Board::TypeA && edid,
            inputs_hpd: s.inputs_hpd,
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
        if !board::FAULT_A.is_high() || !board::FAULT_B.is_high() {
            f |= status_flags::FAULT;
        }
        if IDENTIFY.load(Ordering::Relaxed) {
            f |= status_flags::IDENTIFY;
        }
        f
    }

    fn request(&mut self, req: &Msg<'_>, out: &mut [u8]) -> Result<(u8, usize), AckStatus> {
        let type_a = self.board == Board::TypeA;
        match *req {
            Msg::VideoSelect { unit: UNIT_VIDEO, input, flags } => {
                if input >= INPUTS && input != NO_INPUT {
                    return Err(AckStatus::Range);
                }
                video::CMD.signal(video::Cmd::Select { input, retrain: flags & select_flags::RETRAIN != 0 });
                // the reply already names the new input; the switch itself takes up to 100 ms (the retrain pulse)
                let mut s = self.video_state();
                s.input = input;
                reply(Msg::VideoState(s), out)
            }
            Msg::VideoGet { unit: UNIT_VIDEO } => reply(Msg::VideoState(self.video_state()), out),
            Msg::EdidRead { unit: UNIT_VIDEO, offset, len } if type_a => {
                let (offset, len) = (offset as usize, len as usize);
                if len > 120 || offset + len > edid::LEN {
                    return Err(AckStatus::Range);
                }
                let mut data = [0u8; 120];
                critical_section::with(|cs| data[..len].copy_from_slice(&edid::CACHE.borrow_ref(cs).data[offset..offset + len]));
                reply(Msg::EdidData { unit: UNIT_VIDEO, offset: offset as u16, data: &data[..len] }, out)
            }
            Msg::EdidWrite { unit: UNIT_VIDEO, offset, data } if type_a => {
                let offset = offset as usize;
                if offset + data.len() > edid::LEN {
                    return Err(AckStatus::Range);
                }
                critical_section::with(|cs| {
                    let mut c = edid::CACHE.borrow_ref_mut(cs);
                    c.data[offset..offset + data.len()].copy_from_slice(data);
                    // valid once the base block checks; the master writes it in pieces
                    c.valid = edid::block_ok(&c.data[..128], true);
                });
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
