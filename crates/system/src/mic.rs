//! Microfone: ligar e desligar o mudo do microfone padrão do Windows.
//!
//! Muda os dois "padrões" de gravação (o geral e o de comunicação), para que jogos,
//! Discord e chamadas fiquem todos mudos de uma vez.

use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{ERole, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, eCapture, eCommunications, eConsole};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};

fn defaults() -> windows_core::Result<Vec<(String, IMMDevice)>> {
    let en: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
    let mut out: Vec<(String, IMMDevice)> = Vec::new();
    for role in [eConsole, eCommunications] as [ERole; 2] {
        if let Ok(d) = unsafe { en.GetDefaultAudioEndpoint(eCapture, role) } {
            let id = unsafe { d.GetId().ok().and_then(|p| p.to_string().ok()).unwrap_or_default() };
            if !out.iter().any(|(i, _)| *i == id) {
                out.push((id, d));
            }
        }
    }
    Ok(out)
}

/// O microfone padrão está mudo? `None` = não há microfone.
pub fn is_muted() -> Option<bool> {
    let devs = defaults().ok()?;
    let (_, d) = devs.first()?;
    let ep: IAudioEndpointVolume = unsafe { d.Activate(CLSCTX_ALL, None).ok()? };
    unsafe { ep.GetMute().ok().map(|b| b.as_bool()) }
}

/// Volume (0 a 1) e mudo do microfone padrão. `None` = não há microfone.
pub fn level() -> Option<(f32, bool)> {
    let devs = defaults().ok()?;
    let (_, d) = devs.first()?;
    let ep: IAudioEndpointVolume = unsafe { d.Activate(CLSCTX_ALL, None).ok()? };
    unsafe { Some((ep.GetMasterVolumeLevelScalar().ok()?, ep.GetMute().ok()?.as_bool())) }
}

/// Muda o volume do microfone padrão (o geral e o de comunicação).
pub fn set_level(v: f32) {
    for (_, d) in defaults().unwrap_or_default() {
        if let Ok(ep) = unsafe { d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) } {
            let _ = unsafe { ep.SetMasterVolumeLevelScalar(v.clamp(0.0, 1.0), std::ptr::null()) };
        }
    }
}

/// Inverte o mudo. Devolve (agora mudo?, nome do microfone).
pub fn toggle() -> Option<(bool, String)> {
    let devs = defaults().ok()?;
    let (_, first) = devs.first()?;
    let ep: IAudioEndpointVolume = unsafe { first.Activate(CLSCTX_ALL, None).ok()? };
    let mute = !unsafe { ep.GetMute().ok()?.as_bool() };
    for (_, d) in &devs {
        if let Ok(ep) = unsafe { d.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) } {
            let _ = unsafe { ep.SetMute(mute, std::ptr::null()) };
        }
    }
    let name = crate::device::full_name(first).map(|f| crate::device::short_name(&f)).unwrap_or_else(|| "Microfone".into());
    Some((mute, name))
}
