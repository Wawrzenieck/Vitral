//! Câmera e microfone em uso.
//!
//! O próprio Windows registra em `HKCU\...\CapabilityAccessManager\ConsentStore` quando
//! um app começa e para de usar a câmera ou o microfone (`LastUsedTimeStop` = 0 enquanto usa).
//! Uma thread dorme esperando o registro mudar (sem ficar consultando).

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows_core::{HSTRING, PCWSTR};

use crate::WM_APP_PRIVACY;

const BASE: &str = r"Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrivacyState {
    /// App usando a câmera (nome curto), se houver.
    pub camera: Option<String>,
    /// App usando o microfone, se houver.
    pub mic: Option<String>,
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

fn in_use(key: HKEY) -> Option<String> {
    let in_use = |k: HKEY, sub: &str| qword(k, sub, "LastUsedTimeStop") == Some(0) && qword(k, sub, "LastUsedTimeStart").unwrap_or(0) != 0;
    for sub in subkeys(key) {
        if sub == "NonPackaged" {
            let mut np = HKEY::default();
            if unsafe { RegOpenKeyExW(key, &HSTRING::from("NonPackaged"), None, KEY_READ, &mut np) }.is_ok() {
                let found = subkeys(np).into_iter().find(|s| in_use(np, s));
                unsafe {
                    let _ = RegCloseKey(np);
                }
                if let Some(s) = found {
                    return Some(app_name(&s));
                }
            }
        } else if in_use(key, &sub) {
            return Some(app_name(&sub));
        }
    }
    None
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
            camera: cam.as_ref().and_then(|w| in_use(w.key)),
            mic: mic.as_ref().and_then(|w| in_use(w.key)),
        };
        let changed = {
            let mut s = state.lock().unwrap();
            let c = *s != now;
            *s = now.clone();
            c
        };
        if changed {
            log::info!("câmera: {:?}, microfone: {:?}", now.camera, now.mic);
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_PRIVACY, WPARAM(0), LPARAM(0));
            }
        }
        let mut handles = vec![stop_event];
        handles.extend(cam.as_ref().map(|w| w.event));
        handles.extend(mic.as_ref().map(|w| w.event));
        let r = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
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

    #[test]
    fn names() {
        assert_eq!(app_name("C:#Program Files#Zoom#bin#Zoom.exe"), "Zoom");
        assert_eq!(app_name("Microsoft.WindowsCamera_8wekyb3d8bbwe"), "WindowsCamera");
        assert_eq!(app_name("MSTeams_8wekyb3d8bbwe"), "MSTeams");
    }
}
