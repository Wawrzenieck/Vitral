//! Ícones da bandeja (área de notificação) na barra superior, sem injetar nada no Explorer.
//!
//! Como funciona: os programas mandam seus ícones (Shell_NotifyIcon) para a primeira janela
//! "Shell_TrayWnd" que acham. Criamos uma janela invisível com esse nome por cima da do Explorer,
//! guardamos uma cópia de cada ícone e **repassamos tudo ao Explorer**, que continua funcionando
//! igual (notificações, ícones escondidos etc.). Se o Vitral fechar, a nossa janela some e os
//! programas voltam a falar só com o Explorer — que já tem todos os ícones.
//!
//! Formato das mensagens: estrutura NOTIFYICONDATA de 32 bits que o Windows usa entre processos.

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{GUID, w};

use vitral_render::Gpu;

/// Avisa a janela da ilha que os ícones mudaram.
pub const WM_APP_TRAY: u32 = WM_APP + 41;

const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 0x1;
const NIF_ICON: u32 = 0x2;
const NIF_TIP: u32 = 0x4;
const NIF_STATE: u32 = 0x8;
const NIF_INFO: u32 = 0x10;
const NIF_GUID: u32 = 0x20;
const NIS_HIDDEN: u32 = 0x1;
const NIN_SELECT: u32 = WM_USER;
const SIGNATURE: u32 = 0x3475_3423;

pub struct TrayIcon {
    pub owner: HWND,
    pub id: u32,
    pub guid: Option<GUID>,
    pub callback: u32,
    pub version: u32,
    pub hidden: bool,
    pub tip: String,
    icon: HICON,
    pub bmp: Option<ID2D1Bitmap1>,
    pub bmp_dirty: bool,
    /// Onde foi desenhado (tela), para o "onde está meu ícone?" dos programas.
    pub screen: RECT,
}

impl TrayIcon {
    fn same(&self, owner: HWND, id: u32, guid: Option<GUID>) -> bool {
        match (guid, self.guid) {
            (Some(a), Some(b)) => a == b,
            _ => self.owner == owner && self.id == id,
        }
    }
}

impl Drop for TrayIcon {
    fn drop(&mut self) {
        if !self.icon.is_invalid() {
            unsafe {
                let _ = DestroyIcon(self.icon);
            }
        }
    }
}

pub struct Tray {
    pub hwnd: HWND,
    pub icons: Vec<TrayIcon>,
    notify: HWND,
    /// Ícones que o programa tirou enquanto o Explorer não respondia (janela + id): o Explorer
    /// ficou com uma cópia velha, e a cópia periódica não deve trazê-los de volta. Se o Explorer
    /// recebeu a remoção e mesmo assim manteve o ícone (o Claude e o ChatGPT fazem isso ao
    /// receber o aviso de "barra nova"), o ícone continua valendo e é copiado normalmente.
    removed: Vec<(HWND, u32)>,
}

/// A nossa janela saiu da frente por um instante (mensagem de barra de app): algum ícone
/// pode ter ido só para o Explorer nesse meio tempo. A barra copia de lá logo depois.
static MISSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static mut TRAY: *mut Tray = std::ptr::null_mut();

fn is_explorer_owner(h: HWND) -> bool {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    crate::apps::process_exe(pid).is_some_and(|e| e.ends_with("\\explorer.exe"))
}

fn handle32(v: u32) -> isize {
    v as i32 as isize
}

fn read_u32(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map(|s| u32::from_le_bytes([s[0], s[1], s[2], s[3]])).unwrap_or(0)
}

fn read_wstr(b: &[u8], at: usize, chars: usize) -> String {
    let Some(s) = b.get(at..(at + chars * 2).min(b.len())) else { return String::new() };
    let v: Vec<u16> = s.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&v)
}

fn read_guid(b: &[u8], at: usize) -> Option<GUID> {
    let s = b.get(at..at + 16)?;
    let g = GUID::from_values(
        u32::from_le_bytes([s[0], s[1], s[2], s[3]]),
        u16::from_le_bytes([s[4], s[5]]),
        u16::from_le_bytes([s[6], s[7]]),
        [s[8], s[9], s[10], s[11], s[12], s[13], s[14], s[15]],
    );
    (g != GUID::zeroed()).then_some(g)
}

