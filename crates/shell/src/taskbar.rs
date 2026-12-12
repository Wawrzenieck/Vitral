//! Esconder/devolver a barra de tarefas do Windows.

use std::path::PathBuf;

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, TRUE};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows::Win32::UI::Shell::{ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA, SHAppBarMessage};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, GetClassNameW, GetWindowThreadProcessId, IsWindowVisible, SW_HIDE, SW_SHOWNA, ShowWindowAsync,
};
use windows_core::{BOOL, PWSTR, w};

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

/// A janela é do Explorer? (o Vitral também cria uma "Shell_TrayWnd" para receber os ícones da bandeja.)
pub fn is_explorer(h: HWND) -> bool {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        if pid == 0 || pid == std::process::id() {
            return false;
        }
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut buf = [0u16; 512];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        ok && String::from_utf16_lossy(&buf[..n as usize]).to_lowercase().ends_with("\\explorer.exe")
    }
}

/// A barra principal do Explorer (não a do Vitral).
pub fn explorer_tray() -> Option<HWND> {
    let mut prev: Option<HWND> = None;
    loop {
        let h = unsafe { FindWindowExW(None, prev, w!("Shell_TrayWnd"), None).ok()? };
        if h.is_invalid() {
            return None;
        }
        if is_explorer(h) {
            return Some(h);
        }
        prev = Some(h);
    }
}

/// Todas as janelas da barra do Explorer: a principal e as dos outros monitores.
pub fn tray_windows() -> Vec<HWND> {
    let mut v: Vec<HWND> = explorer_tray().into_iter().collect();
    unsafe {
        unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
            unsafe {
                let mut buf = [0u16; 64];
                let n = GetClassNameW(h, &mut buf);
                if String::from_utf16_lossy(&buf[..n.max(0) as usize]) == "Shell_SecondaryTrayWnd" && is_explorer(h) {
                    (*(lp.0 as *mut Vec<HWND>)).push(h);
                }
                TRUE
            }
        }
        let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize));
    }
    v
}

/// Fala com o Explorer sobre a barra. O Windows entrega isso à primeira janela "Shell_TrayWnd",
/// que pode ser a da bandeja do Vitral: se o Vitral estiver travado, a chamada nunca voltaria.
/// Por isso roda à parte e desiste depois de 3 s (None).
fn appbar(state: Option<u32>) -> Option<u32> {
    // A primeira "Shell_TrayWnd" é deste processo (bandeja do Vitral): chama direto, senão a
    // thread da interface esperaria por ela mesma.
    let first_is_ours = unsafe {
        FindWindowExW(None, None, w!("Shell_TrayWnd"), None).is_ok_and(|h| {
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            pid == std::process::id()
        })
    };
    if first_is_ours {
        return Some(appbar_now(state));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(appbar_now(state));
    });
    rx.recv_timeout(std::time::Duration::from_secs(3)).ok()
}

fn appbar_now(state: Option<u32>) -> u32 {
    unsafe {
        let Some(tray) = explorer_tray() else { return 0 };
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
        let Some(st) = appbar(None) else { return };
        save(Saved { was_autohide: st & ABS_AUTOHIDE != 0 });
    }
    // Ocultar automaticamente: a área útil da tela passa a ir até embaixo.
    if let Some(st) = appbar(None) {
        if st & ABS_AUTOHIDE == 0 {
            appbar(Some(st | ABS_AUTOHIDE));
        }
    }
    for h in tray_windows() {
        unsafe {
            let _ = ShowWindowAsync(h, SW_HIDE);
        }
    }
}

/// Só esconde de novo as janelas (o Explorer às vezes as mostra sozinho), sem mexer no estado.
pub fn rehide_windows() {
    for h in tray_windows() {
        unsafe {
            if IsWindowVisible(h).as_bool() {
                let _ = ShowWindowAsync(h, SW_HIDE);
            }
        }
    }
}

/// Devolve a barra exatamente como estava. Seguro chamar várias vezes (e sem ter escondido).
/// Devolve `false` se não deu para falar com o Explorer a tempo (a barra aparece, mas pode
/// continuar no "ocultar automaticamente"); nesse caso o estado salvo fica para tentar de novo.
pub fn restore() -> bool {
    for h in tray_windows() {
        unsafe {
            let _ = ShowWindowAsync(h, SW_SHOWNA);
        }
    }
    if let Some(s) = saved() {
        let Some(st) = appbar(None) else { return false };
        let want = if s.was_autohide { st | ABS_AUTOHIDE } else { st & !ABS_AUTOHIDE };
        if want != st && appbar(Some(want)).is_none() {
            return false;
        }
        let _ = std::fs::remove_file(state_file());
    }
    true
}
