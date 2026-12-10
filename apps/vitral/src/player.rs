//! Trazer o player que está tocando para a frente (clique na capa ou no título).
//!
//! Apps da loja (identificador com "!") abrem pelo Windows; os demais (navegadores,
//! Spotify instalado, VLC…) são achados pelo nome do processo, preferindo a janela cujo
//! título tem o nome da música (a aba certa do navegador).

use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, TRUE};
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Shell::{AO_NONE, ApplicationActivationManager, IApplicationActivationManager};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{BOOL, HSTRING, PWSTR};

/// Nome do executável esperado para um identificador de mídia.
fn exe_for(app_id: &str) -> String {
    let base = app_id.rsplit('\\').next().unwrap_or(app_id).to_ascii_lowercase();
    let base = base.trim_end_matches(".exe");
    match base {
        "308046b0af4a39cb" => "firefox".into(),
        "msedge" => "msedge".into(),
        other => other.to_string(),
    }
}

fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(h);
        if !ok {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
        let file = path.rsplit('\\').next()?.trim_end_matches(".exe").to_string();
        Some(file)
    }
}

struct Search {
    exe: String,
    hint: String,
    best: Option<HWND>,
    any: Option<HWND>,
}

unsafe extern "system" fn each(hwnd: HWND, lp: LPARAM) -> BOOL {
    unsafe {
        let s = &mut *(lp.0 as *mut Search);
        if !IsWindowVisible(hwnd).as_bool() || GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
            return TRUE;
        }
        let len = GetWindowTextLengthW(hwnd);
        if len == 0 {
            return TRUE;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if process_name(pid).as_deref() != Some(s.exe.as_str()) {
            return TRUE;
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(hwnd, &mut buf);
        let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]).to_lowercase();
        if s.any.is_none() {
            s.any = Some(hwnd);
        }
        if !s.hint.is_empty() && title.contains(&s.hint) {
            s.best = Some(hwnd);
            return BOOL(0);
        }
        TRUE
    }
}

/// Mostra o player. Devolve `true` se achou alguma coisa para mostrar.
pub fn bring_to_front(app_id: &str, title: &str) -> bool {
    if app_id.contains('!') {
        // App da loja: o Windows abre (ou traz para a frente) pelo identificador.
        let r = unsafe {
            CoCreateInstance::<_, IApplicationActivationManager>(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)
                .and_then(|m| m.ActivateApplication(&HSTRING::from(app_id), None, AO_NONE))
        };
        return match r {
            Ok(_) => true,
            Err(e) => {
                log::info!("player: não deu para abrir {app_id}: {e}");
                false
            }
        };
    }
    let mut s = Search { exe: exe_for(app_id), hint: title.to_lowercase(), best: None, any: None };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut s as *mut _ as isize));
    }
    let Some(hwnd) = s.best.or(s.any) else {
        log::info!("player: nenhuma janela de {} encontrada", s.exe);
        return false;
    };
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_names() {
        assert_eq!(exe_for("Chrome"), "chrome");
        assert_eq!(exe_for("Spotify.exe"), "spotify");
        assert_eq!(exe_for("308046B0AF4A39CB"), "firefox");
        assert_eq!(exe_for("C:\\Apps\\vlc.exe"), "vlc");
    }
}
