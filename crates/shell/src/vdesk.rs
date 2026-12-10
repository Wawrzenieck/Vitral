//! Áreas de trabalho virtuais: quantas existem e qual está aberta.
//!
//! O Windows não tem API pública para isso. Lemos o que o próprio Explorer grava no registro
//! (só leitura) e trocamos de área com o atalho oficial Ctrl+Win+←/→. Se o formato mudar numa
//! atualização, a função só deixa de aparecer: nada trava.

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RegGetValueW};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY,
    VK_CONTROL, VK_LEFT, VK_LWIN, VK_RIGHT,
};
use windows_core::HSTRING;

fn binary(key: &str, value: &str) -> Option<Vec<u8>> {
    let (k, v) = (HSTRING::from(key), HSTRING::from(value));
    unsafe {
        let mut n = 0u32;
        if RegGetValueW(HKEY_CURRENT_USER, &k, &v, RRF_RT_REG_BINARY, None, None, Some(&mut n)) != ERROR_SUCCESS || n == 0 {
            return None;
        }
        let mut buf = vec![0u8; n as usize];
        if RegGetValueW(HKEY_CURRENT_USER, &k, &v, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut n)) != ERROR_SUCCESS {
            return None;
        }
        buf.truncate(n as usize);
        Some(buf)
    }
}

const BASE: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer";

/// (quantidade, índice da atual). None se só existe uma área ou não deu para ler.
pub fn state() -> Option<(usize, usize)> {
    let ids = binary(&format!(r"{BASE}\VirtualDesktops"), "VirtualDesktopIDs")?;
    let count = ids.len() / 16;
    if count < 2 {
        return None;
    }
    // Windows 11 guarda a atual aqui; o 10 guarda por sessão.
    let cur = binary(&format!(r"{BASE}\VirtualDesktops"), "CurrentVirtualDesktop").or_else(|| {
        let mut sid = 0u32;
        unsafe { ProcessIdToSessionId(std::process::id(), &mut sid).ok()? };
        binary(&format!(r"{BASE}\SessionInfo\{sid}\VirtualDesktops"), "CurrentVirtualDesktop")
    })?;
    let idx = ids.chunks_exact(16).position(|c| cur.len() >= 16 && c == &cur[..16]).unwrap_or(0);
    Some((count, idx))
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    let mut flags = if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) };
    if vk == VK_LEFT || vk == VK_RIGHT || vk == VK_LWIN {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, ..Default::default() } } }
}

/// Anda `delta` áreas (negativo = para a esquerda) com Ctrl+Win+setas.
pub fn switch(delta: i32) {
    let arrow = if delta < 0 { VK_LEFT } else { VK_RIGHT };
    for _ in 0..delta.unsigned_abs() {
        let seq = [key(VK_CONTROL, false), key(VK_LWIN, false), key(arrow, false), key(arrow, true), key(VK_LWIN, true), key(VK_CONTROL, true)];
        unsafe {
            SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
        }
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
}

/// Abre o menu Iniciar do Windows (tecla Windows).
pub fn open_start() {
    let seq = [key(VK_LWIN, false), key(VK_LWIN, true)];
    unsafe {
        SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
    }
}
