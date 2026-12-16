//! O que o celular faz no PC: teclas, mouse, texto e área de transferência.
//! Tudo pelo SendInput comum do Windows (sem driver, sem administrador).

use windows::Win32::Foundation::{HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

const CF_UNICODETEXT: u32 = 13;

fn send(inputs: &[INPUT]) {
    unsafe {
        SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn key_input(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    // Setas, Home/End etc. são teclas "estendidas".
    if matches!(vk, VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN | VK_HOME | VK_END | VK_PRIOR | VK_NEXT | VK_DELETE | VK_LWIN | VK_SNAPSHOT) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

/// Aperta as teclas na ordem e solta na ordem inversa (atalhos).
fn chord(keys: &[VIRTUAL_KEY]) {
    let mut v: Vec<INPUT> = keys.iter().map(|&k| key_input(k, false)).collect();
    v.extend(keys.iter().rev().map(|&k| key_input(k, true)));
    send(&v);
}

pub fn key(name: &str) {
    let keys: &[VIRTUAL_KEY] = match name {
        "playpause" => &[VK_MEDIA_PLAY_PAUSE],
        "next" => &[VK_MEDIA_NEXT_TRACK],
        "prev" => &[VK_MEDIA_PREV_TRACK],
        "volup" => &[VK_VOLUME_UP],
        "voldown" => &[VK_VOLUME_DOWN],
        "mute" => &[VK_VOLUME_MUTE],
        "left" => &[VK_LEFT],
        "right" => &[VK_RIGHT],
        "up" => &[VK_UP],
        "down" => &[VK_DOWN],
        "space" => &[VK_SPACE],
        "enter" => &[VK_RETURN],
        "esc" => &[VK_ESCAPE],
        "tab" => &[VK_TAB],
        "back" => &[VK_BACK],
        "f5" => &[VK_F5],
        "desktop" => &[VK_LWIN, VK_D],
        "home" => &[VK_HOME],
        "end" => &[VK_END],
        "pgup" => &[VK_PRIOR],
        "pgdn" => &[VK_NEXT],
        "black" => &[VK_B],
        "copy" => &[VK_CONTROL, VK_C],
        "paste" => &[VK_CONTROL, VK_V],
        "cut" => &[VK_CONTROL, VK_X],
        "undo" => &[VK_CONTROL, VK_Z],
        "redo" => &[VK_CONTROL, VK_Y],
        "selectall" => &[VK_CONTROL, VK_A],
        "save" => &[VK_CONTROL, VK_S],
        "fullscreen" => &[VK_F11],
        "newtab" => &[VK_CONTROL, VK_T],
        "closetab" => &[VK_CONTROL, VK_W],
        "reopentab" => &[VK_CONTROL, VK_SHIFT, VK_T],
        "nexttab" => &[VK_CONTROL, VK_TAB],
        "zoomin" => &[VK_CONTROL, VK_OEM_PLUS],
        "zoomout" => &[VK_CONTROL, VK_OEM_MINUS],
        "print" => &[VK_LWIN, VK_SNAPSHOT],
        "taskview" => &[VK_LWIN, VK_TAB],
        "explorer" => &[VK_LWIN, VK_E],
        "snapleft" => &[VK_LWIN, VK_LEFT],
        "snapright" => &[VK_LWIN, VK_RIGHT],
        "maximize" => &[VK_LWIN, VK_UP],
        "alttab" => &[VK_MENU, VK_TAB],
        "close" => &[VK_MENU, VK_F4],
        "lock" => {
            unsafe {
                let _ = windows::Win32::System::Shutdown::LockWorkStation();
            }
            return;
        }
        _ => return,
    };
    chord(keys);
}

pub fn mouse_move(dx: i32, dy: i32) {
    let (dx, dy) = (dx.clamp(-400, 400), dy.clamp(-400, 400));
    send(&[INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dy, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE, time: 0, dwExtraInfo: 0 } },
    }]);
}

fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
    }
}

pub fn click(button: &str) {
    match button {
        "r" => send(&[mouse(MOUSEEVENTF_RIGHTDOWN, 0), mouse(MOUSEEVENTF_RIGHTUP, 0)]),
        "m" => send(&[mouse(MOUSEEVENTF_MIDDLEDOWN, 0), mouse(MOUSEEVENTF_MIDDLEUP, 0)]),
        "d" => send(&[
            mouse(MOUSEEVENTF_LEFTDOWN, 0),
            mouse(MOUSEEVENTF_LEFTUP, 0),
            mouse(MOUSEEVENTF_LEFTDOWN, 0),
            mouse(MOUSEEVENTF_LEFTUP, 0),
        ]),
        _ => send(&[mouse(MOUSEEVENTF_LEFTDOWN, 0), mouse(MOUSEEVENTF_LEFTUP, 0)]),
    }
}

pub fn scroll(dy: i32) {
    send(&[mouse(MOUSEEVENTF_WHEEL, (-dy * 4).clamp(-1200, 1200))]);
}

/// Rolagem para os lados (dois dedos deslizando na horizontal).
pub fn hscroll(dx: i32) {
    if dx != 0 {
        send(&[mouse(MOUSEEVENTF_HWHEEL, (dx * 4).clamp(-1200, 1200))]);
    }
}

/// Digita o texto como se fosse no teclado (qualquer idioma, inclusive emoji).
pub fn type_text(s: &str) {
    let mut v = Vec::new();
    for unit in s.chars().take(2000).collect::<String>().encode_utf16() {
        if unit == '\n' as u16 {
            v.push(key_input(VK_RETURN, false));
            v.push(key_input(VK_RETURN, true));
            continue;
        }
        for up in [false, true] {
            v.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VIRTUAL_KEY(0),
                        wScan: unit,
                        dwFlags: if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE },
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
    }
    send(&v);
}

pub fn set_clipboard(s: &str) -> bool {
    let wide: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        if OpenClipboard(None).is_err() {
            return false;
        }
        let ok = (|| {
            EmptyClipboard().ok()?;
            let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2).ok()?;
            let p = GlobalLock(mem) as *mut u16;
            if p.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
            let _ = GlobalUnlock(mem);
            SetClipboardData(CF_UNICODETEXT, Some(HANDLE(mem.0))).ok()?;
            Some(())
        })()
        .is_some();
        let _ = CloseClipboard();
        ok
    }
}

pub fn clipboard() -> Option<String> {
    unsafe {
        OpenClipboard(None).ok()?;
        let text = (|| {
            let h = GetClipboardData(CF_UNICODETEXT).ok()?;
            let mem = HGLOBAL(h.0);
            let p = GlobalLock(mem) as *const u16;
            if p.is_null() {
                return None;
            }
            let mut n = 0;
            while *p.add(n) != 0 && n < 100_000 {
                n += 1;
            }
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(mem);
            Some(s)
        })();
        let _ = CloseClipboard();
        text
    }
}

pub fn computer_name() -> String {
    let mut buf = [0u16; 64];
    let mut n = buf.len() as u32;
    unsafe {
        if windows::Win32::System::WindowsProgramming::GetComputerNameW(Some(windows_core::PWSTR(buf.as_mut_ptr())), &mut n).is_ok() {
            return String::from_utf16_lossy(&buf[..n as usize]);
        }
    }
    "PC".into()
}
