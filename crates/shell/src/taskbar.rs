//! Esconder/devolver a barra de tarefas do Windows.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, RECT, TRUE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, ReleaseMutex, WaitForSingleObject,
};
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
    saved_at(&state_file())
}

fn saved_at(path: &Path) -> Option<Saved> {
    let s = std::fs::read_to_string(path).ok()?;
    let mut was_autohide = None;
    for line in s.lines() {
        if let Some(v) = line.strip_prefix("ocultar_automaticamente_original=") {
            was_autohide = Some(v.trim() == "sim");
        }
    }
    Some(Saved { was_autohide: was_autohide? })
}

fn save_at(path: &Path, s: Saved) -> bool {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let text = format!(
        "# Estado da barra de tarefas antes do Vitral esconder (usado para devolver).\nocultar_automaticamente_original={}\n",
        if s.was_autohide { "sim" } else { "não" }
    );
    std::fs::write(path, text).is_ok()
}

/// Serializa `hide()` e `restore()` entre o Vitral e o `vitral-guard` para não intercalar
/// escrita/remoção do `barra.txt` com mudanças em `ABS_AUTOHIDE`.
struct TaskbarLock(HANDLE);

impl TaskbarLock {
    fn acquire() -> Option<Self> {
        unsafe {
            let h = CreateMutexW(None, false, w!("Local\\VitralTaskbar")).ok()?;
            let r = WaitForSingleObject(h, 500);
            if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
                Some(Self(h))
            } else {
                let _ = CloseHandle(h);
                None
            }
        }
    }
}

impl Drop for TaskbarLock {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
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
/// O Explorer está respondendo? Pergunta à barra dele com um limite de 250 ms; travado, a
/// resposta é na hora (sem esperar). Quem conversa com o Explorer a cada segundo (áreas de
/// trabalho, espaço reservado, esconder a barra) confere isto antes, para não travar junto.
pub fn explorer_responsive() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW, WM_NULL};
    use windows::Win32::Foundation::WPARAM;
    let Some(h) = explorer_tray() else { return true };
    let mut out = 0usize;
    unsafe { SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_BLOCK, 250, Some(&mut out)).0 != 0 }
}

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
        return appbar_now(state);
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(appbar_now(state));
    });
    rx.recv_timeout(std::time::Duration::from_secs(3)).ok().flatten()
}

fn appbar_now(state: Option<u32>) -> Option<u32> {
    unsafe {
        let tray = explorer_tray()?;
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: tray,
            rc: RECT::default(),
            ..Default::default()
        };
        match state {
            Some(s) => {
                abd.lParam = LPARAM(s as isize);
                let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
                Some(0)
            }
            None => Some(SHAppBarMessage(ABM_GETSTATE, &mut abd) as u32),
        }
    }
}

/// A barra está escondida agora (alguma janela dela invisível)?
pub fn is_hidden() -> bool {
    tray_windows().iter().any(|h| unsafe { !IsWindowVisible(*h).as_bool() })
}

/// Esconde a barra (salva antes o estado original, uma vez só).
pub fn hide() {
    // Seguro contra corrida: se não obtiver o lock (ex.: restauração em curso), não esconde.
    let Some(_lock) = TaskbarLock::acquire() else { return };
    if saved().is_none() {
        let Some(st) = appbar(None) else { return };
        if !save_at(&state_file(), Saved { was_autohide: st & ABS_AUTOHIDE != 0 }) {
            return;
        }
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
    // Mesmo sem o lock, pede que o Explorer mostre a barra. A restauração fica pendente
    // até ser possível alterar o estado salvo sem concorrer com outro processo.
    let lock = TaskbarLock::acquire();
    for h in tray_windows() {
        unsafe {
            let _ = ShowWindowAsync(h, SW_SHOWNA);
        }
    }
    let Some(_lock) = lock else { return false };
    if let Some(s) = saved() {
        let Some(st) = appbar(None) else { return false };
        let want = if s.was_autohide { st | ABS_AUTOHIDE } else { st & !ABS_AUTOHIDE };
        if want != st && appbar(Some(want)).is_none() {
            return false;
        }
        if let Err(e) = std::fs::remove_file(state_file()) {
            if e.kind() != std::io::ErrorKind::NotFound {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_state_preserves_original_autohide_setting() {
        let dir = std::env::temp_dir().join(format!("vitral-taskbar-test-{}", std::process::id()));
        let p = dir.join("barra.txt");
        assert!(save_at(&p, Saved { was_autohide: false }));
        assert_eq!(saved_at(&p), Some(Saved { was_autohide: false }));
        assert!(save_at(&p, Saved { was_autohide: true }));
        assert_eq!(saved_at(&p), Some(Saved { was_autohide: true }));
        let _ = std::fs::remove_file(&p);
        assert_eq!(saved_at(&p), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
