//! Rede: tipo de conexão, nome (Wi-Fi) e força do sinal. Atualiza quando o Windows avisa.

use std::sync::{Arc, Mutex};

use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation, NetworkStatusChangedEventHandler};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::WM_APP_NETWORK;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NetKind {
    #[default]
    None,
    Wifi,
    Ethernet,
    Cellular,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetState {
    pub kind: NetKind,
    /// Nome da rede Wi-Fi (ou do perfil).
    pub name: String,
    /// Sinal de 0 a 5 (Wi-Fi e celular).
    pub bars: u8,
    /// Tem internet de verdade (não só rede local).
    pub internet: bool,
}

pub struct NetworkWatcher {
    state: Arc<Mutex<NetState>>,
    hwnd: isize,
    token: Option<i64>,
}

fn read() -> NetState {
    let Ok(p) = NetworkInformation::GetInternetConnectionProfile() else { return NetState::default() };
    let internet = p.GetNetworkConnectivityLevel().is_ok_and(|l| l == NetworkConnectivityLevel::InternetAccess);
    let bars = p.GetSignalBars().and_then(|r| r.Value()).unwrap_or(0);
    let name = p.ProfileName().map(|s| s.to_string_lossy()).unwrap_or_default();
    if p.IsWlanConnectionProfile().unwrap_or(false) {
        let ssid = p
            .WlanConnectionProfileDetails()
            .and_then(|d| d.GetConnectedSsid())
            .map(|s| s.to_string_lossy())
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or(name);
        return NetState { kind: NetKind::Wifi, name: ssid, bars, internet };
    }
    if p.IsWwanConnectionProfile().unwrap_or(false) {
        return NetState { kind: NetKind::Cellular, name, bars, internet };
    }
    NetState { kind: NetKind::Ethernet, name, bars: 5, internet }
}

fn refresh_into(state: &Arc<Mutex<NetState>>, hwnd: isize) {
    let state = state.clone();
    std::thread::spawn(move || {
        let s = read();
        let changed = {
            let mut cur = state.lock().unwrap();
            let changed = *cur != s;
            *cur = s;
            changed
        };
        if changed {
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_NETWORK, WPARAM(0), LPARAM(0));
            }
        }
    });
}

impl NetworkWatcher {
    pub fn start(hwnd: HWND) -> Self {
        let state = Arc::new(Mutex::new(NetState::default()));
        let h = hwnd.0 as isize;
        let st = state.clone();
        let token = NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(move |_| {
            refresh_into(&st, h);
            Ok(())
        }))
        .ok();
        refresh_into(&state, h);
        Self { state, hwnd: h, token }
    }

    pub fn state(&self) -> NetState {
        self.state.lock().unwrap().clone()
    }

    /// Relê (o sinal do Wi-Fi muda sem o Windows avisar).
    pub fn refresh(&self) {
        refresh_into(&self.state, self.hwnd);
    }
}

impl Drop for NetworkWatcher {
    fn drop(&mut self) {
        if let Some(t) = self.token.take() {
            let _ = NetworkInformation::RemoveNetworkStatusChanged(t);
        }
    }
}