impl Tray {
    /// Cria a janela de recepção e pede para todos os programas mandarem seus ícones de novo.
    pub fn start(notify: HWND) -> windows_core::Result<Box<Self>> {
        unsafe {
            let hinst: HINSTANCE = GetModuleHandleW(None)?.into();
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: hinst,
                lpszClassName: w!("Shell_TrayWnd"),
                ..Default::default()
            };
            RegisterClassExW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                w!("Shell_TrayWnd"),
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(hinst),
                None,
            )?;
            // Programas com menos permissão (navegadores em sandbox) também podem mandar ícones.
            let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
            let mut t = Box::new(Self { hwnd, icons: Vec::new(), notify, removed: Vec::new() });
            TRAY = &mut *t;
            t.reassert();
            Ok(t)
        }
    }

    /// A nossa janela precisa ser a primeira "Shell_TrayWnd" que os programas acham.
    pub fn reassert(&self) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER);
        }
    }

    /// O Explorer não recebeu esta mensagem: se era uma remoção, ele ficou com o ícone velho.
    fn note_unforwarded(&mut self, b: &[u8]) {
        if read_u32(b, 0) != SIGNATURE || read_u32(b, 4) != NIM_DELETE || b.len() < 20 {
            return;
        }
        let n = &b[8..];
        let key = (HWND(handle32(read_u32(n, 4)) as *mut _), read_u32(n, 8));
        if !self.removed.contains(&key) {
            self.removed.push(key);
            if self.removed.len() > 64 {
                self.removed.remove(0);
            }
        }
    }

    /// Algum ícone pode ter ido só para o Explorer desde a última vez que perguntamos?
    pub fn take_missed(&self) -> bool {
        MISSED.swap(false, std::sync::atomic::Ordering::Relaxed)
    }

    /// Somos mesmo a primeira? (o Explorer às vezes passa na frente)
    pub fn is_first(&self) -> bool {
        unsafe { FindWindowW(w!("Shell_TrayWnd"), None).is_ok_and(|h| h == self.hwnd) }
    }

    /// Pede para todos os programas registrarem os ícones de novo (mensagem padrão do Windows).
    pub fn broadcast(&self, msg_taskbar_created: u32) {
        unsafe {
            let _ = SendNotifyMessageW(HWND_BROADCAST, msg_taskbar_created, WPARAM(0), LPARAM(0));
        }
    }

    /// Dá para copiar os ícones da bandeja do Explorer? (Windows 10: sim; no 11 essa barra não existe)
    pub fn can_import() -> bool {
        let Some(tray) = vitral_shell::taskbar::explorer_tray() else { return false };
        unsafe {
            FindWindowExW(Some(tray), None, w!("TrayNotifyWnd"), None)
                .and_then(|n| FindWindowExW(Some(n), None, w!("SysPager"), None))
                .and_then(|p| FindWindowExW(Some(p), None, w!("ToolbarWindow32"), None))
                .is_ok()
        }
    }

    /// Copia os ícones que já estão na bandeja do Explorer e que não chegaram até nós.
    ///
    /// Alguns programas (Lark, por exemplo) ignoram o aviso de "barra nova" e nunca mandam o
    /// ícone de novo. A bandeja do Explorer (Windows 10) é uma barra de botões comum: lemos a
    /// lista dela (só leitura dos dados; um pequeno espaço emprestado para a resposta, devolvido
    /// logo em seguida). No Windows 11 essa barra não existe e nada acontece.
    pub fn import_from_explorer(&mut self) -> usize {
        use windows::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
        use windows::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAllocEx, VirtualFreeEx};
        use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ, PROCESS_VM_WRITE};
        const TB_GETBUTTON: u32 = WM_USER + 23;
        const TB_BUTTONCOUNT: u32 = WM_USER + 24;
        const TBSTATE_HIDDEN: u8 = 0x8;
        let Some(tray) = vitral_shell::taskbar::explorer_tray() else { return 0 };
        let mut bars = Vec::new();
        unsafe {
            if let Ok(n) = FindWindowExW(Some(tray), None, w!("TrayNotifyWnd"), None)
                && let Ok(p) = FindWindowExW(Some(n), None, w!("SysPager"), None)
                && let Ok(t) = FindWindowExW(Some(p), None, w!("ToolbarWindow32"), None)
            {
                bars.push(t);
            }
            if let Ok(o) = FindWindowW(w!("NotifyIconOverflowWindow"), None)
                && let Ok(t) = FindWindowExW(Some(o), None, w!("ToolbarWindow32"), None)
            {
                bars.push(t);
            }
        }
        if bars.is_empty() {
            return 0;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(tray, Some(&mut pid)) };
        let mut added = 0;
        let mut recovered = false;
        unsafe {
            let Ok(proc) = OpenProcess(PROCESS_VM_OPERATION | PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return 0;
            };
            let remote = VirtualAllocEx(proc, None, 64, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
            if !remote.is_null() {
                let read = |at: usize, buf: &mut [u8]| -> bool {
                    ReadProcessMemory(proc, at as *const _, buf.as_mut_ptr() as *mut _, buf.len(), None).is_ok()
                };
                for tb in bars {
                    let mut count = 0usize;
                    if SendMessageTimeoutW(tb, TB_BUTTONCOUNT, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 500, Some(&mut count)).0 == 0 {
                        continue;
                    }
                    for i in 0..count.min(64) {
                        let zero = [0u8; 32];
                        let _ = WriteProcessMemory(proc, remote, zero.as_ptr() as *const _, 32, None);
                        let mut ok = 0usize;
                        if SendMessageTimeoutW(tb, TB_GETBUTTON, WPARAM(i), LPARAM(remote as isize), SMTO_ABORTIFHUNG, 500, Some(&mut ok)).0 == 0 || ok == 0 {
                            continue;
                        }
                        // TBBUTTON de 64 bits: estado no byte 8, dados em 16, texto em 24.
                        let mut b = [0u8; 32];
                        if !read(remote as usize, &mut b) {
                            continue;
                        }
                        let state = b[8];
                        let data = u64::from_le_bytes(b[16..24].try_into().unwrap()) as usize;
                        let text = u64::from_le_bytes(b[24..32].try_into().unwrap()) as usize;
                        // Dados de cada ícone: janela (8), id (4), mensagem (4), estado (4), versão (4), ícone (8).
                        let mut d = [0u8; 32];
                        if data == 0 || !read(data, &mut d) {
                            continue;
                        }
                        let owner = HWND(u64::from_le_bytes(d[0..8].try_into().unwrap()) as isize as *mut _);
                        let id = u32::from_le_bytes(d[8..12].try_into().unwrap());
                        let callback = u32::from_le_bytes(d[12..16].try_into().unwrap());
                        // Sem a versão certa, o clique vai do jeito antigo e o menu de vários programas
                        // (qBittorrent, Google Drive) não abre.
                        let version = known_version(u32::from_le_bytes(d[20..24].try_into().unwrap()));
                        let hicon = HICON(u64::from_le_bytes(d[24..32].try_into().unwrap()) as isize as *mut _);
                        let skip = if !IsWindow(Some(owner)).as_bool() {
                            Some("janela fechada")
                        } else if is_explorer_owner(owner) {
                            Some("do Explorer")
                        } else if self.removed.contains(&(owner, id)) {
                            Some("o programa tirou")
                        } else if let Some(ic) = self.icons.iter_mut().find(|ic| ic.owner == owner && ic.id == id) {
                            // O aviso da versão pode ter ido só para o Explorer.
                            if version != 0 && ic.version != version {
                                log::info!("bandeja: versão {} em vez de {}: {}", version, ic.version, owner_exe(owner));
                                ic.version = version;
                            }
                            // Já temos, mas sem imagem (a cópia falhou antes): não pode ficar invisível.
                            if ic.icon.is_invalid() && !hicon.is_invalid() {
                                ic.icon = copy_or_exe_icon(hicon, owner);
                                if !ic.icon.is_invalid() {
                                    ic.bmp_dirty = true;
                                    recovered = true;
                                    log::info!("bandeja: imagem recuperada: {}", owner_exe(owner));
                                }
                            }
                            Some("já temos")
                        } else {
                            None
                        };
                        if let Some(why) = skip {
                            log::debug!("bandeja: cópia do Explorer pulou {:?} id {id}: {why}", owner.0);
                            continue;
                        }
                        let mut tip = String::new();
                        if text > 0x10000 {
                            let mut t = [0u8; 256];
                            if read(text, &mut t) || read(text, &mut t[..128]) {
                                tip = read_wstr(&t, 0, 128);
                            }
                        }
                        let icon = if hicon.is_invalid() { HICON::default() } else { copy_or_exe_icon(hicon, owner) };
                        log::info!("bandeja: ícone que já estava no Explorer: {}", crate::apps::process_exe({
                            let mut p = 0u32;
                            GetWindowThreadProcessId(owner, Some(&mut p));
                            p
                        }).unwrap_or_default());
                        self.icons.push(TrayIcon {
                            owner,
                            id,
                            guid: None,
                            callback,
                            version,
                            hidden: state & TBSTATE_HIDDEN != 0,
                            tip,
                            icon,
                            bmp: None,
                            bmp_dirty: true,
                            screen: RECT::default(),
                        });
                        added += 1;
                    }
                }
                let _ = VirtualFreeEx(proc, remote, 0, MEM_RELEASE);
            }
            let _ = CloseHandle(proc);
        }
        if added > 0 || recovered {
            self.changed();
        }
        added
    }

    /// Ícones visíveis, na ordem em que chegaram.
    pub fn visible(&self) -> impl Iterator<Item = (usize, &TrayIcon)> {
        self.icons.iter().enumerate().filter(|(_, i)| !i.hidden && !i.icon.is_invalid())
    }

    /// Tira ícones de programas que fecharam sem avisar.
    pub fn prune(&mut self) -> bool {
        let before = self.icons.len();
        self.icons.retain(|i| unsafe { IsWindow(Some(i.owner)).as_bool() });
        self.removed.retain(|(h, _)| unsafe { IsWindow(Some(*h)).as_bool() });
        before != self.icons.len()
    }

    /// Prepara o desenho dos ícones que mudaram.
    pub fn update_bitmaps(&mut self, gpu: &Gpu) {
        for ic in &mut self.icons {
            if ic.bmp_dirty {
                ic.bmp_dirty = false;
                ic.bmp = crate::apps::bitmap_from_hicon(gpu, ic.icon);
            }
        }
    }

    pub fn reset_bitmaps(&mut self) {
        for ic in &mut self.icons {
            ic.bmp = None;
            ic.bmp_dirty = true;
        }
    }

    /// Clique num ícone: avisa o programa do jeito que ele pediu (versão do protocolo).
    pub fn click(&self, i: usize, button: Button, at: POINT) {
        let Some(ic) = self.icons.get(i) else { return };
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(ic.owner, Some(&mut pid));
            // O programa pode trazer o menu/janela dele para a frente.
            let _ = AllowSetForegroundWindow(pid);
        }
        for (wp, lp) in click_messages(ic.version, ic.id, button, at) {
            unsafe {
                let _ = SendNotifyMessageW(ic.owner, ic.callback, wp, lp);
            }
        }
    }

    fn changed(&self) {
        unsafe {
            let _ = PostMessageW(Some(self.notify), WM_APP_TRAY, WPARAM(0), LPARAM(0));
        }
    }

    /// Mensagem de ícone (Shell_NotifyIcon). Devolve se deu certo.
    fn on_notify(&mut self, b: &[u8]) -> bool {
        if read_u32(b, 0) != SIGNATURE {
            return false;
        }
        let msg = read_u32(b, 4);
        let n = &b[8..];
        let cb = read_u32(n, 0) as usize;
        let owner = HWND(handle32(read_u32(n, 4)) as *mut _);
        let id = read_u32(n, 8);
        let flags = read_u32(n, 12);
        // Estruturas antigas têm a dica com 64 letras e nada depois dela.
        let old = cb <= 152;
        let guid = if !old && flags & NIF_GUID != 0 { read_guid(n, 936) } else { None };
        if owner.0.is_null() {
            return false;
        }
        let pos = self.icons.iter().position(|i| i.same(owner, id, guid));
        if log::log_enabled!(log::Level::Debug) {
            let mut p = 0u32;
            unsafe { GetWindowThreadProcessId(owner, Some(&mut p)) };
            log::debug!(
                "bandeja: msg {msg} de {} janela {:?} id {id} flags {flags:#x} guid {} conhecido {}",
                crate::apps::process_exe(p).unwrap_or_else(|| format!("pid {p}")),
                owner.0,
                guid.is_some(),
                pos.is_some()
            );
        }
        match msg {
            NIM_ADD | NIM_MODIFY => {
                let i = match (pos, msg) {
                    (Some(p), _) => p,
                    // Programa que não reenviou o ícone (ignora o aviso de "barra nova"),
                    // mas continua atualizando: adota se vier com tudo o que precisamos.
                    (None, NIM_MODIFY) if flags & (NIF_MESSAGE | NIF_ICON) != NIF_MESSAGE | NIF_ICON || is_explorer_owner(owner) => {
                        return false;
                    }
                    (None, _) => {
                        self.removed.retain(|r| *r != (owner, id));
                        log::info!("bandeja: ícone novo: {}", unsafe {
                            let mut p = 0u32;
                            GetWindowThreadProcessId(owner, Some(&mut p));
                            crate::apps::process_exe(p).unwrap_or_default()
                        });
                        self.icons.push(TrayIcon {
                            owner,
                            id,
                            guid,
                            callback: 0,
                            version: 0,
                            hidden: false,
                            tip: String::new(),
                            icon: HICON::default(),
                            bmp: None,
                            bmp_dirty: false,
                            screen: RECT::default(),
                        });
                        self.icons.len() - 1
                    }
                };
                let ic = &mut self.icons[i];
                // Muitos programas reenviam o mesmo ícone (só a dica muda, ou nada) a cada segundo:
                // só redesenha a barra quando algo visível mudou.
                let mut visible_change = pos.is_none();
                if flags & NIF_MESSAGE != 0 {
                    ic.callback = read_u32(n, 16);
                }
                if flags & NIF_ICON != 0 {
                    let h = HICON(handle32(read_u32(n, 20)) as *mut _);
                    let same = !h.is_invalid() && !ic.icon.is_invalid() && icon_hash(h).is_some_and(|x| Some(x) == icon_hash(ic.icon));
                    let copy = if h.is_invalid() { Some(HICON::default()) } else if same { None } else { unsafe { CopyIcon(h).ok() } };
                    // Imagem que o programa já apagou: fica a anterior, ou a do próprio programa.
                    let new = match copy {
                        Some(c) => Some(c),
                        None if ic.icon.is_invalid() => Some(exe_icon(owner)),
                        None => None,
                    };
                    if let Some(new) = new {
                        unsafe {
                            if !ic.icon.is_invalid() {
                                let _ = DestroyIcon(ic.icon);
                            }
                        }
                        ic.icon = new;
                        ic.bmp_dirty = true;
                        visible_change = true;
                    }
                }
                // Ícone novo que chegou sem imagem ficaria invisível: a barra procura a do Explorer logo.
                if pos.is_none() && ic.icon.is_invalid() {
                    MISSED.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                if flags & NIF_TIP != 0 {
                    ic.tip = read_wstr(n, 24, if old { 64 } else { 128 });
                }
                if !old && flags & NIF_STATE != 0 {
                    let (state, mask) = (read_u32(n, 280), read_u32(n, 284));
                    if mask & NIS_HIDDEN != 0 {
                        let hidden = state & NIS_HIDDEN != 0;
                        visible_change |= hidden != ic.hidden;
                        ic.hidden = hidden;
                    }
                }
                if visible_change {
                    self.changed();
                }
                true
            }
            NIM_DELETE => {
                if let Some(p) = pos {
                    self.icons.remove(p);
                    self.changed();
                }
                pos.is_some()
            }
            NIM_SETVERSION => {
                if let Some(p) = pos {
                    self.icons[p].version = known_version(read_u32(n, 800));
                }
                pos.is_some()
            }
            _ => pos.is_some(),
        }
    }

    /// "Onde está meu ícone?" (Shell_NotifyIconGetRect). 0 = não sabemos.
    fn on_get_rect(&self, b: &[u8]) -> isize {
        let part = read_u32(b, 4);
        let owner = HWND(handle32(read_u32(b, 16)) as *mut _);
        let id = read_u32(b, 20);
        let guid = read_guid(b, 24);
        let Some(ic) = self.icons.iter().find(|i| i.same(owner, id, guid)) else { return 0 };
        let r = ic.screen;
        if r.right <= r.left {
            return 0;
        }
        let pack = |x: i32, y: i32| (((y as u32 & 0xffff) << 16) | (x as u32 & 0xffff)) as isize;
        match part {
            1 => pack(r.left, r.top),
            2 => pack(r.right, r.bottom),
            _ => 0,
        }
    }
}

