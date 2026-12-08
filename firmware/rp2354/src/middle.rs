//! The middle rear ports, PC3 and PC4 (0.21.0 only; scratch/4USB.md §3.2–§3.3): their TUSB320LAI CC controllers on
//! I2C0 and the discovery that `kvm_core::middle` decides. This task does the I/O: it reads each TUSB320's attach
//! state on its interrupt (TC_INT_N, GPIO7, both chips wired-OR) or every [`POLL`], passes the AT32F405s' `PortEvent`s
//! on, and carries out what comes back (`PortMode` over the link, the CC role over I2C, the box chain into the engine).

use core::sync::atomic::{AtomicU8, Ordering};

use defmt::{info, warn};
use embassy_futures::select::{Either3, select3};
use embassy_rp::gpio::Input;
use embassy_rp::i2c::{Async, I2c};
use embassy_rp::peripherals::I2C0;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Instant, Timer};
use kvm_core::middle::{Action, Cc, Port};
use kvm_proto::ctrl::{Advertised, MiddleState, Pc};
use kvm_proto::link::LinkMsg;
use kvm_proto::link::msg::PortEvent;

use crate::uartlog::uart_log;
use crate::{kvm, link};

/// PC3's TUSB320 (ADDR high) and PC4's (ADDR low), 7-bit.
pub const ADDR: [u8; 2] = [0x67, 0x47];
/// The middle ports' PCs, by AT32F405 (`Pc::link`).
pub const PCS: [Pc; 2] = [Pc::Pc3, Pc::Pc4];
/// The attach state is read this often without an interrupt too.
const POLL: Duration = Duration::from_millis(100);

/// TUSB320LAI registers (datasheet §8.6).
mod reg {
    /// 0x00–0x07: the device ID, ASCII.
    pub const ID: u8 = 0x00;
    /// CURRENT_MODE_DETECT in bits 5:4: what a source advertises (00 default, 01 1.5 A, 10 accessory 500 mA, 11 3 A).
    pub const CURRENT: u8 = 0x08;
    /// ATTACHED_STATE in bits 7:6 (00 none, 01 Attached.SRC, 10 Attached.SNK, 11 accessory); INTERRUPT_STATUS bit 4,
    /// cleared by writing 1.
    pub const STATUS: u8 = 0x09;
    pub const INTERRUPT: u8 = 1 << 4;
    /// MODE_SELECT in bits 5:4 (11 DRP, 10 DFP), SOURCE_PREF in bits 2:1 (01 Try.SNK), DISABLE_TERM bit 0.
    pub const CONTROL: u8 = 0x0A;
    pub const DRP_TRY_SNK: u8 = 0b11 << 4 | 0b01 << 1;
    pub const DFP: u8 = 0b10 << 4;
    pub const DISABLE_TERM: u8 = 1;
}

/// The AT32F405s' `PortEvent`s, by AT32 index, from `link::dispatch`.
pub static EVENTS: Channel<CriticalSectionRawMutex, (usize, PortEvent), 8> = Channel::new();
/// The ports' `MiddleState` (as `u8`), for the self-test and the power monitor.
pub static STATE: [AtomicU8; 2] = [const { AtomicU8::new(0) }; 2];

pub type Bus = I2c<'static, I2C0, Async>;

async fn read(i2c: &mut Bus, addr: u8, r: u8, buf: &mut [u8]) -> bool {
    i2c.write_read_async(addr, [r], buf).await.is_ok()
}

async fn write(i2c: &mut Bus, addr: u8, r: u8, v: u8) -> bool {
    i2c.write_async(addr, [r, v]).await.is_ok()
}

/// "TUSB320" in the eight ID registers, in either byte order (the datasheet lists them from 0x07 down).
fn is_tusb320(id: &[u8; 8]) -> bool {
    let mut rev = *id;
    rev.reverse();
    [id, &rev].iter().any(|b| b.windows(7).any(|w| w == b"TUSB320"))
}

/// S2 of the board detection: which TUSB320s answer with their ID. Each one found gets DRP with Try.SNK at once, which
/// shortens the time a laptop could take the KVM for a source (4USB §3.2).
pub async fn probe(i2c: &mut Bus) -> [bool; 2] {
    let mut found = [false; 2];
    for (k, addr) in ADDR.iter().enumerate() {
        let mut id = [0u8; 8];
        found[k] = read(i2c, *addr, reg::ID, &mut id).await && is_tusb320(&id);
        if found[k] {
            write(i2c, *addr, reg::CONTROL, reg::DRP_TRY_SNK).await;
        } else {
            warn!("{}: no TUSB320 at {=u8:#x} (ID {=[u8]:a})", PCS[k].name(), addr, id);
        }
    }
    found
}

