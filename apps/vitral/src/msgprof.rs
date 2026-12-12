//! Perfil de mensagens (só com a variável `VITRAL_PERFIL=1`): conta o que acorda a thread da
//! interface (mensagem, classe da janela e, nos temporizadores, o número) e escreve no registro
//! os mais frequentes a cada 60 s. Serve para achar o que gasta CPU com o PC parado.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;

type Key = (u32, usize, String);

thread_local! {
    static COUNTS: RefCell<(Instant, HashMap<Key, u32>)> = RefCell::new((Instant::now(), HashMap::new()));
}

pub fn start() {
    if std::env::var("VITRAL_PERFIL").ok().as_deref() != Some("1") {
        return;
    }
    unsafe {
        let _ = SetWindowsHookExW(WH_GETMESSAGE, Some(hook), None, GetCurrentThreadId());
    }
    log::info!("perfil de mensagens ligado (VITRAL_PERFIL=1)");
}

fn class(h: HWND) -> String {
    if h.is_invalid() {
        return "(thread)".into();
    }
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 && wp.0 == PM_REMOVE.0 as usize {
            let m = &*(lp.0 as *const MSG);
            let key = (m.message, if m.message == WM_TIMER { m.wParam.0 } else { 0 }, class(m.hwnd));
            COUNTS.with(|c| {
                let mut c = c.borrow_mut();
                *c.1.entry(key).or_default() += 1;
                if c.0.elapsed().as_secs() >= 60 {
                    let mut v: Vec<(Key, u32)> = c.1.drain().collect();
                    v.sort_by(|a, b| b.1.cmp(&a.1));
                    let top: Vec<String> = v
                        .iter()
                        .take(12)
                        .map(|((msg, t, cls), n)| format!("{n}x 0x{msg:04X}{} {cls}", if *msg == WM_TIMER { format!(" t{t}") } else { String::new() }))
                        .collect();
                    log::info!("perfil 60 s: {}", top.join(" | "));
                    c.0 = Instant::now();
                }
            });
        }
        CallNextHookEx(None, code, wp, lp)
    }
}
