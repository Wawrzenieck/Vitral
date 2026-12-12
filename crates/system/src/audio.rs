//! Saídas de som (escolher onde o som sai) e volume de cada programa (como o mixer do Windows).
//!
//! - Lista e volume por programa: APIs públicas do Core Audio (IAudioSessionManager2).
//! - Trocar a saída padrão: o Windows não tem API pública para isso. Usamos a interface
//!   interna `IPolicyConfig`, a mesma que o painel de Som do Windows usa e que programas
//!   conhecidos (EarTrumpet, SoundSwitch) usam há anos. Se uma versão do Windows mudar a
//!   interface, a troca só falha (devolve `false`) — nada trava.

use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::{
    AudioSessionStateExpired, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, EDataFlow, eCapture, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows_core::{Interface, PWSTR};

/// Uma saída de som (alto-falantes, fone, monitor...).
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub id: String,
    pub name: String,
    /// Nome completo como o Windows mostra ("Alto-falantes (Realtek)").
    pub full: String,
    pub default: bool,
}

/// Volume de um programa (todas as sessões de som do mesmo executável juntas).
#[derive(Clone, Debug, PartialEq)]
pub struct AppVolume {
    /// Caminho do executável em minúsculas, ou "" para os sons do sistema.
    pub key: String,
    /// Caminho do executável (para nome e ícone).
    pub exe: String,
    pub volume: f32,
    pub muted: bool,
    /// Está tocando agora (sessão ativa).
    pub active: bool,
}

fn enumerator() -> Option<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok() }
}

fn device_id(dev: &IMMDevice) -> Option<String> {
    unsafe {
        let p = dev.GetId().ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// Saídas de som ligadas agora, com a padrão marcada.
pub fn outputs() -> Vec<Output> {
    endpoints(eRender)
}

/// Entradas de som (microfones) ligadas agora, com a padrão marcada.
pub fn inputs() -> Vec<Output> {
    endpoints(eCapture)
}

fn endpoints(flow: EDataFlow) -> Vec<Output> {
    let Some(en) = enumerator() else { return Vec::new() };
    let mut v = Vec::new();
    unsafe {
        let def = en.GetDefaultAudioEndpoint(flow, eMultimedia).ok().and_then(|d| device_id(&d));
        let Ok(col) = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) else { return v };
        let n = col.GetCount().unwrap_or(0);
        for i in 0..n {
            let Ok(dev) = col.Item(i) else { continue };
            let Some(id) = device_id(&dev) else { continue };
            let full = crate::device::full_name(&dev).unwrap_or_else(|| if flow == eCapture { "Microfone".into() } else { "Saída de som".into() });
            let name = crate::device::short_name(&full);
            v.push(Output { default: def.as_deref() == Some(id.as_str()), id, name, full });
        }
    }
    v
}

#[allow(non_snake_case, dead_code)]
mod policy {
    use std::ffi::c_void;
    use windows::Win32::Media::Audio::ERole;
    use windows_core::{HRESULT, PCWSTR};

    #[windows_core::interface("f8679f50-850a-41cf-9c72-430f290290c8")]
    pub unsafe trait IPolicyConfig: windows_core::IUnknown {
        fn GetMixFormat(&self, id: PCWSTR, fmt: *mut *mut c_void) -> HRESULT;
        fn GetDeviceFormat(&self, id: PCWSTR, default: i32, fmt: *mut *mut c_void) -> HRESULT;
        fn ResetDeviceFormat(&self, id: PCWSTR) -> HRESULT;
        fn SetDeviceFormat(&self, id: PCWSTR, a: *mut c_void, b: *mut c_void) -> HRESULT;
        fn GetProcessingPeriod(&self, id: PCWSTR, default: i32, a: *mut i64, b: *mut i64) -> HRESULT;
        fn SetProcessingPeriod(&self, id: PCWSTR, a: *mut i64) -> HRESULT;
        fn GetShareMode(&self, id: PCWSTR, m: *mut c_void) -> HRESULT;
        fn SetShareMode(&self, id: PCWSTR, m: *mut c_void) -> HRESULT;
        fn GetPropertyValue(&self, id: PCWSTR, fx: i32, key: *const c_void, v: *mut c_void) -> HRESULT;
        fn SetPropertyValue(&self, id: PCWSTR, fx: i32, key: *const c_void, v: *mut c_void) -> HRESULT;
        fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
        fn SetEndpointVisibility(&self, id: PCWSTR, visible: i32) -> HRESULT;
    }

    use windows::Win32::Foundation::S_OK;
    use windows::Win32::Media::Audio::{eCommunications, eConsole, eMultimedia};
    use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
    use windows_core::GUID;

    const CLSID_POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

    /// Faz desta a saída padrão (para tudo: músicas, vídeos, chamadas).
    pub fn set_default_impl(id: &str) -> bool {
        let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let pc: IPolicyConfig = match CoCreateInstance(&CLSID_POLICY_CONFIG, None, CLSCTX_ALL) {
                Ok(p) => p,
                Err(e) => {
                    log::warn!("som: não deu para trocar a saída ({e})");
                    return false;
                }
            };
            let mut ok = true;
            for role in [eConsole, eMultimedia, eCommunications] {
                ok &= pc.SetDefaultEndpoint(PCWSTR(wide.as_ptr()), role) == S_OK;
            }
            ok
        }
    }
}

