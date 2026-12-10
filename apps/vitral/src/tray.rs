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
}

static mut TRAY: *mut Tray = std::ptr::null_mut();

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
            let mut t = Box::new(Self { hwnd, icons: Vec::new(), notify });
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

    /// Ícones visíveis, na ordem em que chegaram.
    pub fn visible(&self) -> impl Iterator<Item = (usize, &TrayIcon)> {
        self.icons.iter().enumerate().filter(|(_, i)| !i.hidden && !i.icon.is_invalid())
    }

    /// Tira ícones de programas que fecharam sem avisar.
    pub fn prune(&mut self) -> bool {
        let before = self.icons.len();
        self.icons.retain(|i| unsafe { IsWindow(Some(i.owner)).as_bool() });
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
        let seq: &[u32] = match button {
            Button::Left => &[WM_LBUTTONDOWN, WM_LBUTTONUP],
            Button::Double => &[WM_LBUTTONDBLCLK, WM_LBUTTONUP],
            Button::Right => &[WM_RBUTTONDOWN, WM_RBUTTONUP],
            Button::Hover => &[WM_MOUSEMOVE],
        };
        let mut msgs: Vec<u32> = seq.to_vec();
        if ic.version >= 3 {
            match button {
                Button::Left | Button::Double => msgs.push(NIN_SELECT),
                Button::Right => msgs.push(WM_CONTEXTMENU),
                Button::Hover => {}
            }
        }
        for m in msgs {
            let (wp, lp) = if ic.version >= 4 {
                let xy = ((at.y as u32 & 0xffff) << 16) | (at.x as u32 & 0xffff);
                (WPARAM(xy as usize), LPARAM((((ic.id & 0xffff) << 16) | (m & 0xffff)) as isize))
            } else {
                (WPARAM(ic.id as usize), LPARAM(m as isize))
            };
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
        let pos = self.icons.iter().position(|i| i.same(owner, id, guid));
        match msg {
            NIM_ADD | NIM_MODIFY => {
                let i = match (pos, msg) {
                    (Some(p), _) => p,
                    (None, NIM_MODIFY) => return false,
                    (None, _) => {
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
                if flags & NIF_MESSAGE != 0 {
                    ic.callback = read_u32(n, 16);
                }
                if flags & NIF_ICON != 0 {
                    let h = HICON(handle32(read_u32(n, 20)) as *mut _);
                    unsafe {
                        if !ic.icon.is_invalid() {
                            let _ = DestroyIcon(ic.icon);
                        }
                        ic.icon = if h.is_invalid() { HICON::default() } else { CopyIcon(h).unwrap_or_default() };
                    }
                    ic.bmp_dirty = true;
                }
                if flags & NIF_TIP != 0 {
                    ic.tip = read_wstr(n, 24, if old { 64 } else { 128 });
                }
                if !old && flags & NIF_STATE != 0 {
                    let (state, mask) = (read_u32(n, 280), read_u32(n, 284));
                    if mask & NIS_HIDDEN != 0 {
                        ic.hidden = state & NIS_HIDDEN != 0;
                    }
                }
                self.changed();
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
                    self.icons[p].version = read_u32(n, 800);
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

/// Repassa a mensagem ao Explorer e devolve a resposta dele.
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
        if msg != WM_COPYDATA || lp.0 == 0 {
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        let cds = &*(lp.0 as *const COPYDATASTRUCT);
        let data: &[u8] = if cds.lpData.is_null() { &[] } else { std::slice::from_raw_parts(cds.lpData as *const u8, cds.cbData as usize) };
        let tray = TRAY.as_mut();
        match (cds.dwData, tray) {
            (1, Some(t)) => {
                let ours = t.on_notify(data);
                let theirs = forward(wp, lp);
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
        }
        r
    }
}
