//! Redes Wi-Fi por perto e conexão, pela API do Windows (`wlanapi.dll`).
//!
//! Só trabalha quando o painel de redes está aberto: a DLL é carregada na hora e solta no fim
//! de cada chamada, então a função não custa memória parada. As chamadas demoram: use fora da
//! interface.
//!
//! No Windows 11 24H2 em diante, ver as redes por perto depende da permissão de Localização
//! (as redes dizem onde o PC está). Sem ela, o Windows responde "acesso negado" e a lista vira
//! [`Listing::NeedsLocation`].
//!
//! A senha digitada vai direto para o perfil do próprio Windows; nunca é gravada nem escrita no
//! registro do Vitral.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, FreeLibrary, HANDLE, HMODULE};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows_core::{GUID, HSTRING, PCSTR, s, w};

/// Tipo de segurança da rede (só o que o painel precisa saber).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Security {
    Open,
    /// Rede aberta com criptografia (Wi-Fi Enhanced Open).
    Owe,
    Wpa,
    Wpa2,
    Wpa3,
    /// Empresa, WEP e outras: quem conecta é o Windows.
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    pub ssid: String,
    /// O nome em bytes, como a rede o anuncia (nem todo nome é UTF-8).
    pub raw: Vec<u8>,
    /// Sinal de 0 a 100.
    pub signal: u8,
    pub security: Security,
    pub connected: bool,
    /// Perfil salvo no Windows (já conhece a senha).
    pub profile: Option<String>,
    interface: GUID,
}

impl Network {
    /// Rede inventada, para as demonstrações.
    pub fn sample(ssid: &str, signal: u8, security: Security, connected: bool, saved: bool) -> Self {
        Self { ssid: ssid.into(), raw: ssid.as_bytes().to_vec(), signal, security, connected, profile: saved.then(|| ssid.into()), interface: GUID::zeroed() }
    }

