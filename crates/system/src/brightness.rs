//! Brilho: tela do notebook (pela configuração de energia do Windows) e monitores externos (DDC/CI).

use windows::Win32::Devices::Display::{
    DestroyPhysicalMonitors, GetMonitorBrightness, GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR,
    PHYSICAL_MONITOR, SetMonitorBrightness,
};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::Power::{
    GetSystemPowerStatus, PowerGetActiveScheme, PowerSetActiveScheme, PowerWriteACValueIndex, PowerWriteDCValueIndex,
    SYSTEM_POWER_STATUS,
};
use windows_core::GUID;

const VIDEO_SUBGROUP: GUID = GUID::from_u128(0x7516b95f_f776_4464_8c53_06167f40cc99);
const VIDEO_BRIGHTNESS: GUID = GUID::from_u128(0xaded5e82_b909_4619_9949_f5d71dac0bcb);

/// Muda o brilho da tela interna (0–100) no plano de energia ativo, como o Windows faz.
pub fn set_internal(percent: u32) -> bool {
    let v = percent.min(100);
    unsafe {
        let mut scheme: *mut GUID = std::ptr::null_mut();
        if PowerGetActiveScheme(None, &mut scheme).0 != 0 || scheme.is_null() {
            return false;
        }
        let mut ps = SYSTEM_POWER_STATUS::default();
        let on_battery = GetSystemPowerStatus(&mut ps).is_ok() && ps.ACLineStatus == 0;
        let r = if on_battery {
            PowerWriteDCValueIndex(None, scheme, Some(&VIDEO_SUBGROUP), Some(&VIDEO_BRIGHTNESS), v)
        } else {
            PowerWriteACValueIndex(None, scheme, Some(&VIDEO_SUBGROUP), Some(&VIDEO_BRIGHTNESS), v).0
        };
        let ok = r == 0 && PowerSetActiveScheme(None, Some(scheme)).0 == 0;
        let _ = LocalFree(Some(HLOCAL(scheme as *mut _)));
        ok
    }
}

fn physical(hmon: HMONITOR) -> Vec<PHYSICAL_MONITOR> {
    unsafe {
        let mut n = 0u32;
        if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut n).is_err() || n == 0 {
            return Vec::new();
        }
        let mut v = vec![PHYSICAL_MONITOR::default(); n as usize];
        if GetPhysicalMonitorsFromHMONITOR(hmon, &mut v).is_err() {
            return Vec::new();
        }
        v
    }
}

/// Brilho de um monitor externo (0–100), se ele aceitar DDC/CI. Demora: use fora da interface.
pub fn ddc_get(hmon: HMONITOR) -> Option<u32> {
    let mons = physical(hmon);
    let mut out = None;
    unsafe {
        for m in &mons {
            let (mut lo, mut cur, mut hi) = (0u32, 0u32, 0u32);
            if GetMonitorBrightness(m.hPhysicalMonitor, &mut lo, &mut cur, &mut hi) != 0 && hi > lo {
                out = Some((cur.saturating_sub(lo)) * 100 / (hi - lo));
                break;
            }
        }
        if !mons.is_empty() {
            let _ = DestroyPhysicalMonitors(&mons);
        }
    }
    out
}

/// Muda o brilho de um monitor externo (0–100) por DDC/CI.
pub fn ddc_set(hmon: HMONITOR, percent: u32) -> bool {
    let mons = physical(hmon);
    let mut ok = false;
    unsafe {
        for m in &mons {
            let (mut lo, mut cur, mut hi) = (0u32, 0u32, 0u32);
            if GetMonitorBrightness(m.hPhysicalMonitor, &mut lo, &mut cur, &mut hi) != 0 && hi > lo {
                ok |= SetMonitorBrightness(m.hPhysicalMonitor, lo + (hi - lo) * percent.min(100) / 100) != 0;
            }
        }
        if !mons.is_empty() {
            let _ = DestroyPhysicalMonitors(&mons);
        }
    }
    ok
}