/// Versões do protocolo que existem: 0 (Windows 95), 3 (2000) e 4 (Vista em diante).
fn known_version(v: u32) -> u32 {
    if v <= 4 { v } else { 0 }
}

/// Os avisos de um clique, na ordem e no formato que o Explorer usa para cada versão.
fn click_messages(version: u32, id: u32, button: Button, at: POINT) -> Vec<(WPARAM, LPARAM)> {
    let mut msgs: Vec<u32> = match button {
        Button::Left => vec![WM_LBUTTONDOWN, WM_LBUTTONUP],
        Button::Double => vec![WM_LBUTTONDBLCLK, WM_LBUTTONUP],
        Button::Right => vec![WM_RBUTTONDOWN, WM_RBUTTONUP],
        Button::Hover => vec![WM_MOUSEMOVE],
    };
    if version >= 3 {
        match button {
            Button::Left | Button::Double => msgs.push(NIN_SELECT),
            Button::Right => msgs.push(WM_CONTEXTMENU),
            Button::Hover => {}
        }
    }
    let pack = |hi: u32, lo: u32| ((hi & 0xffff) << 16) | (lo & 0xffff);
    msgs.into_iter()
        .map(|m| {
            if version >= 4 {
                (WPARAM(pack(at.y as u32, at.x as u32) as usize), LPARAM(pack(id, m) as isize))
            } else {
                (WPARAM(id as usize), LPARAM(m as isize))
            }
        })
        .collect()
}