    /// Dá para digitar a senha aqui mesmo?
    pub fn takes_password(&self) -> bool {
        matches!(self.security, Security::Wpa | Security::Wpa2 | Security::Wpa3)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Listing {
    Networks(Vec<Network>),
    /// O Windows só mostra as redes com a Localização ligada.
    NeedsLocation,
    NoAdapter,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    /// Não conectou (o motivo mais comum é a senha errada).
    NotConnected,
    /// O Windows recusou o pedido.
    Refused(u32),
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Ssid {
    len: u32,
    bytes: [u8; 32],
}

/// `WLAN_AVAILABLE_NETWORK`.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawNetwork {
    profile: [u16; 256],
    ssid: Ssid,
    bss_type: i32,
    bssids: u32,
    connectable: i32,
    reason: u32,
    phy_count: u32,
    phy: [i32; 8],
    more_phy: i32,
    quality: u32,
    secured: i32,
    auth: i32,
    cipher: i32,
    flags: u32,
    reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RawInterface {
    guid: GUID,
    description: [u16; 256],
    state: i32,
}

/// Cabeçalho das listas do Windows: quantidade, índice e, em seguida, os itens.
#[repr(C)]
struct RawList {
    count: u32,
    index: u32,
}

/// `WLAN_CONNECTION_PARAMETERS`.
#[repr(C)]
struct RawConnect {
    mode: i32,
    profile: *const u16,
    ssid: *const Ssid,
    bssids: *const c_void,
    bss_type: i32,
    flags: u32,
}

const FLAG_CONNECTED: u32 = 1;
const BSS_INFRASTRUCTURE: i32 = 1;
const MODE_PROFILE: i32 = 0;
const PROFILE_USER: u32 = 2;

type FnOpen = unsafe extern "system" fn(u32, *const c_void, *mut u32, *mut HANDLE) -> u32;
type FnClose = unsafe extern "system" fn(HANDLE, *const c_void) -> u32;
type FnEnum = unsafe extern "system" fn(HANDLE, *const c_void, *mut *mut RawList) -> u32;
type FnList = unsafe extern "system" fn(HANDLE, *const GUID, u32, *const c_void, *mut *mut RawList) -> u32;
type FnFree = unsafe extern "system" fn(*const c_void);
type FnScan = unsafe extern "system" fn(HANDLE, *const GUID, *const Ssid, *const c_void, *const c_void) -> u32;
type FnConnect = unsafe extern "system" fn(HANDLE, *const GUID, *const RawConnect, *const c_void) -> u32;
type FnDisconnect = unsafe extern "system" fn(HANDLE, *const GUID, *const c_void) -> u32;
type FnSetProfile = unsafe extern "system" fn(HANDLE, *const GUID, u32, *const u16, *const u16, i32, *const c_void, *mut u32) -> u32;
type FnDelProfile = unsafe extern "system" fn(HANDLE, *const GUID, *const u16, *const c_void) -> u32;

/// A API aberta; fecha tudo (e solta a DLL) ao sair.
struct Api {
    lib: HMODULE,
    handle: HANDLE,
}

impl Drop for Api {
    fn drop(&mut self) {
        unsafe {
            if let Some(f) = self.get(s!("WlanCloseHandle")) {
                let close: FnClose = std::mem::transmute(f);
                close(self.handle, std::ptr::null());
            }
            let _ = FreeLibrary(self.lib);
        }
    }
}

impl Api {
    fn open() -> Option<Self> {
        unsafe {
            let lib = LoadLibraryExW(w!("wlanapi.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let Some(f) = GetProcAddress(lib, s!("WlanOpenHandle")) else {
                let _ = FreeLibrary(lib);
                return None;
            };
            let open: FnOpen = std::mem::transmute(f);
            let (mut version, mut handle) = (0u32, HANDLE::default());
            if open(2, std::ptr::null(), &mut version, &mut handle) != 0 {
                let _ = FreeLibrary(lib);
                return None;
            }
            Some(Self { lib, handle })
        }
    }

    fn get(&self, name: PCSTR) -> Option<unsafe extern "system" fn() -> isize> {
        unsafe { GetProcAddress(self.lib, name) }
    }

    /// Copia os itens de uma lista do Windows e devolve a memória a ele.
    unsafe fn items<T: Copy>(&self, list: *mut RawList) -> Vec<T> {
        if list.is_null() {
            return Vec::new();
        }
        unsafe {
            let n = (*list).count as usize;
            let first = (list as *const u8).add(size_of::<RawList>()) as *const T;
            let out = (0..n).map(|i| std::ptr::read_unaligned(first.add(i))).collect();
            if let Some(f) = self.get(s!("WlanFreeMemory")) {
                let free: FnFree = std::mem::transmute(f);
                free(list as *const _);
            }
            out
        }
    }

    fn interfaces(&self) -> Vec<GUID> {
        unsafe {
            let Some(f) = self.get(s!("WlanEnumInterfaces")) else { return Vec::new() };
            let en: FnEnum = std::mem::transmute(f);
            let mut list = std::ptr::null_mut();
            if en(self.handle, std::ptr::null(), &mut list) != 0 {
                return Vec::new();
            }
            self.items::<RawInterface>(list).iter().map(|i| i.guid).collect()
        }
    }

    fn networks(&self, interface: &GUID) -> Result<Vec<RawNetwork>, u32> {
        unsafe {
            let Some(f) = self.get(s!("WlanGetAvailableNetworkList")) else { return Err(0) };
            let get: FnList = std::mem::transmute(f);
            let mut list = std::ptr::null_mut();
            match get(self.handle, interface, 0, std::ptr::null(), &mut list) {
                0 => Ok(self.items(list)),
                e => Err(e),
            }
        }
    }

    fn scan(&self, interface: &GUID) {
        unsafe {
            if let Some(f) = self.get(s!("WlanScan")) {
                let scan: FnScan = std::mem::transmute(f);
                scan(self.handle, interface, std::ptr::null(), std::ptr::null(), std::ptr::null());
            }
        }
    }

    fn connect(&self, interface: &GUID, profile: &str) -> u32 {
        let name = HSTRING::from(profile);
        let p = RawConnect { mode: MODE_PROFILE, profile: name.as_ptr(), ssid: std::ptr::null(), bssids: std::ptr::null(), bss_type: BSS_INFRASTRUCTURE, flags: 0 };
        unsafe {
            let Some(f) = self.get(s!("WlanConnect")) else { return u32::MAX };
            let go: FnConnect = std::mem::transmute(f);
            go(self.handle, interface, &p, std::ptr::null())
        }
    }

    fn set_profile(&self, interface: &GUID, xml: &str) -> u32 {
        let x = HSTRING::from(xml);
        unsafe {
            let Some(f) = self.get(s!("WlanSetProfile")) else { return u32::MAX };
            let set: FnSetProfile = std::mem::transmute(f);
            let mut why = 0u32;
            // Perfil do PC, como o do próprio Windows; sem permissão para isso, só deste usuário.
            let r = set(self.handle, interface, 0, x.as_ptr(), std::ptr::null(), 0, std::ptr::null(), &mut why);
            if r == ERROR_ACCESS_DENIED.0 { set(self.handle, interface, PROFILE_USER, x.as_ptr(), std::ptr::null(), 0, std::ptr::null(), &mut why) } else { r }
        }
    }

    fn delete_profile(&self, interface: &GUID, profile: &str) {
        let name = HSTRING::from(profile);
        unsafe {
            if let Some(f) = self.get(s!("WlanDeleteProfile")) {
                let del: FnDelProfile = std::mem::transmute(f);
                del(self.handle, interface, name.as_ptr(), std::ptr::null());
            }
        }
    }

    /// Espera a rede `raw` ficar conectada (até `limit`).
    fn wait(&self, interface: &GUID, raw: &[u8], limit: Duration) -> bool {
        let start = Instant::now();
        while start.elapsed() < limit {
            std::thread::sleep(Duration::from_millis(400));
            if self.networks(interface).is_ok_and(|v| v.iter().any(|n| n.flags & FLAG_CONNECTED != 0 && ssid_bytes(&n.ssid) == raw)) {
                return true;
            }
        }
        false
    }
}

fn ssid_bytes(s: &Ssid) -> &[u8] {
    &s.bytes[..(s.len as usize).min(32)]
}

fn security(secured: bool, auth: i32) -> Security {
    match auth {
        10 => Security::Owe,
        _ if !secured => Security::Open,
        4 => Security::Wpa,
        7 => Security::Wpa2,
        9 => Security::Wpa3,
        _ => Security::Other,
    }
}

/// Junta as linhas repetidas (o Windows manda uma por perfil), a conectada primeiro e o resto
/// pelo sinal.
fn merge(found: Vec<Network>) -> Vec<Network> {
    let mut out: Vec<Network> = Vec::new();
    for n in found {
        match out.iter_mut().find(|o| o.raw == n.raw) {
            Some(o) => {
                o.connected |= n.connected;
                o.signal = o.signal.max(n.signal);
                if o.profile.is_none() && n.profile.is_some() {
                    o.profile = n.profile;
                    o.interface = n.interface;
                }
            }
            None => out.push(n),
        }
    }
    out.sort_by_key(|n| (!n.connected, std::cmp::Reverse(n.signal)));
    out
}

/// Redes por perto. `scan`: pede ao Windows uma busca nova (leva uns segundos para refletir).
pub fn list(scan: bool) -> Listing {
    let Some(api) = Api::open() else { return Listing::NoAdapter };
    let interfaces = api.interfaces();
    if interfaces.is_empty() {
        return Listing::NoAdapter;
    }
    let mut found = Vec::new();
    for i in &interfaces {
        if scan {
            api.scan(i);
        }
        match api.networks(i) {
            Ok(v) => found.extend(v.iter().filter(|n| n.ssid.len > 0 && n.bss_type == BSS_INFRASTRUCTURE).map(|n| {
                let raw = ssid_bytes(&n.ssid).to_vec();
                let end = n.profile.iter().position(|&c| c == 0).unwrap_or(n.profile.len());
                Network {
                    ssid: String::from_utf8_lossy(&raw).into_owned(),
                    raw,
                    signal: n.quality.min(100) as u8,
                    security: security(n.secured != 0, n.auth),
                    connected: n.flags & FLAG_CONNECTED != 0,
                    profile: (end > 0).then(|| String::from_utf16_lossy(&n.profile[..end])),
                    interface: *i,
                }
            })),
            Err(e) if e == ERROR_ACCESS_DENIED.0 => return Listing::NeedsLocation,
            Err(e) => log::info!("wi-fi: a lista de redes não veio (erro {e})"),
        }
    }
    Listing::Networks(merge(found))
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&apos;")
}

/// Uma senha que a rede pode aceitar: 8 a 63 letras, ou a chave de 64 dígitos.
pub fn valid_password(p: &str) -> bool {
    (8..=63).contains(&p.len()) || (p.len() == 64 && p.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// O perfil do Windows para uma rede nova.
fn profile_xml(n: &Network, password: &str) -> Option<String> {
    let (auth, cipher) = match n.security {
        Security::Open => ("open", "none"),
        Security::Owe => ("OWE", "AES"),
        Security::Wpa => ("WPAPSK", "TKIP"),
        Security::Wpa2 => ("WPA2PSK", "AES"),
        Security::Wpa3 => ("WPA3SAE", "AES"),
        Security::Other => return None,
    };
    let key = if n.takes_password() {
        if !valid_password(password) {
            return None;
        }
        let kind = if password.len() == 64 { "networkKey" } else { "passPhrase" };
        format!("<sharedKey><keyType>{kind}</keyType><protected>false</protected><keyMaterial>{}</keyMaterial></sharedKey>", escape(password))
    } else {
        String::new()
    };
    let hex: String = n.raw.iter().map(|b| format!("{b:02X}")).collect();
    Some(format!(
        "<?xml version=\"1.0\"?><WLANProfile xmlns=\"http://www.microsoft.com/networking/WLAN/profile/v1\"><name>{}</name><SSIDConfig><SSID><hex>{hex}</hex></SSID></SSIDConfig><connectionType>ESS</connectionType><connectionMode>auto</connectionMode><MSM><security><authEncryption><authentication>{auth}</authentication><encryption>{cipher}</encryption><useOneX>false</useOneX></authEncryption>{key}</security></MSM></WLANProfile>",
        escape(&n.ssid)
    ))
}

/// Conecta: rede salva pelo perfil do Windows; rede nova cria o perfil com a senha. Se uma rede
/// nova não conectar, o perfil criado é apagado (nada de senha errada guardada).
pub fn connect(n: &Network, password: &str) -> Result<(), Failure> {
    let api = Api::open().ok_or(Failure::Refused(0))?;
    let created = n.profile.is_none();
    let name = n.profile.clone().unwrap_or_else(|| n.ssid.clone());
    if created {
        let xml = profile_xml(n, password).ok_or(Failure::Refused(0))?;
        match api.set_profile(&n.interface, &xml) {
            0 => {}
            e => return Err(Failure::Refused(e)),
        }
    }
    let r = api.connect(&n.interface, &name);
    let ok = r == 0 && api.wait(&n.interface, &n.raw, Duration::from_secs(15));
    if ok {
        return Ok(());
    }
    if created {
        api.delete_profile(&n.interface, &name);
    }
    Err(if r == 0 { Failure::NotConnected } else { Failure::Refused(r) })
}

/// Desconecta da rede atual (o Windows não volta sozinho até a pessoa escolher uma rede).
pub fn disconnect(n: &Network) -> bool {
    let Some(api) = Api::open() else { return false };
    unsafe {
        let Some(f) = api.get(s!("WlanDisconnect")) else { return false };
        let go: FnDisconnect = std::mem::transmute(f);
        go(api.handle, &n.interface, std::ptr::null()) == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_match_windows() {
        // Tamanhos das estruturas da wlanapi.h em 64 bits.
        assert_eq!(size_of::<RawNetwork>(), 628);
        assert_eq!(size_of::<RawInterface>(), 532);
        assert_eq!(size_of::<RawConnect>(), 40);
    }

    #[test]
    fn merges_and_sorts() {
        let v = merge(vec![
            Network::sample("Vizinho", 90, Security::Wpa2, false, false),
            Network::sample("Casa", 40, Security::Wpa2, false, false),
            Network::sample("Casa", 60, Security::Wpa2, true, true),
            Network::sample("Café", 95, Security::Open, false, false),
        ]);
        assert_eq!(v.iter().map(|n| n.ssid.as_str()).collect::<Vec<_>>(), ["Casa", "Café", "Vizinho"]);
        assert!(v[0].connected && v[0].profile.is_some() && v[0].signal == 60);
    }

    #[test]
    fn profile_is_safe_xml() {
        let n = Network::sample("A & <b>", 50, Security::Wpa2, false, false);
        let x = profile_xml(&n, "se<nha>&'1").unwrap();
        assert!(x.contains("<name>A &amp; &lt;b&gt;</name>"));
        assert!(x.contains("<hex>412026203C623E</hex>"));
        assert!(x.contains("<keyMaterial>se&lt;nha&gt;&amp;&apos;1</keyMaterial>"));
        assert!(profile_xml(&n, "curta").is_none());
        let open = Network::sample("Praça", 50, Security::Open, false, false);
        assert!(!profile_xml(&open, "").unwrap().contains("sharedKey"));
        assert!(profile_xml(&Network::sample("Empresa", 50, Security::Other, false, false), "12345678").is_none());
    }

    #[test]
    fn passwords() {
        assert!(!valid_password("1234567") && valid_password("12345678"));
        assert!(valid_password(&"a".repeat(64)) && !valid_password(&"z".repeat(64)) && !valid_password(&"a".repeat(65)));
    }

    /// Só lê a lista (não conecta nem desconecta nada).
    #[test]
    #[ignore = "depende do Wi-Fi do PC"]
    fn lists_real_networks() {
        match list(false) {
            Listing::Networks(v) => println!("{} redes; conectada: {}; salvas: {}", v.len(), v.iter().any(|n| n.connected), v.iter().filter(|n| n.profile.is_some()).count()),
            other => println!("{other:?}"),
        }
    }
}
