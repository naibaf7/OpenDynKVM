//! Power source, its advertised current, the front ports' VBUS switches (software.md §4.7) and the standby plan
//! (§4.12).
//!
//! - **0.12.0:** the PWR port's VBUS and CC on the ADC, and PWR_ST (high = the PWR port feeds the board).
//! - **0.21.0:** the +5V rail on the ADC, the middle mux's ST (low = its IN2, the right side: PC2 / PC4) and which
//!   ports have VBUS. Which port feeds the KVM is inferred from those, the preference given to the three muxes
//!   ([`apply_preference`]) and the middle ports' sink gates (scratch/4USB.md §3.5).

use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

use defmt::info;
use embassy_futures::select::{Either, Either4, select, select4};
use embassy_rp::adc::{Adc, Async, Channel};
use embassy_rp::gpio::{Flex, Input, Level};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::mutex::Mutex;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Ticker, Timer};
use kvm_core::engine::PowerInfo;
use kvm_core::standby::PowerPlan;
use kvm_proto::ctrl::{Advertised, MiddleState, PORTS, Pc, Port, PowerSource};

use crate::kvm;
use crate::uartlog::uart_log;

const PERIOD: Duration = Duration::from_millis(200);
/// A port that faulted stays off this long before it is tried again.
const FAULT_BACKOFF: Duration = Duration::from_millis(1000);
/// VBUS off time for a deliberate power cycle (passthrough switch, re-detect).
const CYCLE_OFF: Duration = Duration::from_millis(1000);
/// A data-line replug: long enough for Hub-0 to see the device leave (a connect takes its 100 ms debounce). A port
/// without a router (Aux 1) has no way to take its data lines away: it is replugged with VBUS off for [`CYCLE_OFF`].
const REPLUG_OFF: Duration = Duration::from_millis(250);

/// Self-test findings, filled in during the first second after boot.
/// Bit k: port k's power switch faulted when first switched on, or its FAULT line was low while it was off (`Port`
/// index).
pub static PORT_SELFTEST: AtomicU8 = AtomicU8::new(0);
/// PWR-port readings: 0 not yet judged, 1 plausible, 2 implausible.
pub static POWER_SELFTEST: AtomicU8 = AtomicU8::new(0);
/// FAULT must stay high this long after the first switch-on (TPS2553 deglitch ≈ 7.5 ms, plus inrush).
const FIRST_ON_WATCH: Duration = Duration::from_millis(100);
/// Front ports are switched on one at a time, this far apart, so their inrush currents never add up on the +5V bulk
/// (a PC port's 5 V sagged when all of them came on together).
const STAGGER: Duration = Duration::from_millis(15);
static SWITCH_ON: Mutex<CriticalSectionRawMutex, ()> = Mutex::new(());

/// Switches front port `index` on, after the one before it has had [`STAGGER`] to charge.
async fn switch_on(index: usize) {
    let _turn = SWITCH_ON.lock().await;
    kvm::with_board(|b| b.ports[index].power(true));
    Timer::after(STAGGER).await;
}

/// Whether each front port may have VBUS under the standby plan; [`port_power`] follows it.
static PORT_ALLOWED: [AtomicBool; PORTS] = [const { AtomicBool::new(true) }; PORTS];
static PLAN_CHANGED: [Signal<CriticalSectionRawMutex, ()>; PORTS] = [const { Signal::new() }; PORTS];
/// Hub-0 is held in reset for deep standby: the hub task's recovery must not let it go.
pub static HUB0_HELD: AtomicBool = AtomicBool::new(false);

/// Carries out the engine's power plan (`Output::Power`): front-port VBUS through the port tasks, Hub-0's reset here.
/// The LEDs follow the engine's `led_inputs` by themselves.
pub fn apply(plan: PowerPlan) {
    for (i, allowed) in plan.ports.into_iter().enumerate() {
        PORT_ALLOWED[i].store(allowed, Ordering::Relaxed);
        PLAN_CHANGED[i].signal(());
    }
    HUB0_HELD.store(!plan.hub0, Ordering::Relaxed);
    kvm::with_board(|b| b.hub0_rst.set_level(Level::from(plan.hub0)));
    info!("power plan: {}", plan);
    uart_log!("power: {:?}, front ports {:?}, Hub-0 {}", plan.mode, plan.ports, if plan.hub0 { "on" } else { "off" });
}

