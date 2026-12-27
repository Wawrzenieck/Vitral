//! Nome e bateria do dispositivo de som padrão (fones Bluetooth informam a bateria ao Windows).

use windows::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo,
    SetupDiGetClassDevsW, SetupDiGetDevicePropertyW,
};
use windows::Win32::Devices::Properties::{DEVPKEY_Device_ContainerId, DEVPROPTYPE};
use windows::Win32::Foundation::{DEVPROPKEY, PROPERTYKEY};
use windows::Win32::Media::Audio::IMMDevice;
use windows::Win32::System::Com::STGM_READ;
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToGUID, PropVariantToStringAlloc};
use windows::Win32::System::Com::CoTaskMemFree;
use windows_core::{GUID, PCWSTR};

/// Nome amigável do dispositivo ("Fones de ouvido (Marca X)").
const PKEY_FRIENDLY_NAME: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
/// Contêiner do aparelho físico (liga o dispositivo de som ao aparelho Bluetooth).
const PKEY_CONTAINER_ID: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c), pid: 2 };
/// Nível da bateria informado pelo Bluetooth (0–100).
const DEVPKEY_BATTERY: DEVPROPKEY =
    DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };

#[derive(Clone, Debug)]
pub struct DeviceInfo {
    pub name: String,
    pub battery: Option<u8>,
    /// É um fone ou caixa sem fio (tem bateria ou "Bluetooth"/"Hands-Free" no nome).
    pub wireless: bool,
}

/// Nome completo do dispositivo como o Windows mostra.
pub fn full_name(dev: &IMMDevice) -> Option<String> {
    unsafe {
        let store = dev.OpenPropertyStore(STGM_READ).ok()?;
        let mut pv = store.GetValue(&PKEY_FRIENDLY_NAME).ok()?;
        let name = PropVariantToStringAlloc(&pv).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        });
        let _ = PropVariantClear(&mut pv);
        name
    }
}

pub fn describe(dev: &IMMDevice) -> Option<DeviceInfo> {
    unsafe {
        let store = dev.OpenPropertyStore(STGM_READ).ok()?;
        let mut pv = store.GetValue(&PKEY_FRIENDLY_NAME).ok()?;
        let name = PropVariantToStringAlloc(&pv).ok().map(|p| {
            let s = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as *const _));
            s
        });
        let _ = PropVariantClear(&mut pv);
        let name = name?;
        let battery = store.GetValue(&PKEY_CONTAINER_ID).ok().and_then(|mut pv| {
            let g = PropVariantToGUID(&pv).ok();
            let _ = PropVariantClear(&mut pv);
            g.and_then(battery_of_container)
        });
        let low = name.to_lowercase();
        let wireless = battery.is_some() || low.contains("bluetooth") || low.contains("hands-free") || low.contains("airpods");
        Some(DeviceInfo { name: short_name(&name), battery, wireless })
    }
}

/// O aparelho físico a que esta ponta de som pertence.
pub(crate) fn container_of(dev: &IMMDevice) -> Option<GUID> {
    unsafe {
        let store = dev.OpenPropertyStore(STGM_READ).ok()?;
        let mut pv = store.GetValue(&PKEY_CONTAINER_ID).ok()?;
        let g = PropVariantToGUID(&pv).ok();
        let _ = PropVariantClear(&mut pv);
        g.filter(|g| *g != GUID::zeroed())
    }
}

/// "Fones de ouvido (WH-1000XM4 Stereo)" → "WH-1000XM4".
pub fn short_name(full: &str) -> String {
    let inner = match (full.find('('), full.rfind(')')) {
        (Some(a), Some(b)) if b > a + 1 => &full[a + 1..b],
        _ => full,
    };
    let mut s = inner.trim().to_string();
    for suffix in [" Stereo", " Hands-Free AG Audio", " Hands-Free", " Audio"] {
        if let Some(x) = s.strip_suffix(suffix) {
            s = x.trim().to_string();
        }
    }
    if s.is_empty() { full.to_string() } else { s }
}