/// O mesmo pedido de "ícone novo", como "ícone mudou" (e sem repetir o balão de aviso).
fn as_modify(b: &[u8]) -> Option<Vec<u8>> {
    if read_u32(b, 0) != SIGNATURE || read_u32(b, 4) != NIM_ADD || b.len() < 24 {
        return None;
    }
    let mut v = b.to_vec();
    v[4..8].copy_from_slice(&NIM_MODIFY.to_le_bytes());
    v[20..24].copy_from_slice(&(read_u32(b, 20) & !NIF_INFO).to_le_bytes());
    Some(v)
}

fn owner_exe(owner: HWND) -> String {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(owner, Some(&mut pid)) };
    crate::apps::process_exe(pid).unwrap_or_default()
}

/// Copia a imagem; se ela já não existe mais, usa a do programa. O Explorer às vezes guarda
/// só o número de uma imagem que o programa apagou (o Claude faz isso): copiar falha sempre.
fn copy_or_exe_icon(h: HICON, owner: HWND) -> HICON {
    unsafe { CopyIcon(h) }.unwrap_or_else(|_| exe_icon(owner))
}

/// O ícone do executável dono da janela.
fn exe_icon(owner: HWND) -> HICON {
    let exe = owner_exe(owner);
    let mut small = HICON::default();
    if !exe.is_empty() {
        unsafe { windows::Win32::UI::Shell::ExtractIconExW(&windows_core::HSTRING::from(exe.as_str()), 0, None, Some(&mut small), 1) };
    }
    small
}

