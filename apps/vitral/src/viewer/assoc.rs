//! Pôr o Vitral na lista de programas que abrem imagens. O Windows não deixa nenhum programa se
//! escolher sozinho: aqui ele só se apresenta (chaves do usuário, sem administrador) e abre a tela
//! certa das Configurações, onde a pessoa escolhe.

use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows_core::{HSTRING, PCWSTR};

/// Nome do registro em "Programas padrão".
const APP: &str = "Vitral";
const PROG: &str = "Vitral.Imagem";
const CAPABILITIES: &str = "Software\\Vitral\\Capabilities";

fn create(path: &str) -> Option<HKEY> {
    let mut k = HKEY::default();
    let ok = unsafe { RegCreateKeyExW(HKEY_CURRENT_USER, &HSTRING::from(path), None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut k, None).is_ok() };
    ok.then_some(k)
}

fn set(path: &str, values: &[(&str, &str)]) -> bool {
    let Some(k) = create(path) else { return false };
    let mut ok = true;
    for (name, value) in values {
        let wide: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
        let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2) };
        let name = HSTRING::from(*name);
        ok &= unsafe { RegSetValueExW(k, if name.is_empty() { PCWSTR::null() } else { PCWSTR(name.as_ptr()) }, None, REG_SZ, Some(bytes)).is_ok() };
    }
    unsafe {
        let _ = RegCloseKey(k);
    }
    ok
}

/// Os tipos que o Vitral oferece abrir: os que ele abre sozinho e os que dependem das extensões da
/// Microsoft (com elas, abrem também).
fn types() -> impl Iterator<Item = String> {
    vitral_convert::photo::extensions().filter(|e| !matches!(*e, "pbm" | "pgm" | "ppm" | "pnm" | "pam" | "vda")).map(|e| format!(".{e}"))
}

/// Já está na lista, apontando para este programa?
pub fn registered() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    read(&format!("Software\\Classes\\{PROG}\\shell\\open\\command"), "").is_some_and(|c| c.to_lowercase().contains(&exe.display().to_string().to_lowercase()))
}

fn read(path: &str, name: &str) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut size = std::mem::size_of_val(&buf) as u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(path), &HSTRING::from(name), RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut size)).ok().ok()?;
    }
    let n = buf.iter().position(|c| *c == 0)?;
    Some(String::from_utf16_lossy(&buf[..n]))
}

/// O Vitral é quem abre este tipo hoje?
pub fn is_default(ext: &str) -> bool {
    read(&format!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\FileExts\\.{ext}\\UserChoice"), "ProgId").is_some_and(|p| p == PROG)
}

/// Apresenta o Vitral ao Windows como visualizador de imagens.
pub fn register() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let exe = exe.display().to_string();
    let name = vitral_core::i18n::tr("Vitral (fotos)").into_owned();
    let about = vitral_core::i18n::tr("Ver e editar fotos").into_owned();
    let kind = vitral_core::i18n::tr("Imagem").into_owned();
    let open = format!("\"{exe}\" --ver \"%1\"");
    let icon = format!("\"{exe}\",0");
    let class = format!("Software\\Classes\\{PROG}");
    let mut ok = set(&class, &[("", &kind), ("FriendlyTypeName", &kind)]);
    ok &= set(&format!("{class}\\DefaultIcon"), &[("", &icon)]);
    ok &= set(&format!("{class}\\shell\\open"), &[("FriendlyAppName", &name)]);
    ok &= set(&format!("{class}\\shell\\open\\command"), &[("", &open)]);
    // "Abrir com" do botão direito.
    let app = "Software\\Classes\\Applications\\vitral.exe";
    ok &= set(app, &[("FriendlyAppName", &name)]);
    ok &= set(&format!("{app}\\shell\\open\\command"), &[("", &open)]);
    let list: Vec<String> = types().collect();
    let empty: Vec<(&str, &str)> = list.iter().map(|e| (e.as_str(), "")).collect();
    ok &= set(&format!("{app}\\SupportedTypes"), &empty);
    // Tela "Aplicativos padrão".
    ok &= set(CAPABILITIES, &[("ApplicationName", &name), ("ApplicationDescription", &about), ("ApplicationIcon", &icon)]);
    let all: Vec<(&str, &str)> = list.iter().map(|e| (e.as_str(), PROG)).collect();
    ok &= set(&format!("{CAPABILITIES}\\FileAssociations"), &all);
    ok &= set("Software\\RegisteredApplications", &[(APP, CAPABILITIES)]);
    for e in &list {
        ok &= set(&format!("Software\\Classes\\{e}\\OpenWithProgids"), &[(PROG, "")]);
    }
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    if !ok {
        log::warn!("visualizador: o Windows não aceitou o registro inteiro");
    }
    ok
}

