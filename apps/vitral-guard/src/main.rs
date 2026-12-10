//! Vigia do Vitral (`vitral-guard.exe`).
//!
//! Fica parado esperando o Vitral. Devolve a barra de tarefas do Windows quando:
//! - o Vitral fecha (normalmente ou de repente);
//! - o Vitral para de responder por 5 s;
//! - você aperta o atalho de emergência **Ctrl+Alt+Shift+F12** (funciona mesmo com o Vitral travado).
//!
//! Gasta ~1 MB e nada de CPU: acorda a cada 2 s só para ver se o Vitral responde.
//! Uso: `vitral-guard.exe --pid <processo do Vitral>`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::Write;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, TRUE, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, VK_F12};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{BOOL, w};

use vitral_shell::taskbar;

fn log(msg: &str) {
    let base = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let dir = base.join("Vitral").join("logs");
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join("vigia.log");
    if std::fs::metadata(&p).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::rename(&p, dir.join("vigia.log.1"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(p) {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "[{t}] {msg}");
    }
}

/// Janela principal do Vitral de um processo (classe da ilha).
fn vitral_window(pid: Option<u32>) -> Option<(HWND, u32)> {
    struct S {
        pid: Option<u32>,
        found: Option<(HWND, u32)>,
    }
    unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> BOOL {
        unsafe {
            let s = &mut *(lp.0 as *mut S);
            let mut buf = [0u16; 32];
            let n = GetClassNameW(h, &mut buf);
            if String::from_utf16_lossy(&buf[..n.max(0) as usize]) != "VitralIsland" {
                return TRUE;
            }
            let mut p = 0u32;
            GetWindowThreadProcessId(h, Some(&mut p));
            if s.pid.is_none_or(|want| want == p) {
                s.found = Some((h, p));
                return BOOL(0);
            }
            TRUE
        }
    }
    let mut s = S { pid, found: None };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut s as *mut _ as isize));
    }
    s.found
}

/// O Vitral responde (espera até 5 s)?
fn responds(h: HWND) -> bool {
    let mut r = 0usize;
    unsafe { SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG | SMTO_BLOCK, 5000, Some(&mut r)).0 != 0 }
}

/// Devolve a barra. Se o Vitral travado estiver segurando a conversa com o Explorer
/// (a bandeja da barra superior passa por ele), fecha o Vitral e tenta de novo.
fn give_back(why: &str, proc: Option<HANDLE>) {
    if taskbar::saved().is_some() || taskbar::is_hidden() {
        log(&format!("devolvendo a barra de tarefas: {why}"));
        if !taskbar::restore() {
            match proc {
                Some(p) => unsafe {
                    log("o Explorer não respondeu a tempo (o Vitral travado está no meio); fechando o Vitral");
                    let _ = TerminateProcess(p, 3);
                    let _ = WaitForSingleObject(p, 3000);
                    if !taskbar::restore() {
                        log("ainda sem resposta do Explorer; a barra está visível mas pode ficar em ocultar automaticamente");
                    }
                },
                None => log("o Explorer não respondeu a tempo; a barra está visível"),
            }
        }
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mut pid = None;
    while let Some(a) = args.next() {
        if a == "--pid" {
            pid = args.next().and_then(|v| v.parse::<u32>().ok());
        }
    }
    unsafe {
        let mutex = CreateMutexW(None, true, w!("Local\\VitralGuard"));
        if windows::Win32::Foundation::GetLastError() == windows::Win32::Foundation::ERROR_ALREADY_EXISTS {
            return;
        }
        let _keep = mutex;
        if RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_F12.0 as u32).is_err() {
            log("atalho de emergência Ctrl+Alt+Shift+F12 indisponível (outro programa usa)");
        }
        let restored_msg = RegisterWindowMessageW(w!("VitralBarraDevolvida"));
        let mut pid = pid.or_else(|| vitral_window(None).map(|(_, p)| p));
        log(&format!("vigia iniciado, acompanhando o processo {pid:?}"));
        let mut hung_since: Option<Instant> = None;
        loop {
            let Some(p) = pid else { break };
            let Ok(proc) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, p) else {
                give_back("o Vitral não está rodando", None);
                break;
            };
            let exited = wait_loop(proc, p, restored_msg, &mut hung_since);
            let _ = CloseHandle(proc);
            if !exited {
                break;
            }
            give_back("o Vitral fechou", None);
            // O Vitral pode estar reiniciando sozinho: adota a nova instância se ela aparecer.
            let until = Instant::now() + Duration::from_secs(12);
            pid = None;
            while Instant::now() < until {
                if let Some((_, np)) = vitral_window(None) {
                    log(&format!("nova instância do Vitral ({np}); continuando de vigia"));
                    pid = Some(np);
                    break;
                }
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        log("vigia encerrado");
    }
}

/// Espera o processo. Devolve `true` se ele terminou, `false` se o vigia deve sair.
unsafe fn wait_loop(proc: HANDLE, pid: u32, restored_msg: u32, hung_since: &mut Option<Instant>) -> bool {
    unsafe {
        loop {
            let r = MsgWaitForMultipleObjects(Some(&[proc]), false, 2000, QS_ALLINPUT);
            if r == WAIT_OBJECT_0 {
                return true;
            }
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_HOTKEY {
                    log("atalho de emergência apertado");
                    give_back("atalho de emergência", Some(proc));
                    // Avisa o Vitral para não esconder de novo; se ele não responder, fecha.
                    match vitral_window(Some(pid)) {
                        Some((h, _)) => {
                            let mut res = 0usize;
                            let ok = SendMessageTimeoutW(h, restored_msg, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 2000, Some(&mut res)).0 != 0;
                            if !ok {
                                log("o Vitral não respondeu ao atalho; fechando o Vitral");
                                let _ = TerminateProcess(proc, 3);
                            }
                        }
                        None => {}
                    }
                }
                if msg.message == WM_QUIT {
                    return false;
                }
            }
            // Travado? (só importa se a barra estiver escondida)
            if taskbar::saved().is_some() {
                if let Some((h, _)) = vitral_window(Some(pid)) {
                    if responds(h) {
                        if hung_since.take().is_some() {
                            log("o Vitral voltou a responder");
                        }
                    } else if hung_since.is_none() {
                        *hung_since = Some(Instant::now());
                        give_back("o Vitral parou de responder", Some(proc));
                    }
                }
            }
        }
    }
}
