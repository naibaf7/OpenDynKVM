//! What the ESP32-S31 knows of itself (`crate::diag`): why it last reset. It can't count its own clocks as the RP2354B
//! does.

use esp_hal::rtc_cntl::SocResetReason as R;
use esp_hal::system::Cpu;
use kvm_core::diag::Clocks;
use kvm_proto::ctrl::diag::ResetCause;

pub fn reset_cause() -> ResetCause {
    match esp_hal::rtc_cntl::reset_reason(Cpu::ProCpu) {
        Some(R::ChipPowerOn) => ResetCause::PowerOn,
        Some(R::SysBrownOut) => ResetCause::BrownOut,
        Some(R::CorePwrGlitch) => ResetCause::Glitch,
        Some(
            R::CoreMwdt0
            | R::CoreMwdt1
            | R::CoreRwdt
            | R::CpuMwdt
            | R::CpuRwdt
            | R::SysRwdt
            | R::SysSuperWdt
            | R::CpuLockup,
        ) => ResetCause::Watchdog,
        Some(R::CoreUsbJtag | R::CoreUsbUart | R::CpuJtag) => ResetCause::Debugger,
        _ => ResetCause::Software,
    }
}

pub async fn clocks() -> Option<Clocks> {
    None
}
