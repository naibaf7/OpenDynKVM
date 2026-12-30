//! OpenDynKVM firmware for the AT32F405s: the USB devices the PCs see (software.md §5).
//!
//! One image serves both chips; the PC13 strap says which PCs this one faces: PC1 (behind its hub, on OTGHS1) and
//! PC3 (the middle rear port, on OTGFS1) on #1, PC2 and PC4 on #2. The middle port is a USB host instead when a LINK
//! box is plugged in there ([`port`]).
#![no_std]
#![no_main]

mod adc;
mod board;
mod clocks;
mod link;
mod otg;
mod port;
mod service;
mod time;
mod usb;

use core::sync::atomic::{AtomicU16, Ordering};

use defmt::{info, unwrap, warn};
use embassy_executor::Spawner;
use embassy_futures::select::{Either, select};
use embassy_time::{Duration, Instant, Ticker, Timer};
use embassy_usb_driver::{Direction, Endpoint as _, EndpointAddress, EndpointIn as _, EndpointOut as _};
use embassy_usb_synopsys_otg as synopsys;
use kvm_audio::mic::{Feed, MAX_BYTES};
use kvm_proto::descset::{AUDIO_EP, AUDIO_MPS, MIC_EP, MIC_MPS};
use kvm_proto::link::LinkMsg;
use kvm_proto::link::msg::{Dev, PortRole, PortStatus, Status, UsbSpeed, UsbState};
use kvm_usbdev::UsbCore;
use kvm_usbdev::device::OUT_BUFFER;
use static_cell::StaticCell;
use {defmt_rtt as _, panic_probe as _};

pub const FW_VERSION: u32 = {
    let (major, minor, patch) = kvm_proto::FIRMWARE_VERSION;
    kvm_proto::version_u32(major, minor, patch)
};

/// Marks the version in the image, where the RP2354B's build script finds it when it embeds this firmware: it
/// reflashes an AT32F405 whose `Hello` reports another version (software.md §4.9).
#[repr(C)]
struct FwId {
    magic: [u8; 8],
    version: u32,
}

#[used]
static FW_ID: FwId = FwId { magic: *b"KVMAT32\x01", version: FW_VERSION };

const _: () = assert!(MAX_BYTES == MIC_MPS as usize);

type Core = UsbCore<'static, otg::Driver>;

#[embassy_executor::task(pool_size = 2)]
async fn usb_task(core: &'static mut Core, dev: Dev) -> ! {
    let mut host = usb::Host::new(dev);
    core.run(&mut host).await
}

#[embassy_executor::task(pool_size = 12)]
async fn ep_in(mut ep: synopsys::Endpoint<'static, synopsys::In>, dev: Dev, index: usize) -> ! {
    loop {
        let r = usb::dev(dev).in_queues[index].receive().await;
        // A disabled endpoint (not configured yet) drops the report.
        let _ = ep.write(&r).await;
    }
}

#[embassy_executor::task(pool_size = 12)]
async fn ep_out(mut ep: synopsys::Endpoint<'static, synopsys::Out>, dev: Dev, index: usize) -> ! {
    let mut buf = [0u8; 64];
    loop {
        ep.wait_enabled().await;
        if let Ok(n) = ep.read(&mut buf).await {
            link::send(&LinkMsg::Report { dev, ep: index as u8 + 1, data: &buf[..n] }).await;
        }
    }
}

/// EP3 OUT: the sound card's stream, a packet every millisecond while the PC plays, straight on to the RP2354B;
/// or a mirrored device's reports while the sound card is off.
///
/// An isochronous endpoint takes packets in odd or in even (micro)frames only. At full speed the next packet comes in the
/// next frame, of the other kind. At high speed it comes 8 microframes on, of the same kind; which one that is only
/// trying tells, so while no packet comes the other is tried.
#[embassy_executor::task(pool_size = 2)]
async fn sound(mut ep: synopsys::Endpoint<'static, synopsys::Out>, dev: Dev) -> ! {
    const EP: usize = AUDIO_EP as usize;
    let addr = EndpointAddress::from_parts(EP, Direction::Out);
    let port = usb::port(dev);
    let mut buf = [0u8; AUDIO_MPS as usize];
    loop {
        ep.wait_enabled().await;
        if !port.is_isochronous(addr) {
            if let Ok(n) = ep.read(&mut buf).await {
                link::send(&LinkMsg::Report { dev, ep: AUDIO_EP, data: &buf[..n.min(64)] }).await;
            }
            continue;
        }
        match select(ep.read(&mut buf), Timer::after_millis(4)).await {
            Either::First(Ok(n)) => {
                if !port.is_high_speed() {
                    port.set_iso_out_odd(EP, port.frame_number() & 1 == 0);
                }
                // Whole frames only (a PC sends nothing else).
                link::send_audio(dev, &buf[..n & !3]);
            }
            Either::First(Err(_)) => {}
            Either::Second(()) => {
                if port.is_high_speed() {
                    port.set_iso_out_odd(EP, !port.iso_out_odd(EP));
                }
            }
        }
    }
}

