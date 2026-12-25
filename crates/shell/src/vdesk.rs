//! Áreas de trabalho virtuais: quantas existem e qual está aberta.
//!
//! O Windows não tem API pública para isso. Lemos o que o próprio Explorer grava no registro
//! (só leitura) e trocamos de área com o atalho oficial Ctrl+Win+←/→. Se o formato mudar numa
//! atualização, a função só deixa de aparecer: nada trava.

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegGetValueW};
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

fn text(key: &str, value: &str) -> Option<String> {
    let (k, v) = (HSTRING::from(key), HSTRING::from(value));
    unsafe {
        let mut buf = [0u16; 260];
        let mut n = (buf.len() * 2) as u32;
        if RegGetValueW(HKEY_CURRENT_USER, &k, &v, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut n)) != ERROR_SUCCESS {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len])).filter(|s| !s.trim().is_empty())
    }
}

/// GUID (16 bytes como o Windows grava) no formato {XXXXXXXX-XXXX-...}.
fn guid(b: &[u8]) -> String {
    let d1 = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    let d2 = u16::from_le_bytes([b[4], b[5]]);
    let d3 = u16::from_le_bytes([b[6], b[7]]);
    format!(
        "{{{d1:08X}-{d2:04X}-{d3:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}

/// Nome de cada área, na ordem (vazio quando o usuário não deu nome). O nome é o mesmo que
/// aparece na Visão de Tarefas do Windows (Win+Tab → clicar no nome da área).
pub fn names() -> Vec<String> {
    let Some(ids) = binary(&format!(r"{BASE}\VirtualDesktops"), "VirtualDesktopIDs") else { return Vec::new() };
    ids.chunks_exact(16)
        .map(|c| text(&format!(r"{BASE}\VirtualDesktops\Desktops\{}", guid(c)), "Name").unwrap_or_default())
        .collect()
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

/// Vai para a área `target` (0 = primeira), esperando o usuário soltar as teclas do atalho
/// que pediu a troca (senão o Windows veria Ctrl+Alt+Win+seta e ignoraria). Roda num thread
/// próprio para não segurar a interface.
pub fn go_to(target: usize) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU, VK_RWIN, VK_SHIFT};
    let _ = std::thread::Builder::new().name("area".into()).stack_size(64 * 1024).spawn(move || {
        for _ in 0..40 {
            let held = [VK_MENU, VK_LWIN, VK_RWIN, VK_CONTROL, VK_SHIFT].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } as u16 & 0x8000 != 0);
            if !held {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(25));
        }
        let st = state();
        log::info!("área de trabalho: ir para {} (agora {:?})", target + 1, st.map(|(n, c)| (c + 1, n)));
        if let Some((n, cur)) = st {
            if target < n && target != cur {
                switch(target as i32 - cur as i32);
            }
        }
    });
}

/// Cria uma área nova e vai para ela (Ctrl+Win+D, o atalho do próprio Windows).
pub fn create() {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_D;
    let seq = [key(VK_CONTROL, false), key(VK_LWIN, false), key(VK_D, false), key(VK_D, true), key(VK_LWIN, true), key(VK_CONTROL, true)];
    unsafe {
        SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Abre a Visão de Tarefas (Win+Tab), onde as áreas são criadas e renomeadas.
pub fn open_task_view() {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_TAB;
    let seq = [key(VK_LWIN, false), key(VK_TAB, false), key(VK_TAB, true), key(VK_LWIN, true)];
    unsafe {
        SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Abre o painel "Conectar"/"Projetar" do Windows (Win+K): transmitir a tela para TVs e monitores sem fio.
pub fn open_cast() {
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_K;
    let seq = [key(VK_LWIN, false), key(VK_K, false), key(VK_K, true), key(VK_LWIN, true)];
    unsafe {
        SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
    }
}

/// Abre o menu Iniciar do Windows (tecla Windows).
pub fn open_start() {
    let seq = [key(VK_LWIN, false), key(VK_LWIN, true)];
    unsafe {
        SendInput(&seq, std::mem::size_of::<INPUT>() as i32);
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn guid_no_formato_do_registro() {
        let b = [0x78, 0x56, 0x34, 0x12, 0xBC, 0x9A, 0xF0, 0xDE, 1, 2, 3, 4, 5, 6, 7, 8];
        assert_eq!(super::guid(&b), "{12345678-9ABC-DEF0-0102-030405060708}");
    }
}
