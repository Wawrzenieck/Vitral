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
    CreateMutexW, GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
    WaitForSingleObject,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, RegisterHotKey, VK_F12};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{BOOL, w};

use vitral_shell::{handoff, taskbar};

/// Prazo após detectar travamento antes de encerrar o Vitral à força (deixa o vigia interno tentar reiniciar aos 15 s).
const FORCE_KILL_AFTER: Duration = Duration::from_secs(16);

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
fn give_back(why: &str, proc: Option<HANDLE>) -> bool {
    if taskbar::saved().is_none() && !taskbar::is_hidden() {
        return true;
    }
    log(&format!("devolvendo a barra de tarefas: {why}"));
    if taskbar::restore() {
        return true;
    }
    if let Some(p) = proc {
        unsafe {
            log("o Explorer não respondeu a tempo (o Vitral travado está no meio); fechando o Vitral");
            let _ = TerminateProcess(p, handoff::EXIT_FORCE_STOP);
            let _ = WaitForSingleObject(p, 3000);
        }
        if taskbar::restore() {
            return true;
        }
    }
    log("o Explorer não confirmou a restauração; o vigia pediu que a barra apareça");
    false
}

/// Só autoriza adoção quando o processo saiu explicitamente com `EXIT_RESTART` e há handoff correspondente.
fn handoff_target(restored: bool, exit_code: Option<u32>, pending: Option<handoff::Handoff>, exited_pid: u32) -> Option<u32> {
    if !restored || exit_code != Some(handoff::EXIT_RESTART) {
        return None;
    }
    let h = pending?;
    if h.from_pid == exited_pid && h.to_pid != 0 && h.to_pid != exited_pid {
        Some(h.to_pid)
    } else {
        None
    }
}

fn should_force_kill_hung(hung_elapsed: Option<Duration>, state_saved: bool, already_killed: bool) -> bool {
    state_saved && !already_killed && hung_elapsed.is_some_and(|d| d >= FORCE_KILL_AFTER)
}

/// Confirma que o PID esperado do reinício está vivo, abriu `VitralIsland` e responde a `WM_NULL`
/// antes de adotá-lo e liberar o novo ocultamento da barra.
unsafe fn adopt_restarted(target_pid: u32, guard_ready_msg: u32) -> Option<u32> {
    unsafe {
        let Ok(proc) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION, false, target_pid) else {
            log(&format!("nova instância do Vitral ({target_pid}) não está rodando; mantendo a barra visível"));
            handoff::clear();
            return None;
        };
        let until = Instant::now() + Duration::from_secs(12);
        let mut adopted = None;
        while Instant::now() < until {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_HOTKEY || msg.message == WM_QUIT {
                    log("passagem de bastão interrompida (atalho de emergência ou saída); mantendo a barra visível");
                    let _ = CloseHandle(proc);
                    handoff::clear();
                    return None;
                }
            }
            if WaitForSingleObject(proc, 0) == WAIT_OBJECT_0 {
                log(&format!("nova instância do Vitral ({target_pid}) encerrou antes de responder; mantendo a barra visível"));
                break;
            }
            if let Some((h, found_pid)) = vitral_window(Some(target_pid)) {
                if found_pid == target_pid && responds(h) {
                    handoff::clear();
                    if guard_ready_msg != 0 && PostMessageW(Some(h), guard_ready_msg, WPARAM(target_pid as usize), LPARAM(0)).is_ok() {
                        log(&format!("nova instância do Vitral ({target_pid}) confirmada e respondendo; continuando de vigia"));
                        adopted = Some(target_pid);
                    } else {
                        log("não deu para confirmar a passagem de bastão; mantendo a barra visível");
                    }
                    break;
                }
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        let _ = CloseHandle(proc);
        if adopted.is_none() {
            handoff::clear();
            log(&format!("nova instância do Vitral ({target_pid}) não respondeu a tempo; mantendo a barra visível"));
        }
        adopted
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
        let mutex = CreateMutexW(None, true, handoff::GUARD_MUTEX);
        if windows::Win32::Foundation::GetLastError() == windows::Win32::Foundation::ERROR_ALREADY_EXISTS {
            return;
        }
        let _keep = mutex;
        if RegisterHotKey(None, 1, MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_F12.0 as u32).is_err() {
            log("atalho de emergência Ctrl+Alt+Shift+F12 indisponível (outro programa usa)");
        }
        let restored_msg = RegisterWindowMessageW(w!("VitralBarraDevolvida"));
        let guard_ready_msg = RegisterWindowMessageW(handoff::GUARD_READY_MSG);
        let mut pid = pid.or_else(|| vitral_window(None).map(|(_, p)| p));
        log(&format!("vigia iniciado, acompanhando o processo {pid:?}"));
        loop {
            let Some(p) = pid else { break };
            let Ok(proc) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, false, p) else {
                give_back("o Vitral não está rodando", None);
                break;
            };
            let exited = wait_loop(proc, p, restored_msg);
            let mut exit_code = 0u32;
            let has_exit_code = exited && GetExitCodeProcess(proc, &mut exit_code).is_ok();
            let _ = CloseHandle(proc);
            if !exited {
                break;
            }
            // Segurança em primeiro lugar: devolve a barra antes de a nova instância alterar o Explorer.
            let restored = give_back("o Vitral fechou", None);
            pid = match handoff_target(restored, has_exit_code.then_some(exit_code), handoff::load(), p) {
                Some(np) => adopt_restarted(np, guard_ready_msg),
                None => {
                    handoff::clear();
                    None
                }
            };
        }
        log("vigia encerrado");
    }
}

