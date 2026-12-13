//! Monitor de internet: o Windows avisa quando a conexão cai ou volta (sem tráfego e sem
//! verificar de tempos em tempos). Ligado só se a pessoa quiser.

use std::sync::atomic::{AtomicIsize, Ordering};

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::NetworkManagement::IpHelper::{CancelMibChangeNotify2, GetNetworkConnectivityHint, NotifyNetworkConnectivityHintChange};
use windows::Win32::Networking::WinSock::NL_NETWORK_CONNECTIVITY_HINT;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Para o app: `wparam` = nível (1 sem rede, 2 só rede local, 3 internet, 4 internet limitada),
/// `lparam` = 1 se a conexão é tarifada (dados móveis).
pub const WM_APP_NET: u32 = WM_APP + 63;

static TARGET: AtomicIsize = AtomicIsize::new(0);
static HANDLE_: AtomicIsize = AtomicIsize::new(0);

/// O estado de agora: (nível, tarifada).
pub fn status() -> (i32, bool) {
    let mut h = NL_NETWORK_CONNECTIVITY_HINT::default();
    unsafe {
        if GetNetworkConnectivityHint(&mut h).is_err() {
            return (0, false);
        }
    }
    (h.ConnectivityLevel.0, h.ConnectivityCost.0 >= 2)
}

pub fn describe(level: i32) -> &'static str {
    match level {
        3 => "Conectado à internet",
        4 => "Internet limitada (talvez precise entrar na página do Wi-Fi)",
        2 => "Só rede local, sem internet",
        1 => "Sem rede",
        _ => "Conexão desconhecida",
    }
}

unsafe extern "system" fn changed(_ctx: *const core::ffi::c_void, hint: NL_NETWORK_CONNECTIVITY_HINT) {
    unsafe {
        let _ = PostMessageW(
            Some(HWND(TARGET.load(Ordering::Relaxed) as *mut _)),
            WM_APP_NET,
            WPARAM(hint.ConnectivityLevel.0 as usize),
            LPARAM((hint.ConnectivityCost.0 >= 2) as isize),
        );
    }
}

pub fn start(target: HWND) {
    if HANDLE_.load(Ordering::Relaxed) != 0 {
        return;
    }
    TARGET.store(target.0 as isize, Ordering::Relaxed);
    let mut h = HANDLE::default();
    unsafe {
        if NotifyNetworkConnectivityHintChange(Some(changed), None, 0, &mut h).is_ok() {
            HANDLE_.store(h.0 as isize, Ordering::Relaxed);
            log::info!("monitor de internet ligado");
        }
    }
}

pub fn stop() {
    let h = HANDLE_.swap(0, Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let _ = CancelMibChangeNotify2(HANDLE(h as *mut _));
        }
    }
}
