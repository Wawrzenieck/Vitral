//! Câmera e microfone em uso.
//!
//! O próprio Windows registra em `HKCU\...\CapabilityAccessManager\ConsentStore` quando
//! um app começa e para de usar a câmera ou o microfone (`LastUsedTimeStop` = 0 enquanto usa).
//! Uma thread dorme esperando o registro mudar (sem ficar consultando).

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::Storage::Packaging::Appx::GetPackageFamilyName;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, SetEvent, WaitForMultipleObjects};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows_core::{HSTRING, PCWSTR, PWSTR};

use crate::WM_APP_PRIVACY;

const BASE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrivacyState {
    /// App usando a câmera (nome curto), se houver.
    pub camera: Option<String>,
    /// Apps usando o microfone, o que começou por último primeiro: (nome curto, caminho do
    /// programa ou nome do pacote).
    pub mics: Vec<(String, String)>,
}

impl PrivacyState {
    /// O app que começou a usar o microfone por último, se houver.
    pub fn mic(&self) -> Option<&str> {
        self.mics.first().map(|m| m.0.as_str())
    }
}

pub struct PrivacyWatcher {
    state: Arc<Mutex<PrivacyState>>,
    stop: Arc<AtomicBool>,
    stop_event: HANDLE,
    thread: Option<JoinHandle<()>>,
}

unsafe impl Send for PrivacyWatcher {}

