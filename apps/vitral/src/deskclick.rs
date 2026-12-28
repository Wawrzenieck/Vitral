//! Dois gestos do mouse, os dois desligados por padrão: clique duplo num espaço vazio da área de
//! trabalho (esconde ou mostra os ícones) e clique num canto da tela (mostra a área de trabalho).
//! Liga um gancho de mouse numa thread só dele (o Windows chama o gancho
//! em cada movimento do mouse; aqui ele só compara um número e devolve na hora). Só os cliques
//! em cima da lista de ícones do Explorer são avisados ao app, que confere se não foi num ícone.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Para o app: clique duplo na área de trabalho em (x, y) de tela (`lparam` = x | y << 32).
pub const WM_APP_DESK_DBLCLICK: u32 = WM_APP + 60;

static THREAD: AtomicU32 = AtomicU32::new(0);
static TARGET: AtomicIsize = AtomicIsize::new(0);
static LAST: std::sync::Mutex<(u32, i32, i32)> = std::sync::Mutex::new((0, 0, 0));

/// Para o app: clique no canto escolhido (`lparam` = x | y << 32).
pub const WM_APP_CORNER: u32 = WM_APP + 81;

/// Cantos que dá para escolher: (valor guardado, nome).
pub const CORNERS: [(&str, &str); 5] = [
    ("", "Nenhum canto"),
    ("baixo-direita", "Embaixo, à direita"),
    ("baixo-esquerda", "Embaixo, à esquerda"),
    ("cima-direita", "Em cima, à direita"),
    ("cima-esquerda", "Em cima, à esquerda"),
];

/// O clique duplo está ligado?
static DOUBLE: AtomicBool = AtomicBool::new(false);
/// Posição em `CORNERS` (0 = desligado).
static CORNER: AtomicU32 = AtomicU32::new(0);
/// O clique foi no canto: o soltar do botão também não vai para a janela de baixo.
static EAT_UP: AtomicBool = AtomicBool::new(false);

pub fn corner_index(value: Option<&str>) -> usize {
    CORNERS.iter().position(|(k, _)| Some(*k) == value).unwrap_or(0)
}

/// Liga, muda ou desliga os gestos (a thread só existe com algum ligado).
pub fn apply(target: HWND, double: bool, corner: usize) {
    DOUBLE.store(double, Ordering::Relaxed);
    CORNER.store(corner as u32, Ordering::Relaxed);
    if double || corner > 0 { start(target) } else { stop() }
}

/// O ponto está nos últimos pixels do canto `which` (posição em `CORNERS`) do monitor?
fn in_corner(which: u32, m: RECT, p: POINT) -> bool {
    const REACH: i32 = 4;
    let (right, bottom) = match which {
        1 => (true, true),
        2 => (false, true),
        3 => (true, false),
        4 => (false, false),
        _ => return false,
    };
    let x = if right { m.right - 1 - p.x } else { p.x - m.left };
    let y = if bottom { m.bottom - 1 - p.y } else { p.y - m.top };
    x < REACH && y < REACH
}

/// Clique no canto escolhido de um monitor sem programa em tela cheia (jogos usam o canto).
fn corner_click(p: POINT) -> bool {
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
    let which = CORNER.load(Ordering::Relaxed);
    if which == 0 {
        return false;
    }
    let mon = unsafe { MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST) };
    in_corner(which, crate::sys::monitor_info(mon).rcMonitor, p) && crate::sys::covered_monitor(HWND::default()) != Some(mon)
}

fn start(target: HWND) {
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

fn stop() {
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
        if code >= 0 && wp.0 as u32 == WM_LBUTTONUP && EAT_UP.swap(false, Ordering::Relaxed) {
            return LRESULT(1);
        }
        if code >= 0 && wp.0 as u32 == WM_LBUTTONDOWN && corner_click((*(lp.0 as *const MSLLHOOKSTRUCT)).pt) {
            let p = (*(lp.0 as *const MSLLHOOKSTRUCT)).pt;
            let packed = (p.x as u32 as u64 | ((p.y as u32 as u64) << 32)) as isize;
            EAT_UP.store(true, Ordering::Relaxed);
            let _ = PostMessageW(Some(HWND(TARGET.load(Ordering::Relaxed) as *mut _)), WM_APP_CORNER, WPARAM(0), LPARAM(packed));
            return LRESULT(1);
        }
        if code >= 0 && wp.0 as u32 == WM_LBUTTONDOWN && DOUBLE.load(Ordering::Relaxed) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_of_each_monitor() {
        let m = RECT { left: 2560, top: -141, right: 4480, bottom: 939 };
        let p = |x, y| POINT { x, y };
        assert!(in_corner(1, m, p(4479, 938)) && in_corner(1, m, p(4476, 935)));
        assert!(!in_corner(1, m, p(4475, 938)) && !in_corner(1, m, p(2560, 938)));
        assert!(in_corner(2, m, p(2560, 938)) && in_corner(3, m, p(4479, -141)) && in_corner(4, m, p(2563, -138)));
        assert!(!in_corner(0, m, p(4479, 938)));
        assert_eq!((corner_index(None), corner_index(Some("cima-direita")), corner_index(Some("?"))), (0, 3, 0));
    }
}