/// Resumo dos pixels de um ícone (cor e máscara), para saber se ele mudou de verdade.
fn icon_hash(h: HICON) -> Option<u64> {
    use windows::Win32::Graphics::Gdi::{BITMAP, DeleteObject, GetBitmapBits, GetObjectW, HBITMAP};
    unsafe {
        let mut info = ICONINFO::default();
        GetIconInfo(h, &mut info).ok()?;
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for bmp in [info.hbmColor, info.hbmMask] {
            if bmp.is_invalid() {
                continue;
            }
            let mut b = BITMAP::default();
            GetObjectW(bmp.into(), std::mem::size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as *mut _));
            let size = (b.bmWidthBytes as usize).saturating_mul(b.bmHeight.unsigned_abs() as usize).min(1 << 20);
            let mut buf = vec![0u8; size];
            let got = GetBitmapBits(bmp, size as i32, buf.as_mut_ptr() as *mut _) as usize;
            for &x in &buf[..got.min(size)] {
                hash = (hash ^ x as u64).wrapping_mul(0x100_0000_01b3);
            }
            hash ^= (b.bmWidth as u64) << 32 | b.bmHeight as u32 as u64;
        }
        let _ = DeleteObject(HBITMAP(info.hbmColor.0).into());
        let _ = DeleteObject(HBITMAP(info.hbmMask.0).into());
        Some(hash)
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        unsafe {
            TRAY = std::ptr::null_mut();
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Left,
    Double,
    Right,
    Hover,
}

/// Até quando não repassar nada ao Explorer (ele demorou a responder há pouco).
static EXPLORER_SLOW_UNTIL: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Repassa a mensagem ao Explorer e devolve a resposta dele.
///
/// Roda na thread da interface: com vários apps mexendo nos ícones ao mesmo tempo e o Explorer
/// ocupado, esperas longas somadas faziam o Vitral parecer travado (e o vigia devolvia a barra).
/// Por isso espera pouco e, se o Explorer demorar, para de repassar por 3 s.
unsafe fn forward_icon(wp: WPARAM, lp: LPARAM) -> Option<isize> {
    let now = std::time::Instant::now();
    if EXPLORER_SLOW_UNTIL.lock().ok().and_then(|g| *g).is_some_and(|t| now < t) {
        return None;
    }
    let explorer = vitral_shell::taskbar::explorer_tray()?;
    let mut res = 0usize;
    unsafe {
        let ok = SendMessageTimeoutW(explorer, WM_COPYDATA, wp, lp, SMTO_ABORTIFHUNG, 400, Some(&mut res));
        if ok.0 == 0 {
            if let Ok(mut g) = EXPLORER_SLOW_UNTIL.lock() {
                *g = Some(std::time::Instant::now() + std::time::Duration::from_secs(3));
            }
            log::debug!("bandeja: o Explorer demorou a responder; pausando o repasse por 3 s");
            return None;
        }
        Some(res as isize)
    }
}

/// Repassa ao Explorer uma pergunta feita à barra de tarefas. Com ele lento, desiste logo.
unsafe fn ask_explorer(msg: u32, wp: WPARAM, lp: LPARAM) -> Option<isize> {
    let now = std::time::Instant::now();
    if EXPLORER_SLOW_UNTIL.lock().ok().and_then(|g| *g).is_some_and(|t| now < t) {
        return None;
    }
    let explorer = vitral_shell::taskbar::explorer_tray()?;
    let mut res = 0usize;
    unsafe {
        let ok = SendMessageTimeoutW(explorer, msg, wp, lp, SMTO_ABORTIFHUNG, 400, Some(&mut res));
        if ok.0 == 0 {
            if let Ok(mut g) = EXPLORER_SLOW_UNTIL.lock() {
                *g = Some(now + std::time::Duration::from_secs(3));
            }
            return None;
        }
    }
    Some(res as isize)
}

/// O estado de `SHQueryUserNotificationState` pedido direto à barra de tarefas do Explorer.
pub fn explorer_notification_state() -> Option<i32> {
    /// Mensagem que o próprio Windows usa para essa pergunta.
    const ASK_STATE: u32 = WM_USER + 0xEF;
    let v = unsafe { ask_explorer(ASK_STATE, WPARAM(0), LPARAM(0)) }? as i32;
    (1..=7).contains(&v).then_some(v)
}

/// Repassa ao Explorer o resto (barras de app, posição de ícone): espera mais, sem pausa.
unsafe fn forward(wp: WPARAM, lp: LPARAM) -> Option<isize> {
    let explorer = vitral_shell::taskbar::explorer_tray()?;
    let mut res = 0usize;
    unsafe {
        let ok = SendMessageTimeoutW(explorer, WM_COPYDATA, wp, lp, SMTO_ABORTIFHUNG, 2000, Some(&mut res));
        (ok.0 != 0).then_some(res as isize)
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        // Perguntas de outros programas (e do próprio Windows) à barra de tarefas, como "há um jogo
        // em tela cheia?": quem sabe responder é o Explorer. Sem repassar, a resposta era sempre
        // "não sei", e ninguém, nem o Vitral, percebia os jogos.
        if (WM_USER..WM_APP).contains(&msg) {
            return LRESULT(ask_explorer(msg, wp, lp).unwrap_or(0));
        }
        if msg != WM_COPYDATA || lp.0 == 0 {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let cds = &*(lp.0 as *const COPYDATASTRUCT);
        let data: &[u8] = if cds.lpData.is_null() { &[] } else { std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize) };
        let tray = TRAY.as_mut();
        match (cds.dwData, tray) {
            (1, Some(t)) => {
                let ours = t.on_notify(data);
                let mut theirs = forward_icon(wp, lp);
                // "Ícone novo" que o Explorer já tinha: ele recusa, e muitos programas (os feitos em
                // Qt, como o qBittorrent) desistem antes de dizer a versão deles; depois o menu do
                // botão direito não abre. Para a nossa barra o ícone é novo e foi aceito.
                if ours && theirs == Some(0) && let Some(again) = as_modify(data) {
                    let cds = COPYDATASTRUCT { dwData: 1, cbData: again.len() as u32, lpData: again.as_ptr() as *mut _ };
                    theirs = forward_icon(wp, LPARAM(&cds as *const _ as isize)).or(theirs);
                }
                if theirs.is_none() {
                    t.note_unforwarded(data);
                }
                LRESULT(theirs.unwrap_or(ours as isize))
            }
            (3, Some(t)) => {
                let r = t.on_get_rect(data);
                if r != 0 { LRESULT(r) } else { LRESULT(forward(wp, lp).unwrap_or(0)) }
            }
            // Barras de app (SHAppBarMessage) e o resto: é tudo do Explorer.
            _ => LRESULT(forward(wp, lp).unwrap_or(0)),
        }
    }
}

/// Mensagem de barra de app (reservar espaço na tela) para o Explorer.
///
/// O Windows manda essas mensagens para a primeira janela "Shell_TrayWnd", que é a nossa
/// bandeja. Vindas do próprio Vitral, a posição pedida se perdia no caminho (as janelas
/// maximizadas ficavam por baixo da barra). Então a bandeja sai da frente por um instante
/// e a mensagem vai direto para o Explorer.
pub fn appbar_msg(msg: u32, abd: &mut windows::Win32::UI::Shell::APPBARDATA) -> usize {
    if crate::options::side_demo() {
        return 0;
    }
    use windows::Win32::UI::Shell::SHAppBarMessage;
    unsafe {
        let tray = TRAY.as_ref();
        let ours = tray.filter(|t| t.is_first()).map(|t| t.hwnd);
        if let Some(h) = ours {
            let _ = SetWindowPos(h, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER);
            let _ = SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER);
        }
        let r = SHAppBarMessage(msg, abd);
        if let (Some(t), Some(_)) = (tray, ours) {
            t.reassert();
            MISSED.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        r
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn right_click_uses_the_format_of_each_version() {
        let at = POINT { x: -20, y: 7 };
        let msgs = |v| click_messages(v, 0x1_2C70, Button::Right, at).iter().map(|(w, l)| (w.0, l.0)).collect::<Vec<_>>();
        // Antigo: id inteiro e só o botão. O 3 acrescenta o pedido de menu.
        assert_eq!(msgs(0), [(0x1_2C70, 0x204), (0x1_2C70, 0x205)]);
        assert_eq!(msgs(3), [(0x1_2C70, 0x204), (0x1_2C70, 0x205), (0x1_2C70, 0x7B)]);
        // Atual: lugar do mouse no primeiro número; id e aviso juntos no segundo.
        let xy = 0x0007_FFEC;
        assert_eq!(msgs(4), [(xy, 0x2C70_0204), (xy, 0x2C70_0205), (xy, 0x2C70_007B)]);
        assert_eq!(click_messages(4, 0, Button::Left, at).last().unwrap().1.0, 0x400);
        assert_eq!(known_version(0xDEAD), 0);
    }

    #[test]
    fn a_refused_new_icon_is_sent_again_as_a_change() {
        let mut b = vec![0u8; 8 + 956];
        b[0..4].copy_from_slice(&SIGNATURE.to_le_bytes());
        b[20..24].copy_from_slice(&(NIF_MESSAGE | NIF_ICON | NIF_INFO).to_le_bytes());
        let m = as_modify(&b).unwrap();
        assert_eq!((read_u32(&m, 4), read_u32(&m, 20), m.len()), (NIM_MODIFY, NIF_MESSAGE | NIF_ICON, b.len()));
        assert!(as_modify(&m).is_none());
    }

    /// Só lê a bandeja deste PC: todo ícone que o Explorer mostra precisa chegar com imagem,
    /// e um que ficou sem imagem precisa se recuperar na conferência seguinte.
    #[test]
    #[ignore = "usa a bandeja real do Windows 10"]
    fn every_explorer_icon_has_an_image() {
        let mut t = Tray { hwnd: HWND::default(), icons: Vec::new(), notify: HWND::default(), removed: Vec::new() };
        assert!(t.import_from_explorer() > 0);
        for i in &t.icons {
            println!("{} versão {} imagem {}", owner_exe(i.owner), i.version, !i.icon.is_invalid());
        }
        assert!(t.icons.iter().all(|i| !i.icon.is_invalid()));
        for i in &mut t.icons {
            unsafe {
                let _ = DestroyIcon(i.icon);
            }
            i.icon = HICON::default();
        }
        // A versão perdida também volta.
        let versions: Vec<u32> = t.icons.iter().map(|i| i.version).collect();
        t.icons.iter_mut().for_each(|i| i.version = 0);
        assert_eq!(t.import_from_explorer(), 0);
        assert!(t.icons.iter().all(|i| !i.icon.is_invalid() && i.bmp_dirty));
        assert_eq!(t.icons.iter().map(|i| i.version).collect::<Vec<_>>(), versions);
    }
}
