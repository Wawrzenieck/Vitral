//! Clique duplo num espaço vazio da área de trabalho: esconde ou mostra os ícones.
//! Desligado por padrão. Liga um gancho de mouse numa thread só dele (o Windows chama o gancho
//! em cada movimento do mouse; aqui ele só compara um número e devolve na hora). Só os cliques
//! em cima da lista de ícones do Explorer são avisados ao app, que confere se não foi num ícone.

use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Para o app: clique duplo na área de trabalho em (x, y) de tela (`lparam` = x | y << 32).
pub const WM_APP_DESK_DBLCLICK: u32 = WM_APP + 60;

static THREAD: AtomicU32 = AtomicU32::new(0);
static TARGET: AtomicIsize = AtomicIsize::new(0);
static LAST: std::sync::Mutex<(u32, i32, i32)> = std::sync::Mutex::new((0, 0, 0));

pub fn start(target: HWND) {
    if THREAD.load(Ordering::Relaxed) != 0 {
        return;
    }
    TARGET.store(target.0 as isize, Ordering::Relaxed);
    let _ = std::thread::Builder::new().name("desk-click".into()).stack_size(64 * 1024).spawn(|| unsafe {
        THREAD.store(GetCurrentThreadId(), Ordering::Relaxed);
        let inst = GetModuleHandleW(None).ok();
        let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(proc), inst.map(|h| h.into()), 0);
        if let Err(e) = &hook {
            log::warn!("clique duplo na área de trabalho: não deu para vigiar o mouse ({e})");
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = DispatchMessageW(&msg);
        }
        if let Ok(h) = hook {
            let _ = UnhookWindowsHookEx(h);
        }
        THREAD.store(0, Ordering::Relaxed);
    });
}

pub fn stop() {
    let t = THREAD.load(Ordering::Relaxed);
    if t != 0 {
        unsafe {
            let _ = PostThreadMessageW(t, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

fn class(h: HWND) -> String {
    let mut buf = [0u16; 32];
    let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

fn on_desktop(pt: POINT) -> bool {
    unsafe {
        let h = WindowFromPoint(pt);
        if h.is_invalid() || class(h) != "SysListView32" {
            return false;
        }
        GetParent(h).is_ok_and(|p| class(p) == "SHELLDLL_DefView")
    }
}

unsafe extern "system" fn proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 && wp.0 as u32 == WM_LBUTTONDOWN {
            let m = &*(lp.0 as *const MSLLHOOKSTRUCT);
            let (t, x, y) = (m.time, m.pt.x, m.pt.y);
            let mut last = LAST.lock().unwrap();
            let (lt, lx, ly) = *last;
            let close = (x - lx).abs() <= GetSystemMetrics(SM_CXDOUBLECLK) && (y - ly).abs() <= GetSystemMetrics(SM_CYDOUBLECLK);
            if lt != 0 && t.wrapping_sub(lt) <= windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() && close {
                *last = (0, 0, 0);
                if on_desktop(m.pt) {
                    let packed = (x as u32 as u64 | ((y as u32 as u64) << 32)) as isize;
                    let _ = PostMessageW(Some(HWND(TARGET.load(Ordering::Relaxed) as *mut _)), WM_APP_DESK_DBLCLICK, WPARAM(0), LPARAM(packed));
                }
            } else {
                *last = (t, x, y);
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}
