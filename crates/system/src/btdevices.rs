//! Aparelhos Bluetooth pareados: nome, conectado ou não, bateria, e conectar/desconectar os de
//! som. Chamadas demoradas: use fora da interface (e só com o painel aberto).
//!
//! O Windows só deixa um programa ligar e desligar a conexão de aparelhos de som (fones e
//! caixas); mouse, teclado e controle se conectam sozinhos quando são usados. Parear um aparelho
//! novo continua na tela do Windows.

use std::time::{Duration, Instant};

use windows::Devices::Enumeration::{DeviceInformation, DeviceInformationKind};
use windows::Foundation::IReference;
use windows::Win32::Media::Audio::{DEVICE_STATE, DEVICE_STATE_ACTIVE, DEVICE_STATE_UNPLUGGED, IDeviceTopology, IMMDeviceEnumerator, IPart, MMDeviceEnumerator, eAll};
use windows::Win32::Media::KernelStreaming::IKsControl;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows_core::{GUID, HSTRING, Interface};

#[derive(Clone, Debug, PartialEq)]
pub struct BtDevice {
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    /// Fone ou caixa de som: dá para conectar e desconectar por aqui.
    pub audio: bool,
    container: GUID,
}

impl BtDevice {
    /// Aparelho inventado, para as demonstrações.
    pub fn sample(name: &str, connected: bool, battery: Option<u8>, audio: bool) -> Self {
        Self { name: name.into(), connected, battery, audio, container: GUID::zeroed() }
    }
}

/// Pareados, por Bluetooth clássico e de baixa energia.
const PAIRED: &str = "(System.Devices.Aep.ProtocolId:=\"{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}\" OR System.Devices.Aep.ProtocolId:=\"{bb7bb05e-5972-42b5-94fc-76eaa7084d49}\") AND System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#True";
const P_CONNECTED: &str = "System.Devices.Aep.IsConnected";
const P_CONTAINER: &str = "System.Devices.Aep.ContainerId";

/// Os aparelhos pareados; os conectados primeiro.
pub fn list() -> Vec<BtDevice> {
    let mut v = read().unwrap_or_else(|e| {
        log::info!("bluetooth: a lista de aparelhos não veio ({e})");
        Vec::new()
    });
    v.sort_by(|a, b| b.connected.cmp(&a.connected).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v
}

fn read() -> windows_core::Result<Vec<BtDevice>> {
    let props = windows_collections::IIterable::<HSTRING>::from(vec![HSTRING::from(P_CONNECTED), HSTRING::from(P_CONTAINER)]);
    let op = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(&HSTRING::from(PAIRED), &props, DeviceInformationKind::AssociationEndpoint)?;
    let found = crate::radios::wait(op)?;
    let audio = audio_containers();
    let mut out: Vec<BtDevice> = Vec::new();
    for i in 0..found.Size()? {
        let Ok(d) = found.GetAt(i) else { continue };
        let name = d.Name().map(|n| n.to_string_lossy()).unwrap_or_default();
        if name.trim().is_empty() {
            continue;
        }
        let p = d.Properties()?;
        let connected = p.Lookup(&HSTRING::from(P_CONNECTED)).ok().and_then(|v| v.cast::<IReference<bool>>().ok()?.Value().ok()).unwrap_or(false);
        let container = p.Lookup(&HSTRING::from(P_CONTAINER)).ok().and_then(|v| v.cast::<IReference<GUID>>().ok()?.Value().ok()).unwrap_or(GUID::zeroed());
        // Fone moderno aparece duas vezes (clássico e baixa energia): um só por aparelho.
        let same = |o: &&mut BtDevice| (container != GUID::zeroed() && o.container == container) || o.name == name;
        if let Some(o) = out.iter_mut().find(same) {
            o.connected |= connected;
            continue;
        }
        let battery = if connected && container != GUID::zeroed() { crate::device::battery_of_container(container) } else { None };
        out.push(BtDevice { name, connected, battery, audio: audio.contains(&container), container });
    }
    Ok(out)
}

const ANY_STATE: DEVICE_STATE = DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0);

/// Chama `f` para cada ponta de som (ligada ou não) com o aparelho físico dela.
fn each_endpoint(mut f: impl FnMut(&IMMDeviceEnumerator, &windows::Win32::Media::Audio::IMMDevice, GUID)) {
    unsafe {
        let Ok(en) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return };
        let Ok(col) = en.EnumAudioEndpoints(eAll, ANY_STATE) else { return };
        for i in 0..col.GetCount().unwrap_or(0) {
            let Ok(dev) = col.Item(i) else { continue };
            if let Some(c) = crate::device::container_of(&dev) {
                f(&en, &dev, c);
            }
        }
    }
}

fn audio_containers() -> Vec<GUID> {
    let mut v = Vec::new();
    each_endpoint(|_, _, c| v.push(c));
    v
}

/// O pedido do driver de som do Bluetooth: 0 = conectar, 1 = desconectar (`KSPROPSETID_BtAudio`).
#[repr(C)]
struct KsProperty {
    set: GUID,
    id: u32,
    flags: u32,
}

const BT_AUDIO: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
const KS_TYPE_GET: u32 = 1;

fn ask(en: &IMMDeviceEnumerator, dev: &windows::Win32::Media::Audio::IMMDevice, on: bool) -> windows_core::Result<()> {
    unsafe {
        let topology: IDeviceTopology = dev.Activate(CLSCTX_ALL, None)?;
        let part: IPart = topology.GetConnector(0)?.GetConnectedTo()?.cast()?;
        let id = part.GetTopologyObject()?.GetDeviceId()?;
        let filter = en.GetDevice(windows_core::PCWSTR(id.0));
        CoTaskMemFree(Some(id.0 as *const _));
        let control: IKsControl = filter?.Activate(CLSCTX_ALL, None)?;
        let p = KsProperty { set: BT_AUDIO, id: if on { 0 } else { 1 }, flags: KS_TYPE_GET };
        let mut got = 0u32;
        control.KsProperty(&p as *const _ as *const _, size_of::<KsProperty>() as u32, std::ptr::null_mut(), 0, &mut got)
    }
}

/// Conecta ou desconecta um aparelho de som e espera o Windows confirmar (até 10 s).
pub fn set_connected(d: &BtDevice, on: bool) -> bool {
    if !d.audio || d.container == GUID::zeroed() {
        return false;
    }
    let mut asked = false;
    each_endpoint(|en, dev, c| {
        if c == d.container {
            asked |= ask(en, dev, on).is_ok();
        }
    });
    if !asked {
        return false;
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(500));
        if list().iter().any(|x| x.container == d.container && x.connected == on) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Só lê a lista (não conecta nem desconecta nada).
    #[test]
    #[ignore = "depende do Bluetooth do PC"]
    fn lists_real_devices() {
        let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
        let v = list();
        println!("{} pareados; {} conectados; {} de som; {} com bateria", v.len(), v.iter().filter(|d| d.connected).count(), v.iter().filter(|d| d.audio).count(), v.iter().filter(|d| d.battery.is_some()).count());
    }
}