/// EP5 IN: the microphone, a packet every millisecond while the PC records; or a mirrored device's reports
/// while the microphone is off. Odd and even (micro)frames as in [`sound`]: here the packet waits, and goes out as soon
/// as its kind is right.
#[embassy_executor::task(pool_size = 2)]
async fn microphone(mut ep: synopsys::Endpoint<'static, synopsys::In>, dev: Dev) -> ! {
    const EP: usize = MIC_EP as usize;
    let addr = EndpointAddress::from_parts(EP, Direction::In);
    let port = usb::port(dev);
    let reports = &usb::dev(dev).in_queues[EP - 1];
    loop {
        if !port.is_isochronous(addr) {
            if let Either::First(r) = select(reports.receive(), usb::MIC_ON[dev as usize].wait()).await {
                // A disabled endpoint (not configured yet) drops the report.
                let _ = ep.write(&r).await;
            }
            continue;
        }
        ep.wait_enabled().await;
        let mut feed = Feed::new();
        let mut odd = false;
        let mut buf = [0u8; MAX_BYTES];
        let mut n = feed.packet(&link::MIC[dev as usize], &mut buf);
        while port.is_isochronous(addr) {
            // Waits until the packet before has gone.
            match select(ep.write(&buf[..n]), Timer::after_millis(4)).await {
                Either::First(Ok(())) => {
                    if !port.is_high_speed() {
                        odd = port.frame_number() & 1 == 0;
                    }
                    port.set_iso_in_odd(EP, odd);
                    n = feed.packet(&link::MIC[dev as usize], &mut buf);
                }
                // Switched off.
                Either::First(Err(_)) => break,
                Either::Second(()) => {
                    odd = !odd;
                    port.set_iso_in_odd(EP, odd);
                }
            }
        }
    }
}

/// Without the PC's 5 V this long, the PC hub goes into reset; a short dip during a reboot doesn't count.
const HUB_HOLD_AFTER: Duration = Duration::from_secs(1);

/// The lowest of the PC's 5 V since the last status (mV), from [`vbus_sampler`]; `u16::MAX`: no sample yet.
static VBUS_MIN: AtomicU16 = AtomicU16::new(u16::MAX);

/// Samples the PC's 5 V every millisecond for the lowest between two statuses (one conversion, about 10 µs): dips the
/// 100 ms reading misses, such as a device's inrush, for the RP2354B's judgement of the supply (software.md §4.7).
#[embassy_executor::task]
async fn vbus_sampler() -> ! {
    let mut ticker = Ticker::every(Duration::from_millis(1));
    loop {
        ticker.next().await;
        if let Some(v) = adc::read_mv(adc::CH_VDET) {
            VBUS_MIN.fetch_min(v.saturating_mul(2), Ordering::Relaxed);
        }
    }
}

/// Status and port status to the RP2354B every 100 ms and whenever something changes. Also holds the PC hub in reset
/// while the PC gives no 5 V (`board::hold_hub`), and lets it go as soon as the 5 V is back.
#[embassy_executor::task]
async fn status_task() -> ! {
    let mut ticker = Ticker::every(Duration::from_millis(100));
    let mut vbus_gone_at: Option<Instant> = None;
    let mut hub_held = false;
    loop {
        select(ticker.next(), usb::STATUS_DIRTY.wait()).await;
        let port = adc::read_port();
        // Only a measured absence holds the hub: an ADC that doesn't convert must not cut the PC off.
        vbus_gone_at = if port.no_vbus() { Some(vbus_gone_at.unwrap_or_else(Instant::now)) } else { None };
        let hold = vbus_gone_at.is_some_and(|t| t.elapsed() >= HUB_HOLD_AFTER);
        if hold != hub_held {
            hub_held = hold;
            board::hold_hub(hold);
            info!("PC hub {}", if hold { "held in reset: no 5 V from the PC" } else { "released" });
        }
        let hs = usb::dev(Dev::Hs);
        // No VBUS from the PC means unpowered, whatever the core last saw.
        let usb_state = if port.no_vbus() { UsbState::Unpowered } else { usb::usb_state(Dev::Hs) };
        let speed = match usb_state {
            UsbState::Default | UsbState::Addressed | UsbState::Configured | UsbState::Suspended => {
                if otg::Port::Hs.is_high_speed() { UsbSpeed::High } else { UsbSpeed::Full }
            }
            _ => UsbSpeed::Unknown,
        };
        let (vdda_mv, temp_dc) = adc::read_internal();
        let vbus_mv = port.vbus_mv.unwrap_or(0);
        let s = Status {
            usb_state,
            speed,
            vbus_mv,
            cc1_mv: port.cc1_mv,
            cc2_mv: port.cc2_mv,
            frame: if usb::running() { otg::Port::Hs.frame_number() } else { 0 },
            resets: otg::RESETS[otg::Port::Hs as usize].load(Ordering::Relaxed),
            desc_crc: hs.active_crc.load(Ordering::Relaxed),
            wake_enabled: hs.wake_enabled.load(Ordering::Relaxed),
            vdda_mv,
            temp_dc,
            vbus_min_mv: VBUS_MIN.swap(u16::MAX, Ordering::Relaxed).min(vbus_mv),
        };
        let _ = link::try_send(&LinkMsg::Status(s));
        let _ = link::try_send(&LinkMsg::PortStatus(port_status()));
    }
}

