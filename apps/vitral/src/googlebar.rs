//! App do Google (google.exe) fixo acima do dock.
//!
//! A janela fica centralizada, um pouco acima do dock. O X do app só esconde a janela
//! (o app continua na bandeja); quando isso acontece, pedimos ao próprio app para se abrir
//! de novo (rodar o google.exe outra vez), e ele volta na tela inicial. Sem injeção: só
//! observamos as janelas daquele processo e movemos a janela principal.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::time::Instant;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
    WaitForSingleObject,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PWSTR, w};

/// Opção (ligada por padrão; desliga no menu do dock ou nas Configurações → Dock).
pub const KEY: &str = "google_fixo";
pub const DEFAULT: bool = true;
/// Página oficial de download do app do Google para Windows.
pub const DOWNLOAD: &str = "https://search.google/google-app/desktop/";

/// O app do Google está instalado (ou aberto)?
pub fn installed() -> bool {
    find().is_some()
        || std::env::var_os("LOCALAPPDATA").is_some_and(|d| std::path::Path::new(&d).join("Google\\Google\\latest\\google.exe").exists())
}

/// Abre a página de download no navegador.
pub fn open_download() {
    unsafe {
        windows::Win32::UI::Shell::ShellExecuteW(None, w!("open"), &windows::core::HSTRING::from(DOWNLOAD), windows::core::PCWSTR::null(), windows::core::PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// Mensagem ao dono: a janela do Google mudou (wparam = evento).
pub const WM_APP_GOOGLE: u32 = WM_APP + 52;

static OWNER: AtomicIsize = AtomicIsize::new(0);
static MAIN: AtomicIsize = AtomicIsize::new(0);

pub struct Watcher {
    hooks: Vec<HWINEVENTHOOK>,
    process: HANDLE,
    pub hwnd: HWND,
    exe: String,
    last_launch: Option<Instant>,
}

impl Drop for Watcher {
    fn drop(&mut self) {
        unsafe {
            for h in &self.hooks {
                let _ = UnhookWinEvent(*h);
            }
            let _ = CloseHandle(self.process);
        }
        MAIN.store(0, Ordering::Relaxed);
    }
}

/// A janela principal do app do Google, se ele estiver rodando.
pub fn find() -> Option<HWND> {
    unsafe { FindWindowW(w!("WGAWebviewWindowClass_Main"), None).ok().filter(|h| !h.is_invalid()) }
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, id_object: i32, _: i32, _: u32, _: u32) {
    if id_object != OBJID_WINDOW.0 || hwnd.0 as isize != MAIN.load(Ordering::Relaxed) {
        return;
    }
    let owner = OWNER.load(Ordering::Relaxed);
    if owner != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(owner as *mut _)), WM_APP_GOOGLE, WPARAM(event as usize), LPARAM(0));
        }
    }
}

/// Começa a observar o app do Google. `None` se ele não estiver aberto.
pub fn watch(owner: HWND) -> Option<Watcher> {
    let hwnd = find()?;
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    if pid == 0 {
        return None;
    }
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, false, pid).ok()? };
    let mut buf = [0u16; 1024];
    let mut n = buf.len() as u32;
    let exe = unsafe { QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n) }
        .ok()
        .map(|_| String::from_utf16_lossy(&buf[..n as usize]));
    let Some(exe) = exe.filter(|e| e.to_lowercase().ends_with("\\google.exe")) else {
        unsafe {
            let _ = CloseHandle(process);
        }
        return None;
    };
    OWNER.store(owner.0 as isize, Ordering::Relaxed);
    MAIN.store(hwnd.0 as isize, Ordering::Relaxed);
    let hooks: Vec<HWINEVENTHOOK> = unsafe {
        [
            SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_HIDE, None, Some(on_event), pid, 0, WINEVENT_OUTOFCONTEXT),
            SetWinEventHook(EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_event), pid, 0, WINEVENT_OUTOFCONTEXT),
        ]
    }
    .into_iter()
    .filter(|h| !h.is_invalid())
    .collect();
    log::info!("app do Google: fixo acima do dock (processo {pid})");
    Some(Watcher { hooks, process, hwnd, exe, last_launch: None })
}

impl Watcher {
    /// O app ainda está aberto (e é a mesma janela)?
    pub fn alive(&self) -> bool {
        unsafe { WaitForSingleObject(self.process, 0) == WAIT_TIMEOUT && IsWindow(Some(self.hwnd)).as_bool() }
    }

    /// Janela escondida (X do app): pede ao app para se mostrar de novo, na tela inicial.
    /// Janela à mostra: centraliza na tela em que está, com o topo em `top` pixels do alto da tela
    /// (`None`: guarda a altura atual, a que o usuário deixou). Devolve a altura usada.
    pub fn check(&mut self, top: Option<i32>) -> Option<i32> {
        if !self.alive() {
            return None;
        }
        let h = self.hwnd;
        if !unsafe { IsWindowVisible(h).as_bool() } {
            // Não repete se o app esconder de novo logo em seguida (evita ficar abrindo sem parar).
            if self.last_launch.is_some_and(|t| t.elapsed().as_secs() < 3) {
                return None;
            }
            self.last_launch = Some(Instant::now());
            match std::process::Command::new(&self.exe).spawn() {
                Ok(_) => log::info!("app do Google: escondido pelo X; aberto de novo na tela inicial"),
                Err(e) => log::warn!("app do Google: não deu para abrir de novo ({e})"),
            }
            return None;
        }
        if unsafe { IsIconic(h).as_bool() } {
            return None;
        }
        let mut r = RECT::default();
        if unsafe { GetWindowRect(h, &mut r) }.is_err() {
            return None;
        }
        // Parte visível (sem a borda invisível do Windows).
        let mut v = r;
        unsafe {
            let _ = DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut v as *mut _ as *mut _, std::mem::size_of::<RECT>() as u32);
        }
        let vw = v.right - v.left;
        if vw <= 0 {
            return None;
        }
        let hmon = unsafe { windows::Win32::Graphics::Gdi::MonitorFromWindow(h, windows::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST) };
        let m = crate::sys::monitor_info(hmon).rcMonitor;
        let top_off = top.unwrap_or(v.top - m.top);
        let left = m.left + ((m.right - m.left) - vw) / 2;
        let (dx, dy) = (left - v.left, m.top + top_off - v.top);
        if dx.abs() <= 1 && dy.abs() <= 1 {
            return Some(top_off);
        }
        unsafe {
            let _ = SetWindowPos(h, None, r.left + dx, r.top + dy, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
        Some(top_off)
    }
}
