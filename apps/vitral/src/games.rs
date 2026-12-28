//! Quem é jogo, para nunca atrapalhar um.
//!
//! Um jogo em tela cheia exclusiva perde a tela (e muitos se minimizam) quando outra janela
//! aparece, sobe ou se mexe por cima dele no mesmo monitor. Esconder, ou mexer em outro
//! monitor, não atrapalha. Medido com `crates/render/examples/jogo_de_mentira.rs`.

use std::sync::Mutex;

use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PWSTR, w};

/// Configuração: programas que o usuário marcou como jogo (nomes de arquivo separados por "|").
pub const KEY: &str = "jogos";

/// Há um jogo cobrindo este monitor agora? Então nada nosso pode aparecer nele.
pub fn covers(ours: HWND) -> Option<windows::Win32::Graphics::Gdi::HMONITOR> {
    let mon = crate::sys::covered_monitor(ours)?;
    (crate::sys::is_game_fullscreen() || is_game(unsafe { GetForegroundWindow() })).then_some(mon)
}

static LIST: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Lê a lista do usuário (ao abrir e quando ela muda).
pub fn load(value: &str) {
    if let Ok(mut l) = LIST.lock() {
        *l = parse(value);
    }
    if let Ok(mut c) = CACHE.lock() {
        c.clear();
    }
}

pub fn list() -> Vec<String> {
    LIST.lock().map(|l| l.clone()).unwrap_or_default()
}

fn parse(value: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for e in value.split('|').map(|e| e.trim().to_lowercase()) {
        if !e.is_empty() && !v.contains(&e) {
            v.push(e);
        }
    }
    v
}

/// Põe ou tira um programa da lista; devolve o texto para guardar.
pub fn toggled(exe: &str) -> String {
    let exe = exe.to_lowercase();
    let mut v = list();
    match v.iter().position(|e| *e == exe) {
        Some(i) => drop(v.remove(i)),
        None => v.push(exe),
    }
    v.join("|")
}

pub fn file_name(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Kind {
    /// É um jogo (pela lista do usuário, pelo Windows ou pela pasta da loja).
    pub game: bool,
    /// Está na lista do usuário.
    pub listed: bool,
}

/// Últimas janelas olhadas: (janela, processo, resposta).
static CACHE: Mutex<Vec<(isize, u32, Kind)>> = Mutex::new(Vec::new());

pub fn kind(h: HWND) -> Kind {
    if h.is_invalid() {
        return Kind::default();
    }
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    if pid == 0 || pid == std::process::id() {
        return Kind::default();
    }
    let key = h.0 as isize;
    if let Some(k) = CACHE.lock().ok().and_then(|c| c.iter().find(|x| x.0 == key && x.1 == pid).map(|x| x.2)) {
        return k;
    }
    // Sem permissão para ver o programa (roda como administrador): não dá para saber.
    let k = crate::apps::process_exe(pid).map_or(Kind::default(), |path| {
        let listed = list().iter().any(|e| e == file_name(&path));
        Kind { game: listed || in_store_folder(&path) || known_to_windows(&path), listed }
    });
    if let Ok(mut c) = CACHE.lock() {
        c.retain(|x| x.0 != key);
        if c.len() >= 16 {
            c.remove(0);
        }
        c.push((key, pid, k));
    }
    k
}

pub fn is_game(h: HWND) -> bool {
    kind(h).game
}

/// Pastas onde as lojas instalam jogos (caminho já em minúsculas).
fn in_store_folder(path: &str) -> bool {
    const YES: [&str; 8] = [
        "\\steamapps\\common\\",
        "\\epic games\\",
        "\\riot games\\",
        "\\xboxgames\\",
        "\\ubisoft game launcher\\games\\",
        "\\ea games\\",
        "\\gog galaxy\\games\\",
        "\\gog games\\",
    ];
    // Os programas das próprias lojas e os aplicativos vendidos nelas.
    const NO: [&str; 6] = ["\\epic games\\launcher\\", "\\riot client\\", "\\wallpaper_engine\\", "\\blender\\", "\\krita\\", "\\obs studio\\"];
    YES.iter().any(|p| path.contains(p)) && !NO.iter().any(|p| path.contains(p))
}

/// O Windows guarda os jogos que a Barra de Jogos já reconheceu.
fn known_to_windows(path: &str) -> bool {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("System\\GameConfigStore\\Children"), None, KEY_READ, &mut key).is_err() {
            return false;
        }
        let mut found = false;
        for i in 0..2000 {
            let mut name = [0u16; 64];
            let mut len = name.len() as u32;
            if RegEnumKeyExW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut len, None, None, None, None).is_err() {
                break;
            }
            let sub = HSTRING::from_wide(&name[..len as usize]);
            let mut buf = [0u16; 600];
            let mut bytes = std::mem::size_of_val(&buf) as u32;
            if RegGetValueW(key, &sub, w!("MatchedExeFullPath"), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut bytes)).is_err() {
                continue;
            }
            let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            if String::from_utf16_lossy(&buf[..n]).to_lowercase() == path {
                found = true;
                break;
            }
        }
        let _ = RegCloseKey(key);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn store_folders() {
        assert!(in_store_folder("d:\\steamlibrary\\steamapps\\common\\jogo\\jogo.exe"));
        assert!(in_store_folder("c:\\program files\\epic games\\fortnite\\x\\jogo.exe"));
        assert!(!in_store_folder("c:\\program files (x86)\\epic games\\launcher\\portal\\epicgameslauncher.exe"));
        assert!(!in_store_folder("c:\\riot games\\riot client\\riotclientservices.exe"));
        assert!(!in_store_folder("c:\\program files\\google\\chrome\\chrome.exe"));
        assert!(!in_store_folder("d:\\steam\\steamapps\\common\\blender\\blender.exe"));
    }

    #[test]
    fn the_users_list() {
        assert_eq!(parse(" Jogo.EXE |outro.exe||jogo.exe"), ["jogo.exe", "outro.exe"]);
        load("a.exe|b.exe");
        assert_eq!(toggled("B.exe"), "a.exe");
        assert_eq!(toggled("c.exe"), "a.exe|b.exe|c.exe");
        load("");
        assert_eq!(file_name("c:\\x\\y.exe"), "y.exe");
    }

    #[test]
    fn ordinary_programs_are_not_games() {
        assert!(!known_to_windows("c:\\windows\\explorer.exe"));
        assert_eq!(kind(HWND::default()), Kind::default());
    }
}