/// The middle port, for the RP2354B.
fn port_status() -> PortStatus {
    let (mode, role, attached) = port::status();
    let fs = usb::dev(Dev::Fs);
    let device = role == PortRole::Device;
    PortStatus {
        mode,
        role,
        sink_held: board::sink_held(),
        usb_state: if device { usb::usb_state(Dev::Fs) } else { UsbState::Unpowered },
        resets: otg::RESETS[otg::Port::Fs as usize].load(Ordering::Relaxed),
        frame: if device { otg::Port::Fs.frame_number() } else { 0 },
        desc_crc: fs.active_crc.load(Ordering::Relaxed),
        wake_enabled: device && fs.wake_enabled.load(Ordering::Relaxed),
        attached,
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let cp = unwrap!(cortex_m::Peripherals::take());
    let crystal = clocks::init();
    time::init(cp.SYST);
    let role = board::init();
    adc::init();
    // Any bits that differ between boots: the low byte of the HICK calibration and the ADC noise.
    let seed = (adc::read_mv(adc::CH_CC1).unwrap_or(0) as u8) ^ (cortex_m::peripheral::SYST::get_current() as u8);
    link::init(seed);
    info!("AT32F405 for PC{}, firmware {=u32:#x}", role, FW_VERSION);
    if !crystal {
        // The HS PHY needs the crystal: no USB. The link and the status still run, and Hello says why.
        warn!("12 MHz crystal not running: on the HICK, USB off");
        spawner.spawn(unwrap!(service::run(role)));
        spawner.spawn(unwrap!(status_task()));
        spawner.spawn(unwrap!(vbus_sampler()));
        spawner.spawn(unwrap!(usb::sink()));
        return;
    }
    usb::set_running();

    static EP_OUT_BUF: StaticCell<[[u8; OUT_BUFFER]; 2]> = StaticCell::new();
    static CORES: StaticCell<[Core; 2]> = StaticCell::new();
    let [hs_buf, fs_buf] = EP_OUT_BUF.init([[0; OUT_BUFFER]; 2]);
    let (hs, hs_eps) = unwrap!(UsbCore::new(otg::Driver::new(otg::Port::Hs, hs_buf)).ok());
    let (fs, fs_eps) = unwrap!(UsbCore::new(otg::Driver::new(otg::Port::Fs, fs_buf)).ok());
    let [hs, fs] = CORES.init([hs, fs]);

    for (dev, eps) in [(Dev::Hs, hs_eps), (Dev::Fs, fs_eps)] {
        for (i, ep) in eps.ins.into_iter().enumerate() {
            if i + 1 == MIC_EP as usize {
                spawner.spawn(unwrap!(microphone(ep, dev)));
            } else {
                spawner.spawn(unwrap!(ep_in(ep, dev, i)));
            }
        }
        for (i, ep) in eps.outs.into_iter().enumerate() {
            if i + 1 == AUDIO_EP as usize {
                spawner.spawn(unwrap!(sound(ep, dev)));
            } else {
                spawner.spawn(unwrap!(ep_out(ep, dev, i)));
            }
        }
    }
    spawner.spawn(unwrap!(service::run(role)));
    spawner.spawn(unwrap!(status_task()));
    spawner.spawn(unwrap!(vbus_sampler()));
    spawner.spawn(unwrap!(usb_task(hs, Dev::Hs)));
    spawner.spawn(unwrap!(usb_task(fs, Dev::Fs)));
    spawner.spawn(unwrap!(port::run()));
}