/// Faz desta a saída (ou entrada) padrão, para tudo: músicas, vídeos, chamadas.
pub fn set_default(id: &str) -> bool {
    policy::set_default_impl(id)
}

fn exe_of(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Chama `f` para cada sessão de som da saída padrão: (chave do programa, exe, volume, ativa).
fn each_session(mut f: impl FnMut(&str, &str, &ISimpleAudioVolume, bool)) {
    let Some(en) = enumerator() else { return };
    unsafe {
        let Ok(dev) = en.GetDefaultAudioEndpoint(eRender, eMultimedia) else { return };
        let Ok(mgr) = dev.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else { return };
        let Ok(list) = mgr.GetSessionEnumerator() else { return };
        let n = list.GetCount().unwrap_or(0);
        for i in 0..n {
            let Ok(ctl) = list.GetSession(i) else { continue };
            let state = ctl.GetState().unwrap_or(AudioSessionStateExpired);
            if state == AudioSessionStateExpired {
                continue;
            }
            let Ok(c2) = ctl.cast::<IAudioSessionControl2>() else { continue };
            let Ok(vol) = ctl.cast::<ISimpleAudioVolume>() else { continue };
            let system = c2.IsSystemSoundsSession() == S_OK;
            let (key, exe) = if system {
                (String::new(), String::new())
            } else {
                let pid = c2.GetProcessId().unwrap_or(0);
                match exe_of(pid) {
                    Some(e) => (e.to_lowercase(), e),
                    None => continue,
                }
            };
            f(&key, &exe, &vol, state.0 == 1);
        }
    }
}

/// Programas com som na saída padrão (como o mixer do Windows), sons do sistema por último.
pub fn app_volumes() -> Vec<AppVolume> {
    let mut v: Vec<AppVolume> = Vec::new();
    each_session(|key, exe, vol, active| unsafe {
        let volume = vol.GetMasterVolume().unwrap_or(1.0);
        let muted = vol.GetMute().map(|m| m.as_bool()).unwrap_or(false);
        match v.iter_mut().find(|a| a.key == key) {
            Some(a) => {
                a.active |= active;
                // Várias sessões do mesmo programa: mostra a mais alta.
                if volume > a.volume {
                    a.volume = volume;
                }
                a.muted &= muted;
            }
            None => v.push(AppVolume { key: key.to_string(), exe: exe.to_string(), volume, muted, active }),
        }
    });
    v.sort_by_key(|a| (a.key.is_empty(), !a.active));
    v
}

/// Muda o volume (0..1) e/ou o mudo de um programa (todas as sessões dele).
pub fn set_app(key: &str, volume: Option<f32>, mute: Option<bool>) {
    each_session(|k, _, vol, _| unsafe {
        if k == key {
            if let Some(x) = volume {
                let _ = vol.SetMasterVolume(x.clamp(0.0, 1.0), std::ptr::null());
                if x > 0.0 {
                    let _ = vol.SetMute(false, std::ptr::null());
                }
            }
            if let Some(m) = mute {
                let _ = vol.SetMute(m, std::ptr::null());
            }
        }
    });
}