/// O Vitral mudou de pasta: a lista do Windows ainda apontaria para o programa antigo.
pub fn refresh() {
    if read(&format!("Software\\Classes\\{PROG}\\shell\\open\\command"), "").is_some() && !registered() {
        log::info!("visualizador: o Vitral mudou de pasta; atualizando o \"Abrir com\"");
        register();
    }
}

/// Tira o Vitral da lista (nada mais do Windows muda; a escolha volta a ser perguntada).
pub fn unregister() {
    unsafe {
        for k in [format!("Software\\Classes\\{PROG}"), "Software\\Classes\\Applications\\vitral.exe".into(), CAPABILITIES.into()] {
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(k));
        }
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from("Software\\RegisteredApplications"), &HSTRING::from(APP));
        for e in types() {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(format!("Software\\Classes\\{e}\\OpenWithProgids")), &HSTRING::from(PROG));
        }
        SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
    }
}

/// A tela do Windows onde se escolhe o programa padrão. No Windows 11 ela já abre no Vitral.
pub fn open_settings() {
    let eleven = vitral_core::winver::get().is_win11();
    let page = if eleven { format!("ms-settings:defaultapps?registeredAppUser={APP}") } else { "ms-settings:defaultapps".to_string() };
    crate::apps::shell_async("open", page, String::new(), |_| {});
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O registro inteiro num canto de teste: o do usuário não é tocado.
    #[test]
    fn enters_and_leaves_the_list_cleanly() {
        let spot = format!("Software\\VitralTeste-{}", std::process::id());
        let k = create(&spot).unwrap();
        // Só vale dentro deste processo, enquanto o teste roda.
        unsafe { RegOverridePredefKey(HKEY_CURRENT_USER, Some(k)).ok().unwrap() };
        let before = registered();
        // Quem nunca pôs o Vitral na lista continua fora dela.
        refresh();
        let untouched = !registered();
        let ok = register();
        let (now, jpg) = (registered(), read(&format!("{CAPABILITIES}\\FileAssociations"), ".jpg"));
        let cmd = read(&format!("Software\\Classes\\{PROG}\\shell\\open\\command"), "");
        let with = read("Software\\Classes\\.png\\OpenWithProgids", PROG);
        // Como se o Vitral tivesse mudado de pasta.
        let command = format!("Software\\Classes\\{PROG}\\shell\\open\\command");
        set(&command, &[("", "\"D:\\Antiga\\vitral.exe\" --ver \"%1\"")]);
        let stale = !registered();
        refresh();
        let fixed = registered();
        unregister();
        let (after, gone) = (registered(), read("Software\\Classes\\.png\\OpenWithProgids", PROG));
        let left = read("Software\\RegisteredApplications", APP);
        unsafe {
            RegOverridePredefKey(HKEY_CURRENT_USER, None).ok().unwrap();
            let _ = RegCloseKey(k);
            let _ = RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&spot));
        }
        assert!(untouched && stale && fixed);
        assert!(!before && ok && now && !after);
        assert_eq!(jpg.as_deref(), Some(PROG));
        assert!(cmd.unwrap().ends_with("--ver \"%1\""));
        assert_eq!(with.as_deref(), Some(""));
        assert!(gone.is_none() && left.is_none());
    }

    #[test]
    fn offers_the_usual_types() {
        let t: Vec<String> = types().collect();
        for e in [".jpg", ".png", ".webp", ".heic", ".psd", ".svg", ".nef"] {
            assert!(t.iter().any(|x| x == e), "{e}");
        }
        assert!(t.iter().all(|e| e.starts_with('.') && e.len() > 2));
    }
}