/// The attach state, and clears the interrupt. None if the chip didn't answer.
async fn attach(i2c: &mut Bus, addr: u8) -> Option<Cc> {
    let mut b = [0u8; 2];
    if !read(i2c, addr, reg::CURRENT, &mut b).await {
        return None;
    }
    if b[1] & reg::INTERRUPT != 0 {
        write(i2c, addr, reg::STATUS, reg::INTERRUPT).await;
    }
    Some(match b[1] >> 6 {
        1 => Cc::Source,
        2 => Cc::Sink(match (b[0] >> 4) & 3 {
            1 => Advertised::A1_5,
            3 => Advertised::A3_0,
            _ => Advertised::Default,
        }),
        _ => Cc::Open,
    })
}

/// Another source than port `k` can power the KVM: PC1's or PC2's VBUS, or the other middle port feeding it.
fn other_source(k: usize, ports: &[Port; 2], found: [bool; 2]) -> bool {
    let hubs = kvm::with(|e| [Pc::Pc1, Pc::Pc2].iter().any(|pc| e.pc_info(*pc).is_some_and(|i| i.vbus_mv >= 4000)));
    hubs || (found[1 - k] && ports[1 - k].feeds())
}

async fn carry_out(i2c: &mut Bus, k: usize, actions: kvm_core::middle::Actions) {
    let pc = PCS[k];
    for a in actions {
        match a {
            Action::Mode { mode, sink_hold } => {
                if !link::send_control(k, &LinkMsg::PortMode { mode, sink_hold }) {
                    warn!("{}: PortMode not sent (queue full)", pc.name());
                }
            }
            Action::DrpTrySnk => {
                write(i2c, ADDR[k], reg::CONTROL, reg::DRP_TRY_SNK).await;
            }
            Action::SwapToSource => {
                // The datasheet's mode change: terminations off, DFP, terminations on. The box sees a detach, then Rp.
                write(i2c, ADDR[k], reg::CONTROL, reg::DFP | reg::DISABLE_TERM).await;
                Timer::after_millis(5).await;
                write(i2c, ADDR[k], reg::CONTROL, reg::DFP).await;
                uart_log!("{}: a powered box: the KVM takes the source's role", pc.name());
            }
            Action::BoxAttached => {
                info!("{}: LINK box", pc.name());
                kvm::with(|e| e.box_attached(pc));
            }
            Action::BoxDetached => kvm::with(|e| e.box_detached(pc)),
        }
    }
}

/// Runs both middle ports (those whose TUSB320 answered at boot).
#[embassy_executor::task]
pub async fn run(mut i2c: Bus, mut int: Input<'static>, found: [bool; 2]) -> ! {
    let mut ports = [Port::new(); 2];
    for k in 0..2 {
        if !found[k] {
            // Its CC controller didn't answer at boot: the port stays off, and says so (`selftest::MIDDLE3` / `4`).
            let off = kvm_core::engine::Middle { state: MiddleState::Unavailable, ..kvm_core::engine::Middle::NONE };
            kvm::with(|e| e.set_middle(PCS[k], off));
            STATE[k].store(MiddleState::Unavailable as u8, Ordering::Relaxed);
        }
        if found[k] {
            let other = other_source(k, &ports, found);
            let a = ports[k].start(other);
            carry_out(&mut i2c, k, a).await;
        }
    }
    loop {
        let event = match select3(int.wait_for_low(), EVENTS.receive(), Timer::after(POLL)).await {
            Either3::Second(e) => Some(e),
            _ => None,
        };
        let now = Instant::now().as_millis() as u32;
        if let Some((k, e)) = event
            && found[k]
        {
            let other = other_source(k, &ports, found);
            let a = ports[k].event(now, e, other);
            carry_out(&mut i2c, k, a).await;
        }
        for k in (0..2).filter(|k| found[*k]) {
            let other = other_source(k, &ports, found);
            let a = match attach(&mut i2c, ADDR[k]).await {
                Some(cc) => ports[k].cc(now, cc, other),
                None => ports[k].tick(now, other),
            };
            carry_out(&mut i2c, k, a).await;
            let a = ports[k].tick(now, other);
            carry_out(&mut i2c, k, a).await;
            let view = ports[k].view();
            STATE[k].store(view.state as u8, Ordering::Relaxed);
            kvm::with(|e| e.set_middle(PCS[k], view));
        }
        // An interrupt line held low (a chip that didn't take the clear) mustn't spin this loop.
        Timer::after_millis(2).await;
    }
}