impl PrivacyWatcher {
    pub fn start(hwnd: HWND) -> windows_core::Result<Self> {
        let stop_event = unsafe { CreateEventW(None, true, false, PCWSTR::null())? };
        let state = Arc::new(Mutex::new(PrivacyState::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let (st, sp, ev, h) = (state.clone(), stop.clone(), stop_event.0 as isize, hwnd.0 as isize);
        let thread = std::thread::Builder::new()
            .name("vitral-camera-mic".into())
            .stack_size(128 * 1024)
            .spawn(move || run(st, sp, HANDLE(ev as *mut _), h))
            .ok();
        Ok(Self { state, stop, stop_event, thread })
    }

    pub fn state(&self) -> PrivacyState {
        self.state.lock().unwrap().clone()
    }
}

impl Drop for PrivacyWatcher {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        unsafe {
            let _ = SetEvent(self.stop_event);
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
        unsafe {
            let _ = CloseHandle(self.stop_event);
        }
    }
}

struct Watched {
    key: HKEY,
    event: HANDLE,
}

impl Watched {
    fn open(name: &str) -> Option<Self> {
        let mut key = HKEY::default();
        let path = HSTRING::from(format!("{BASE}{name}"));
        unsafe {
            if RegOpenKeyExW(HKEY_CURRENT_USER, &path, None, KEY_READ | KEY_NOTIFY, &mut key).is_err() {
                return None;
            }
            let event = CreateEventW(None, false, false, PCWSTR::null()).ok()?;
            let w = Self { key, event };
            w.arm();
            Some(w)
        }
    }

    fn arm(&self) {
        unsafe {
            let _ = RegNotifyChangeKeyValue(
                self.key,
                true,
                REG_NOTIFY_CHANGE_LAST_SET | REG_NOTIFY_CHANGE_NAME,
                Some(self.event),
                true,
            );
        }
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        unsafe {
            let _ = RegCloseKey(self.key);
            let _ = CloseHandle(self.event);
        }
    }
}

fn subkeys(key: HKEY) -> Vec<String> {
    let mut out = Vec::new();
    let mut buf = [0u16; 512];
    for i in 0.. {
        let mut len = buf.len() as u32;
        let r = unsafe {
            RegEnumKeyExW(key, i, Some(windows_core::PWSTR(buf.as_mut_ptr())), &mut len, None, None, None, None)
        };
        if r.is_err() {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    out
}

fn qword(key: HKEY, sub: &str, value: &str) -> Option<u64> {
    let mut v = 0u64;
    let mut size = 8u32;
    let r = unsafe {
        RegGetValueW(
            key,
            &HSTRING::from(sub),
            &HSTRING::from(value),
            RRF_RT_QWORD,
            None,
            Some(&mut v as *mut u64 as *mut _),
            Some(&mut size),
        )
    };
    r.is_ok().then_some(v)
}

/// Nome curto do app a partir do nome da chave (caminho com '#' ou nome do pacote).
pub fn app_name(sub: &str) -> String {
    let last = sub.rsplit('#').next().unwrap_or(sub);
    let last = last.split('_').next().unwrap_or(last);
    let name = last.strip_suffix(".exe").or_else(|| last.strip_suffix(".EXE")).unwrap_or(last);
    let name = name.rsplit('.').next().filter(|_| !sub.contains('#')).unwrap_or(name);
    name.to_string()
}

/// Caminho do programa a partir do nome da chave ('#' no lugar das barras).
fn exe_path(sub: &str) -> String {
    sub.replace('#', "\\")
}

/// O programa (caminho completo, ou nome do pacote da loja) está mesmo aberto? O registro pode
/// dizer "em uso" para sempre quando o app ou o PC caiu no meio do uso.
fn running(id: &str, packaged: bool) -> bool {
    let want = id.to_lowercase();
    let file = want.rsplit('\\').next().unwrap_or(&want).to_string();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return true };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more && !found {
            let end = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            if packaged {
                found = family_of(e.th32ProcessID).is_some_and(|f| f.to_lowercase() == want);
            } else if String::from_utf16_lossy(&e.szExeFile[..end]).to_lowercase() == file {
                // Mesmo nome de arquivo: basta (nem todo processo deixa ler o caminho).
                found = true;
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        found
    }
}

/// Pacote da loja de um processo.
fn family_of(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 128];
        let mut len = buf.len() as u32;
        let r = GetPackageFamilyName(h, &mut len, Some(PWSTR(buf.as_mut_ptr())));
        let _ = CloseHandle(h);
        (r.is_ok() && len > 1).then(|| String::from_utf16_lossy(&buf[..len as usize - 1]))
    }
}

/// Quem está usando agora, o mais recente primeiro: (nome curto, caminho ou pacote). São todos,
/// e não só um: um programa que nunca larga o microfone (placa de som virtual, ditado) não pode
/// esconder os outros.
fn in_use(key: HKEY) -> Vec<(String, String)> {
    // Começo do uso, se ainda não terminou.
    let since = |k: HKEY, sub: &str| (qword(k, sub, "LastUsedTimeStop") == Some(0)).then(|| qword(k, sub, "LastUsedTimeStart").unwrap_or(0)).filter(|t| *t != 0);
    let mut out: Vec<(u64, String, String)> = Vec::new();
    for sub in subkeys(key) {
        if sub == "NonPackaged" {
            let mut np = HKEY::default();
            if unsafe { RegOpenKeyExW(key, &HSTRING::from("NonPackaged"), None, KEY_READ, &mut np) }.is_ok() {
                for s in subkeys(np) {
                    if let Some(t) = since(np, &s).filter(|_| running(&exe_path(&s), false)) {
                        out.push((t, app_name(&s), exe_path(&s)));
                    }
                }
                unsafe {
                    let _ = RegCloseKey(np);
                }
            }
        } else if let Some(t) = since(key, &sub).filter(|_| running(&sub, true)) {
            out.push((t, app_name(&sub), sub));
        }
    }
    newest_first(out)
}

fn newest_first(mut v: Vec<(u64, String, String)>) -> Vec<(String, String)> {
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|(_, name, id)| (name, id)).collect()
}

fn run(state: Arc<Mutex<PrivacyState>>, stop: Arc<AtomicBool>, stop_event: HANDLE, hwnd: isize) {
    let cam = Watched::open("webcam");
    let mic = Watched::open("microphone");
    if cam.is_none() && mic.is_none() {
        log::info!("câmera/microfone: registro indisponível; indicadores desligados");
        return;
    }
    loop {
        let now = PrivacyState {
            camera: cam.as_ref().and_then(|w| in_use(w.key).into_iter().next()).map(|c| c.0),
            mics: mic.as_ref().map(|w| in_use(w.key)).unwrap_or_default(),
        };
        let changed = {
            let mut s = state.lock().unwrap();
            let c = *s != now;
            *s = now.clone();
            c
        };
        if changed {
            log::info!("câmera: {:?}, microfone: {:?}", now.camera, now.mics.iter().map(|m| m.0.as_str()).collect::<Vec<_>>());
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_PRIVACY, WPARAM(0), LPARAM(0));
            }
        }
        let mut handles = vec![stop_event];
        handles.extend(cam.as_ref().map(|w| w.event));
        handles.extend(mic.as_ref().map(|w| w.event));
        // Em uso: confere de vez em quando se o app não caiu sem avisar. Sem uso: dorme.
        let wait = if now.camera.is_some() || !now.mics.is_empty() { 15_000 } else { INFINITE };
        let r = unsafe { WaitForMultipleObjects(&handles, false, wait) };
        if stop.load(Relaxed) || r == WAIT_OBJECT_0 {
            break;
        }
        // Rearma as duas (o aviso vale uma vez só).
        cam.as_ref().map(|w| w.arm());
        mic.as_ref().map(|w| w.arm());
        // Junta mudanças seguidas (o Windows escreve início e fim separados).
        std::thread::sleep(std::time::Duration::from_millis(150));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Programa que caiu usando o microfone: o registro diz "em uso", mas ele não está aberto.
    #[test]
    fn dead_apps_do_not_count() {
        let me = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        assert!(running(&me, false));
        assert!(!running("C:\\Teste\\nao-existe-mesmo.exe", false));
        assert!(!running("Empresa.AppQueNaoExiste_123456789abcd", true));
        assert_eq!(exe_path("C:#Program Files#Zoom#bin#Zoom.exe"), "C:\\Program Files\\Zoom\\bin\\Zoom.exe");
    }

    #[test]
    fn newest_mic_user_comes_first() {
        let v = [(5, "Voz", "a"), (9, "Zoom", "b"), (7, "OBS", "c")].map(|(t, n, i)| (t, n.to_string(), i.to_string())).to_vec();
        let mics = newest_first(v);
        assert_eq!(mics.iter().map(|m| m.0.as_str()).collect::<Vec<_>>(), ["Zoom", "OBS", "Voz"]);
        assert_eq!(PrivacyState { camera: None, mics }.mic(), Some("Zoom"));
    }

    #[test]
    fn names() {
        assert_eq!(app_name("C:#Program Files#Zoom#bin#Zoom.exe"), "Zoom");
        assert_eq!(app_name("Microsoft.WindowsCamera_8wekyb3d8bbwe"), "WindowsCamera");
        assert_eq!(app_name("MSTeams_8wekyb3d8bbwe"), "MSTeams");
    }
}