/// Espera o processo. Devolve `true` se ele terminou, `false` se o vigia deve sair.
unsafe fn wait_loop(proc: HANDLE, pid: u32, restored_msg: u32) -> bool {
    let mut hung_since: Option<Instant> = None;
    let mut force_killed = false;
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
                                let _ = TerminateProcess(proc, handoff::EXIT_FORCE_STOP);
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
                            force_killed = false;
                            log("o Vitral voltou a responder");
                        }
                    } else if hung_since.is_none() {
                        hung_since = Some(Instant::now());
                        // Mostra e tenta devolver a barra sem matar ainda, para o vigia interno poder reiniciar aos 15 s.
                        give_back("o Vitral parou de responder", None);
                    } else if should_force_kill_hung(hung_since.map(|t| t.elapsed()), taskbar::saved().is_some(), force_killed) {
                        force_killed = true;
                        give_back("o Vitral continuou sem responder", Some(proc));
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_target_requires_restart_exit_code_and_matching_pid() {
        let h = handoff::Handoff { from_pid: 100, to_pid: 200 };
        assert_eq!(handoff_target(true, Some(handoff::EXIT_RESTART), Some(h), 100), Some(200));
        assert_eq!(handoff_target(false, Some(handoff::EXIT_RESTART), Some(h), 100), None);
        // Saída comum, falha de spawn ou emergência nunca adotam outro processo.
        assert_eq!(handoff_target(true, Some(0), Some(h), 100), None);
        assert_eq!(handoff_target(true, Some(handoff::EXIT_FORCE_STOP), Some(h), 100), None);
        assert_eq!(handoff_target(true, None, Some(h), 100), None);
        // Handoff ausente ou de outro processo é ignorado.
        assert_eq!(handoff_target(true, Some(handoff::EXIT_RESTART), None, 100), None);
        assert_eq!(handoff_target(true, Some(handoff::EXIT_RESTART), Some(h), 999), None);
        assert_eq!(
            handoff_target(true, Some(handoff::EXIT_RESTART), Some(handoff::Handoff { from_pid: 100, to_pid: 100 }), 100),
            None
        );
    }

    #[test]
    fn force_kill_waits_for_internal_watchdog_window() {
        assert!(!should_force_kill_hung(None, true, false));
        assert!(!should_force_kill_hung(Some(Duration::from_secs(5)), true, false));
        assert!(!should_force_kill_hung(Some(Duration::from_secs(15)), true, false));
        assert!(should_force_kill_hung(Some(FORCE_KILL_AFTER), true, false));
        assert!(!should_force_kill_hung(Some(FORCE_KILL_AFTER), false, false));
        assert!(!should_force_kill_hung(Some(FORCE_KILL_AFTER), true, true));
    }
}
