//! "Abrir com o Windows": um valor em `HKCU\...\CurrentVersion\Run` (só do usuário, sem admin).
//!
//! Também respeita a aba "Inicializar" do Gerenciador de Tarefas: se o usuário desativar o
//! Vitral por lá, o Windows grava isso em `StartupApproved\Run` e nós tratamos como desligado.

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};
use windows_core::{PCWSTR, w};

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const NAME: PCWSTR = w!("Vitral");

/// Comando gravado: o próprio executável, entre aspas, com a marca de início automático.
fn command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\" --inicio", exe.display()))
}

fn read_run() -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, RUN, NAME, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut size))
    };
    if r != ERROR_SUCCESS {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// Desativado na aba "Inicializar" do Gerenciador de Tarefas?
pub fn blocked_by_task_manager() -> bool {
    let mut buf = [0u8; 12];
    let mut size = buf.len() as u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, APPROVED, NAME, RRF_RT_REG_BINARY, None, Some(buf.as_mut_ptr().cast()), Some(&mut size))
    };
    // Primeiro byte par (02, 06) = ativado; ímpar (03, 07) = desativado.
    r == ERROR_SUCCESS && size > 0 && buf[0] & 1 == 1
}

/// Liga ou desliga. Ao ligar, também tira o bloqueio do Gerenciador de Tarefas.
pub fn set(on: bool) -> windows_core::Result<()> {
    unsafe {
        if on {
            let cmd = command().ok_or_else(|| windows_core::Error::new(windows::Win32::Foundation::E_FAIL, "caminho do programa desconhecido"))?;
            let wide: Vec<u16> = cmd.encode_utf16().chain(std::iter::once(0)).collect();
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN, NAME, REG_SZ.0, Some(wide.as_ptr().cast()), (wide.len() * 2) as u32).ok()?;
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME);
        } else {
            let r = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
            if r != ERROR_SUCCESS && r != windows::Win32::Foundation::ERROR_FILE_NOT_FOUND {
                r.ok()?;
            }
        }
    }
    Ok(())
}

/// Deixa o registro igual à configuração. Corrige o caminho se o programa mudou de pasta.
pub fn sync(on: bool) {
    let want = if on { command() } else { None };
    if read_run() == want {
        return;
    }
    match set(on) {
        Ok(()) => log::info!("abrir com o Windows: {}", if on { "ligado" } else { "desligado" }),
        Err(e) => log::warn!("não deu para mudar \"abrir com o Windows\": {e}"),
    }
}

