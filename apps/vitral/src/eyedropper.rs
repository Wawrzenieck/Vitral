//! Conta-gotas: o próximo clique em qualquer lugar da tela vira uma cor copiada.
//! Liga um gancho de mouse só até o clique (ou 30 s, ou botão direito para cancelar) e some.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Para o app: `lparam` = cor 0xRRGGBB, ou -1 se cancelou.
pub const WM_APP_EYEDROPPER: u32 = WM_APP + 61;

static THREAD: AtomicU32 = AtomicU32::new(0);
static TARGET: AtomicIsize = AtomicIsize::new(0);
/// Já pegou a cor: falta só engolir o soltar do botão.
static DONE: AtomicBool = AtomicBool::new(false);

pub fn start(target: HWND) {
    if THREAD.load(Ordering::Relaxed) != 0 {
        return;
    }
    TARGET.store(target.0 as isize, Ordering::Relaxed);
    DONE.store(false, Ordering::Relaxed);
    let _ = std::thread::Builder::new().name("conta-gotas".into()).stack_size(64 * 1024).spawn(|| unsafe {
        THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
        let inst = GetModuleHandleW(None).ok();
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(proc), inst.map(|h| h.into()), 0);
        // Desiste sozinho depois de 30 s.
        let timer = SetTimer(None, 0, 30_000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.message == WM_TIMER {
                send(-1);
                break;
            }
            let _ = DispatchMessageW(&msg);
        }
        let _ = KillTimer(None, timer);
        if let Ok(h) = hook {
            let _ = UnhookWindowsHookEx(h);
        }
        THREAD.store(0, Ordering::Relaxed);
    });
}

fn send(v: isize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(TARGET.load(Ordering::Relaxed) as *mut _)), WM_APP_EYEDROPPER, WPARAM(0), LPARAM(v));
    }
}

fn finish() {
    unsafe {
        let _ = PostThreadMessageW(THREAD.load(Ordering::Relaxed), WM_QUIT, WPARAM(0), LPARAM(0));
    }
}

unsafe extern "system" fn proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
            match wp.0 as u32 {
                WM_LBUTTONDOWN => {
                    let dc = GetDC(None);
                    let c = GetPixel(dc, m.pt.x, m.pt.y).0; // 0x00BBGGRR
                    ReleaseDC(None, dc);
                    let rgb = (c & 0xff) << 16 | (c & 0xff00) | (c >> 16) & 0xff;
                    send(rgb as isize);
                    DONE.store(true, Ordering::Relaxed);
                    return LRESULT(1); // o clique não chega no app de baixo
                }
                WM_RBUTTONDOWN => {
                    send(-1);
                    DONE.store(true, Ordering::Relaxed);
                    return LRESULT(1);
                }
                WM_LBUTTONUP | WM_RBUTTONUP if DONE.load(Ordering::Relaxed) => {
                    finish();
                    return LRESULT(1);
                }
                _ => {}
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}

/// `#RRGGBB` e `rgb(r, g, b)`.
pub fn describe(rgb: u32) -> (String, String) {
    (format!("#{rgb:06X}"), format!("rgb({}, {}, {})", rgb >> 16, (rgb >> 8) & 0xff, rgb & 0xff))
}

#[cfg(test)]
mod tests {
    #[test]
    fn describes_colors() {
        assert_eq!(super::describe(0x4A8FFF), ("#4A8FFF".to_string(), "rgb(74, 143, 255)".to_string()));
    }
}