/// Procura, entre os aparelhos presentes, um do mesmo contêiner que informe bateria.
pub(crate) fn battery_of_container(container: GUID) -> Option<u8> {
    unsafe {
        let set = SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_ALLCLASSES | DIGCF_PRESENT).ok()?;
        let mut found = None;
        let mut i = 0;
        loop {
            let mut data = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, i, &mut data).is_err() {
                break;
            }
            i += 1;
            let mut ty = DEVPROPTYPE::default();
            let mut buf = [0u8; 16];
            if SetupDiGetDevicePropertyW(set, &data, &DEVPKEY_Device_ContainerId, &mut ty, Some(&mut buf), None, 0).is_err() {
                continue;
            }
            if guid_from_bytes(&buf) != container {
                continue;
            }
            let mut b = [0u8; 1];
            if SetupDiGetDevicePropertyW(set, &data, &DEVPKEY_BATTERY, &mut ty, Some(&mut b), None, 0).is_ok() && b[0] <= 100 {
                found = Some(b[0]);
                break;
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
        found
    }
}

/// Aparelhos presentes que informam bateria ao Windows (fones, mouses, teclados, controles
/// Bluetooth): (nome, nível 0–100), um por aparelho físico.
pub fn batteries() -> Vec<(String, u8)> {
    use windows::Win32::Devices::Properties::{DEVPKEY_Device_FriendlyName, DEVPKEY_NAME};
    let mut out: Vec<(GUID, String, u8)> = Vec::new();
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_ALLCLASSES | DIGCF_PRESENT) else { return Vec::new() };
        let mut i = 0;
        loop {
            let mut data = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, i, &mut data).is_err() {
                break;
            }
            i += 1;
            let mut ty = DEVPROPTYPE::default();
            let mut b = [0u8; 1];
            if SetupDiGetDevicePropertyW(set, &data, &DEVPKEY_BATTERY, &mut ty, Some(&mut b), None, 0).is_err() || b[0] > 100 {
                continue;
            }
            let mut buf = [0u8; 16];
            let container = if SetupDiGetDevicePropertyW(set, &data, &DEVPKEY_Device_ContainerId, &mut ty, Some(&mut buf), None, 0).is_ok() {
                guid_from_bytes(&buf)
            } else {
                GUID::zeroed()
            };
            if container != GUID::zeroed() && out.iter().any(|(c, _, _)| *c == container) {
                continue;
            }
            let mut name = None;
            for key in [&DEVPKEY_Device_FriendlyName, &DEVPKEY_NAME] {
                let mut s = [0u8; 512];
                if SetupDiGetDevicePropertyW(set, &data, key, &mut ty, Some(&mut s), None, 0).is_ok() {
                    let w: Vec<u16> = s.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&c| c != 0).collect();
                    let t = String::from_utf16_lossy(&w);
                    if !t.trim().is_empty() {
                        name = Some(short_name(t.trim()));
                        break;
                    }
                }
            }
            if let Some(name) = name {
                out.push((container, name, b[0]));
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out.into_iter().map(|(_, n, b)| (n, b)).collect()
}

/// GUID guardado na memória (Data1/2/3 little-endian + 8 bytes).
fn guid_from_bytes(b: &[u8; 16]) -> GUID {
    GUID {
        data1: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        data2: u16::from_le_bytes([b[4], b[5]]),
        data3: u16::from_le_bytes([b[6], b[7]]),
        data4: [b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_names() {
        assert_eq!(short_name("Fones de ouvido (WH-1000XM4 Stereo)"), "WH-1000XM4");
        assert_eq!(short_name("Alto-falantes (Realtek(R) Audio)"), "Realtek(R)");
        assert_eq!(short_name("Headset"), "Headset");
    }
}
