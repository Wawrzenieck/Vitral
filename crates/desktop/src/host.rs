//! Onde o papel de parede mora: a janela "WorkerW" do Explorer, atrás dos ícones.
//!
//! Sem injeção: só mensagens públicas de janela. A mensagem 0x052C pede ao Explorer que
//! separe o fundo dos ícones (é o mesmo que ele faz para animar a troca de papel de parede).
//! - Windows 10 e 11 até 23H2: surge uma WorkerW de nível superior logo depois da janela que
//!   contém os ícones (SHELLDLL_DefView).
//! - Windows 11 24H2 em diante: a WorkerW passa a ser filha do Progman, abaixo dos ícones.

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{BOOL, w};

fn find(parent: Option<HWND>, after: Option<HWND>, class: windows_core::PCWSTR) -> Option<HWND> {
    unsafe { FindWindowExW(parent, after, class, None).ok().filter(|h| !h.is_invalid()) }
}

/// Janela onde criar o papel de parede (como filha). `None` se o Explorer não estiver aberto.
pub fn worker() -> Option<HWND> {
    let progman = find(None, None, w!("Progman"))?;
    for (wp, lp) in [(0xD, 0x1), (0, 0)] {
        unsafe {
            let _ = SendMessageTimeoutW(progman, 0x052C, WPARAM(wp), LPARAM(lp), SMTO_NORMAL, 1000, None);
        }
        // Windows 11 24H2: WorkerW dentro do Progman.
        if let Some(w) = find(Some(progman), None, w!("WorkerW")) {
            return Some(w);
        }
        // Antes disso: a WorkerW que vem logo depois da janela dos ícones.
        let mut icons = HWND::default();
        unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
            unsafe {
                if FindWindowExW(Some(h), None, w!("SHELLDLL_DefView"), None).is_ok_and(|d| !d.is_invalid()) {
                    *(lp.0 as *mut HWND) = h;
                    return false.into();
                }
            }
            true.into()
        }
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut icons as *mut HWND as isize));
        }
        if !icons.is_invalid() {
            if let Some(w) = find(None, Some(icons), w!("WorkerW")) {
                return Some(w);
            }
        }
    }
    None
}

fn class(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n.min(buf.len())])
}

/// Quais retângulos (monitores) estão inteiramente cobertos por alguma janela: maximizada,
/// em tela cheia ou do tamanho da tela. Nesses o papel de parede não precisa ser desenhado.
pub fn covered(monitors: &[RECT]) -> Vec<bool> {
    struct Ctx<'a> {
        monitors: &'a [RECT],
        out: Vec<bool>,
        pid: u32,
    }
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(lp.0 as *mut Ctx) };
        unsafe {
            if !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                return true.into();
            }
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == ctx.pid {
                return true.into();
            }
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            // Camadas transparentes ao clique (sobreposições de placas de vídeo, gravadores)
            // cobrem a tela inteira mas não escondem nada.
            if ex & WS_EX_TRANSPARENT.0 != 0 || (ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_LAYERED.0 != 0) {
                return true.into();
            }
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
            if cloaked != 0 {
                return true.into();
            }
            if matches!(class(h).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
                return true.into();
            }
            let mut r = RECT::default();
            if DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut RECT as *mut _, size_of::<RECT>() as u32).is_err()
                && GetWindowRect(h, &mut r).is_err()
            {
                return true.into();
            }
            for (i, m) in ctx.monitors.iter().enumerate() {
                let w = (r.right.min(m.right) - r.left.max(m.left)).max(0) as i64;
                let hgt = (r.bottom.min(m.bottom) - r.top.max(m.top)).max(0) as i64;
                let area = ((m.right - m.left) as i64 * (m.bottom - m.top) as i64).max(1);
                // 90%: uma janela maximizada deixa de fora só a barra (ou o nosso dock).
                if w * hgt * 10 >= area * 9 {
                    ctx.out[i] = true;
                }
            }
        }
        true.into()
    }
    let mut ctx = Ctx { monitors, out: vec![false; monitors.len()], pid: std::process::id() };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.out
}