/// Whether the PWR port's readings make sense together. A USB-C source pulls CC to at most 2.04 V through our
/// 5.1 kΩ Rd (Rp 10 kΩ to 5 V: 1.69 V); much more means 5 V on CC (bent contact, bad cable) or a missing Rd.
fn power_plausible(pwr_st: bool, vbus_mv: u16, cc_mv: u16) -> bool {
    let vbus_ok = if pwr_st { (4400..=5600).contains(&vbus_mv) } else { vbus_mv < 4800 };
    vbus_ok && cc_mv <= 2300
}

fn mv(raw: u16) -> u32 {
    raw as u32 * 3300 / 4095
}

/// What tells the board's supply apart, per board.
pub enum Sense {
    /// 0.12.0: the PWR port's CC lines (through 10 kOhm) and PWR_ST.
    Legacy { cc1: Channel<'static>, cc2: Channel<'static>, pwr_st: Input<'static> },
    /// 0.21.0: the middle mux's ST (open drain, 10 kOhm up): low while it takes IN2 (5V_R).
    Rear4 { st_m: Input<'static> },
}

pub struct Inputs {
    pub adc: Adc<'static, Async>,
    /// VSNS: the PWR port's VBUS (0.12.0) or the +5V rail (0.21.0), × 47/147.
    pub vsns: Channel<'static>,
    /// The die's temperature sensor (for the diagnostics).
    pub temp: Channel<'static>,
    pub sense: Sense,
}

/// 0.21.0: the port that feeds the KVM, as far as can be told. The middle mux takes the side ST names; that side's
/// half mux takes its PC1 / PC2 input while it has VBUS (it is the priority input, and has no gate), else the middle
/// port if that has VBUS and its gate lets it; a preference (`prefer`) on that half mux comes first where its input
/// can feed.
fn source_rear4(right: bool, prefer: Option<Pc>, hub_vbus: [bool; 2], middle_feeds: [bool; 2]) -> PowerSource {
    let (hub, mid, k) = if right { (Pc::Pc2, Pc::Pc4, 1) } else { (Pc::Pc1, Pc::Pc3, 0) };
    let (hub_ok, mid_ok) = (hub_vbus[k], middle_feeds[k]);
    let pick = match prefer {
        Some(p) if p == mid && mid_ok => Some(mid),
        Some(p) if p == hub && hub_ok => Some(hub),
        _ if hub_ok => Some(hub),
        _ if mid_ok => Some(mid),
        _ => None,
    };
    pick.map_or(PowerSource::Unknown, PowerSource::pc)
}

/// Gives the power muxes the config's preference (0.21.0; nothing elsewhere).
pub fn apply_preference(prefer: Option<Pc>) {
    kvm::with_board(|b| b.prefer(prefer));
    info!("power preference: {}", prefer);
}

/// The temperature sensor's reading in tenths of a °C: 0.706 V at 27 °C, falling 1.721 mV/°C (datasheet §12.4.6).
fn temp_dc(raw: u16) -> i16 {
    let tenth_mv = raw as i32 * 33_000 / 4095;
    (270 - (tenth_mv - 7_060) * 1_000 / 1_721) as i16
}

#[embassy_executor::task]
pub async fn monitor(mut i: Inputs) -> ! {
    let mut ticker = Ticker::every(PERIOD);
    let mut readings = 0u8;
    let mut preference = None;
    loop {
        ticker.next().await;
        // VSNS = VBUS (or +5V) × 47k / (100k + 47k).
        let vsns = i.adc.read(&mut i.vsns).await.map_or(0, |r| mv(r) * 147 / 47) as u16;
        if let Ok(raw) = i.adc.read(&mut i.temp).await {
            crate::diag::TEMP_DC.store(temp_dc(raw), Ordering::Relaxed);
        }
        readings = readings.saturating_add(1);
        match &mut i.sense {
            Sense::Legacy { cc1, cc2, pwr_st } => {
                let cc1 = i.adc.read(cc1).await.map_or(0, mv) as u16;
                let cc2 = i.adc.read(cc2).await.map_or(0, mv) as u16;
                crate::diag::PWR_CC_MV.store(cc1.max(cc2), Ordering::Relaxed);
                let source = if pwr_st.is_high() && vsns > 4000 { PowerSource::PwrPort } else { PowerSource::PcBus };
                let adv = if vsns > 4000 { Advertised::from_cc_mv(cc1.max(cc2)) } else { Advertised::None };
                kvm::with(|e| e.set_power(PowerInfo { source, adv_pwr: adv, rail_mv: vsns }));
                // Judge the fifth reading (1 s in): the power path and the PWR adapter have settled by then.
                if readings == 5 {
                    let ok = power_plausible(pwr_st.is_high(), vsns, cc1.max(cc2));
                    POWER_SELFTEST.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
                }
            }
            Sense::Rear4 { st_m } => {
                let right = st_m.is_low();
                let prefer = kvm::with(|e| e.config().power_prefer);
                if readings == 1 || prefer != preference {
                    preference = prefer;
                    apply_preference(prefer);
                }
                let fed = |s: u8| s == MiddleState::Pc as u8 || s == MiddleState::Charger as u8;
                let middle_feeds = [0, 1].map(|k| fed(crate::middle::STATE[k].load(Ordering::Relaxed)));
                let source = kvm::with(|e| {
                    let hub_vbus = [Pc::Pc1, Pc::Pc2].map(|pc| e.pc_info(pc).is_some_and(|p| p.vbus_mv >= 4000));
                    let source = source_rear4(right, prefer, hub_vbus, middle_feeds);
                    e.set_power(PowerInfo { source, adv_pwr: Advertised::None, rail_mv: vsns });
                    source
                });
                if readings == 5 {
                    // The rail behind the muxes, whatever feeds it.
                    let ok = (4400..=5600).contains(&vsns);
                    POWER_SELFTEST.store(if ok { 1 } else { 2 }, Ordering::Relaxed);
                    uart_log!("power: +5V {} mV from {:?}", vsns, source);
                }
            }
        }
    }
}

/// Watches one port's TPS2553 FAULT (active low; an input) and runs power cycles the engine asks for.
#[embassy_executor::task(pool_size = 4)] // one per front port (`PORTS`)
pub async fn port_power(port: Port, mut fault: Flex<'static>) -> ! {
    let index = port.index();
    // Self-test: FAULT is released while the switch is off, and stays released through the first switch-on.
    Timer::after_millis(1).await;
    let mut bad = fault.is_low();
    switch_on(index).await;
    if !bad {
        bad = matches!(select(fault.wait_for_low(), Timer::after(FIRST_ON_WATCH)).await, Either::First(()));
    }
    if bad {
        PORT_SELFTEST.fetch_or(1 << index, Ordering::Relaxed);
        kvm::with(|e| e.port_fault(port));
        kvm::with_board(|b| b.ports[index].power(false));
        Timer::after(FAULT_BACKOFF).await;
        switch_on(index).await;
        Timer::after_millis(20).await;
    }
    loop {
        let allowed = || PORT_ALLOWED[index].load(Ordering::Relaxed);
        if !allowed() {
            // Standby: off until the plan allows the port again; the device detaches and is probed anew after.
            kvm::with_board(|b| b.ports[index].power(false));
            while !allowed() {
                PLAN_CHANGED[index].wait().await;
            }
        } else {
            match select4(
                fault.wait_for_low(),
                kvm::POWER_CYCLE[index].wait(),
                PLAN_CHANGED[index].wait(),
                kvm::REPLUG[index].wait(),
            )
            .await
            {
                Either4::First(()) => {
                    kvm::with(|e| e.port_fault(port));
                    kvm::with_board(|b| b.ports[index].power(false));
                    Timer::after(FAULT_BACKOFF).await;
                }
                Either4::Second(()) => {
                    kvm::with_board(|b| b.ports[index].power(false));
                    Timer::after(CYCLE_OFF).await;
                }
                Either4::Third(()) => continue,
                Either4::Fourth(()) if port.has_router() => {
                    // VBUS stays on; the router goes off and back to Hub-0, unless the engine routed the port
                    // elsewhere meanwhile.
                    let generation = kvm::ROUTE_GEN[index].load(Ordering::Relaxed);
                    kvm::with_board(|b| b.ports[index].route(kvm_core::Route::Off));
                    Timer::after(REPLUG_OFF).await;
                    if kvm::ROUTE_GEN[index].load(Ordering::Relaxed) == generation {
                        kvm::with_board(|b| b.ports[index].route(kvm_core::Route::Kvm));
                    }
                    continue;
                }
                Either4::Fourth(()) => {
                    // Aux 1: unplugged by its power instead, long enough for the port's capacitor to drain through the
                    // device (a short dip is no power-off, `kvm::Output::Reprobe`).
                    kvm::with_board(|b| b.ports[index].power(false));
                    Timer::after(CYCLE_OFF).await;
                }
            }
            if !allowed() {
                continue;
            }
        }
        switch_on(index).await;
        // Let FAULT settle after inrush before watching it again.
        Timer::after_millis(20).await;
    }
}
