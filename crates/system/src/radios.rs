//! Wi-Fi e Bluetooth ligados/desligados (Windows.Devices.Radios). Chamadas demoradas: use fora da interface.

use std::time::Duration;

use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Foundation::{AsyncStatus, IAsyncOperation};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Radios {
    /// None = este PC não tem esse rádio.
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
}

pub(crate) fn wait<T: windows_core::RuntimeType + 'static>(op: IAsyncOperation<T>) -> windows_core::Result<T> {
    let start = std::time::Instant::now();
    while op.Status()? == AsyncStatus::Started {
        if start.elapsed() > Duration::from_secs(5) {
            let _ = op.Cancel();
            return Err(windows_core::Error::new(windows_core::HRESULT(0x800705B4u32 as i32), "tempo esgotado"));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    op.GetResults()
}

fn all() -> Vec<Radio> {
    let _ = Radio::RequestAccessAsync().map(wait);
    match Radio::GetRadiosAsync().and_then(wait) {
        Ok(v) => (0..v.Size().unwrap_or(0)).filter_map(|i| v.GetAt(i).ok()).collect(),
        Err(_) => Vec::new(),
    }
}

/// Estado atual (bloqueia até ~1 s).
pub fn query() -> Radios {
    let mut r = Radios::default();
    for radio in all() {
        let on = radio.State().is_ok_and(|s| s == RadioState::On);
        match radio.Kind() {
            Ok(RadioKind::WiFi) => r.wifi = Some(r.wifi.unwrap_or(false) || on),
            Ok(RadioKind::Bluetooth) => r.bluetooth = Some(r.bluetooth.unwrap_or(false) || on),
            _ => {}
        }
    }
    r
}

/// Resultado de ligar ou desligar o Bluetooth.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// A privacidade do Windows ("Permitir que os apps controlem rádios") não deixa.
    Denied,
    Failed,
}

/// Liga/desliga o Bluetooth e diz se o Windows deixou. Espera o rádio mudar de fato (até 3 s).
pub fn set_bluetooth(on: bool) -> Outcome {
    let want = if on { RadioState::On } else { RadioState::Off };
    let radios: Vec<Radio> = all().into_iter().filter(|r| r.Kind().is_ok_and(|k| k == RadioKind::Bluetooth)).collect();
    if radios.is_empty() {
        return Outcome::Failed;
    }
    let mut out = Outcome::Failed;
    for radio in &radios {
        match radio.SetStateAsync(want).and_then(wait) {
            Ok(RadioAccessStatus::Allowed) => out = Outcome::Done,
            Ok(RadioAccessStatus::DeniedByUser) | Ok(RadioAccessStatus::DeniedBySystem) => {
                if out != Outcome::Done {
                    out = Outcome::Denied;
                }
            }
            _ => {}
        }
    }
    if out == Outcome::Done {
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_secs(3) && radios.iter().any(|r| r.State().is_ok_and(|s| s != want)) {
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    out
}

/// Liga/desliga o Wi-Fi (`wifi = true`) ou o Bluetooth.
pub fn set(wifi: bool, on: bool) -> bool {
    let want = if wifi { RadioKind::WiFi } else { RadioKind::Bluetooth };
    let mut ok = false;
    for radio in all() {
        if radio.Kind().is_ok_and(|k| k == want) {
            let st = if on { RadioState::On } else { RadioState::Off };
            ok |= radio.SetStateAsync(st).and_then(wait).is_ok();
        }
    }
    ok
}
