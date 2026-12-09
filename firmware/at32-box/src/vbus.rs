//! Port A's D+ pull-up only while the PC gives 5 V (USB 2.0 §7.1.5.1). The controller can't sense VBUS on this chip
//! (`otg.rs`: VBUSIG), so the ADC reads it on PA3, the TPS2121's PR1 tap (VBUS_A × 10/32; hardware 0.2.0, 2026-12-09).
//! With the pull-up on and no 5 V, it fed VBUS_A through the USBLC6's D+ diode (about 2.45 V) and drove D+ of a PC
//! that was off. Once the pull-up is off that leak stops too, so a reading under the threshold is a true one.

use embassy_time::{Duration, Ticker};

use crate::{adc, otg};

/// ADC1_IN3: PA3.
const CH_VBUS_A: u8 = 3;
/// VBUS_A = pin × 32/10.
const SCALE_NUM: u32 = 32;
const SCALE_DEN: u32 = 10;
/// 5 V from the PC from 4.0 V up (USB's 4.4 V minimum less the cable), gone under 3.5 V: the leak's 2.45 V and a PC
/// that is off are both clearly under it.
const PRESENT_MV: u32 = 4000;
const GONE_MV: u32 = 3500;
/// Two readings in a row (20 ms apart) change the state, so an ADC glitch doesn't drop a running link.
const SAME_READINGS: u8 = 2;

/// Port A's VBUS in mV; `None` if the ADC didn't convert.
fn read_mv() -> Option<u32> {
    adc::read_mv(CH_VBUS_A).map(|v| v as u32 * SCALE_NUM / SCALE_DEN)
}

/// Whether Port A has 5 V. An ADC that doesn't convert counts as 5 V: a missing reading must not cut the PC off.
fn present(was: bool) -> bool {
    match read_mv() {
        None => true,
        Some(mv) if was => mv >= GONE_MV,
        Some(mv) => mv >= PRESENT_MV,
    }
}

/// Sets the pull-up from the first reading, before the USB device starts (its driver is built: the controller is
/// clocked).
pub fn init() -> bool {
    adc::init();
    let on = present(false);
    otg::soft_connect(otg::Port::Hs, on);
    on
}

/// Follows Port A's VBUS every 20 ms.
#[embassy_executor::task]
pub async fn run(mut on: bool) -> ! {
    let mut ticker = Ticker::every(Duration::from_millis(20));
    let mut count = 0u8;
    loop {
        ticker.next().await;
        if present(on) == on {
            count = 0;
            continue;
        }
        count += 1;
        if count < SAME_READINGS {
            continue;
        }
        count = 0;
        on = !on;
        otg::soft_connect(otg::Port::Hs, on);
        defmt::info!("Port A: {}", if on { "5 V from the PC, D+ pull-up on" } else { "no 5 V, D+ pull-up off" });
    }
}
