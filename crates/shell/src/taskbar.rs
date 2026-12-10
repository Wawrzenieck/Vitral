//! Esconder/devolver a barra de tarefas do Windows.

use std::path::PathBuf;

use windows::Win32::Foundation::{HWND, LPARAM, RECT, TRUE};
use windows::Win32::UI::Shell::{ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowW, GetClassNameW, IsWindowVisible, SW_HIDE, SW_SHOWNA, ShowWindow,
};
use windows_core::{BOOL, w};

/// Arquivo com o estado da barra antes de o Vitral mexer nela.
pub fn state_file() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Vitral").join("barra.txt")
}

/// O que o arquivo de estado guarda.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Saved {
    /// A barra já estava com "ocultar automaticamente" antes do Vitral.
    pub was_autohide: bool,
}

/// Estado salvo (Some = o Vitral escondeu a barra e ainda não devolveu).
pub fn saved() -> Option<Saved> {
    let s = std::fs::read_to_string(state_file()).ok()?;
    let mut was_autohide = None;
    for line in s.lines() {
        if let Some(v) = line.strip_prefix("ocultar_automaticamente_original=") {
            was_autohide = Some(v.trim() == "sim");
        }
    }
    Some(Saved { was_autohide: was_autohide? })
}

fn save(s: Saved) {
    let p = state_file();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text = format!(
        "# Estado da barra de tarefas antes do Vitral esconder (usado para devolver).\nocultar_automaticamente_original={}\n",
        if s.was_autohide { "sim" } else { "não" }
    );
    let _ = std::fs::write(p, text);
}

/// Todas as janelas da barra: a principal e as dos outros monitores.
pub fn tray_windows() -> Vec<HWND> {
    let mut v = Vec::new();
    unsafe {
        if let Ok(h) = FindWindowW(w!("Shell_TrayWnd"), None) {
            v.push(h);
        }
        unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
            unsafe {
                let mut buf = [0u16; 64];
                let n = GetClassNameW(h, &mut buf);
                if String::from_utf16_lossy(&buf[..n.max(0) as usize]) == "Shell_SecondaryTrayWnd" {
                    (*(lp.0 as *mut Vec<HWND>)).push(h);
                }
                TRUE
            }
        }
        let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

fn appbar(state: Option<u32>) -> u32 {
    unsafe {
        let Ok(tray) = FindWindowW(w!("Shell_TrayWnd"), None) else { return 0 };
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: tray,
            rc: RECT::default(),
            ..Default::default()
        };
        match state {
            Some(s) => {
                abd.lParam = LPARAM(s as isize);
                SHAppBarMessage(ABM_SETSTATE, &mut abd) as u32
            }
            None => SHAppBarMessage(ABM_GETSTATE, &mut abd) as u32,
        }
    }
}

/// A barra está escondida agora (alguma janela dela invisível)?
pub fn is_hidden() -> bool {
    tray_windows().iter().any(|h| unsafe { !IsWindowVisible(*h).as_bool() })
}

/// Esconde a barra (salva antes o estado original, uma vez só).
pub fn hide() {
    if saved().is_none() {
        let was_autohide = appbar(None) & ABS_AUTOHIDE != 0;
        save(Saved { was_autohide });
    }
    // Ocultar automaticamente: a área útil da tela passa a ir até embaixo.
    let st = appbar(None);
    if st & ABS_AUTOHIDE == 0 {
        appbar(Some(st | ABS_AUTOHIDE));
    }
    for h in tray_windows() {
        unsafe {
            let _ = ShowWindow(h, SW_HIDE);
        }
    }
}

/// Só esconde de novo as janelas (o Explorer às vezes as mostra sozinho), sem mexer no estado.
pub fn rehide_windows() {
    for h in tray_windows() {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                let _ = ShowWindow(h, SW_HIDE);
            }
        }
    }
}

/// Devolve a barra exatamente como estava. Seguro chamar várias vezes (e sem ter escondido).
pub fn restore() {
    for h in tray_windows() {
        unsafe {
            let _ = ShowWindow(h, SW_SHOWNA);
        }
    }
    if let Some(s) = saved() {
        let st = appbar(None);
        let want = if s.was_autohide { st | ABS_AUTOHIDE } else { st & !ABS_AUTOHIDE };
        if want != st {
            appbar(Some(want));
        }
        let _ = std::fs::remove_file(state_file());
    }
}
