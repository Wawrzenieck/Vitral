//! Dock: barra de apps de vidro na parte de baixo da tela.
//!
//! - Apps fixados (começa com os que estão fixados na barra do Windows) e apps abertos.
//! - Ampliação em onda ao passar o mouse, nome do app em cima do ícone.
//! - Clique: abre o app; se já está aberto, traz para a frente (ou minimiza/alterna janelas).
//! - Arrastar para reordenar; arrastar para cima e soltar tira do dock.
//! - Botão direito: janelas do app, nova janela, fixar/desafixar, fechar, opções do dock.
//! - Ocultar automaticamente: nunca, quando uma janela encostar, ou sempre.
//!
//! Só redesenha quando algo muda ou anima; parado, não gasta CPU.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, D2D1_ROUNDED_RECT, ID2D1Bitmap1, ID2D1SolidColorBrush};
use windows_numerics::Vector2;
use windows::Win32::Graphics::Gdi::{CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, HMONITOR, RGN_OR, SetWindowRgn};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::Shell::{ABE_BOTTOM, ABM_NEW, ABM_REMOVE, ABM_SETPOS, ABM_QUERYPOS, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{PCWSTR, w};

use vitral_core::settings::Settings;
use vitral_glass::capture::Capture;
use vitral_glass::{GlassParams, GlassRenderer, Quality, ShapeRect};
use vitral_render::{Gpu, Surface};
use vitral_ui::spring::Spring;

use crate::apps::{self, AppRef, Win};
use crate::draw::{self, rect};
use crate::preview::{self, Preview};
use crate::sys;
use crate::text::{self, Fonts};

pub const CLASS_NAME: PCWSTR = w!("VitralDock");

/// Altura da janela do dock (DIP): corpo + ícone ampliado + nome em cima.
const WIN_H: f32 = 170.0;
/// Margem dos lados da janela para a ampliação e os nomes não cortarem (DIP).
const SIDE: f32 = 130.0;
const GAP: f32 = 10.0;
const PAD: f32 = 10.0;
const BOTTOM: f32 = 6.0;
const SEP_W: f32 = 14.0;
/// Ampliação máxima e alcance (em ícones) da onda.
const MAG: f32 = 1.6;
const RANGE: f32 = 2.8;
/// Quanto o mouse precisa andar com o botão apertado para virar arrastar (DIP).
const DRAG_START: f32 = 6.0;
/// Arrastar acima disto (DIP acima do corpo) e soltar = tirar do dock.
const REMOVE_ABOVE: f32 = 70.0;

/// Folga antes de esconder quando o mouse sai (modo ocultar).
const HIDE_GRACE: Duration = Duration::from_millis(600);
/// Quanto tempo o mouse precisa ficar encostado na borda para o dock escondido aparecer.
/// Evita o dock subir toda vez que o mouse passa perto da borda.
const EDGE_DWELL: Duration = Duration::from_millis(170);
/// Mini dock (tela cheia): ícones pequenininhos no topo da tela.
const MINI_ICON: f32 = 22.0;
const MINI_WIN_H: f32 = 96.0;
const MINI_TOP: f32 = 4.0;

pub const WM_APP_DOCK_APPBAR: u32 = WM_APP + 40;

fn on_edge(monitor: RECT, cursor: POINT, top: bool) -> bool {
    cursor.x >= monitor.left && cursor.x < monitor.right
        && cursor.y == if top { monitor.top } else { monitor.bottom - 1 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AutoHide {
    Never,
    Smart,
    Always,
}

impl AutoHide {
    pub fn key(self) -> &'static str {
        match self {
            AutoHide::Never => "nunca",
            AutoHide::Smart => "inteligente",
            AutoHide::Always => "sempre",
        }
    }
    fn from_key(s: Option<&str>) -> Self {
        match s {
            Some("nunca") => AutoHide::Never,
            Some("sempre") => AutoHide::Always,
            _ => AutoHide::Smart,
        }
    }
}

/// Tamanhos dos ícones (nome, DIP, valor salvo).
pub const ICON_SIZES: [(&str, f32, &str); 3] = [("Pequenos", 40.0, "pequeno"), ("Médios", 48.0, "medio"), ("Grandes", 58.0, "grande")];

struct Item {
    app: AppRef,
    pinned: bool,
    /// Janelas do app, da mais recente para a mais antiga.
    windows: Vec<HWND>,
    icon: Option<ID2D1Bitmap1>,
    icon_tried: bool,
    size: Spring,
    appear: Spring,
    /// Pulinho ao abrir (até a primeira janela aparecer).
    bounce_until: Option<Instant>,
    bounce_start: Instant,
    /// Pedindo atenção (janela piscando na barra).
    attention: bool,
    /// Não lidas (do título da janela); 0 = sem número.
    badge: u32,
}

impl Item {
    fn new(app: AppRef, pinned: bool, icon: f32, visible: bool) -> Self {
        let mut appear = Spring::new(if visible { 1.0 } else { 0.0 }, 0.28, 0.9);
        appear.target = 1.0;
        Self {
            app,
            pinned,
            windows: Vec::new(),
            icon: None,
            icon_tried: false,
            size: Spring::new(icon, 0.16, 0.92).with_epsilon(0.05),
            appear,
            bounce_until: None,
            bounce_start: Instant::now(),
            attention: false,
            badge: 0,
        }
    }
    fn removing(&self) -> bool {
        self.appear.target == 0.0
    }
}

struct Gfx {
    surface: Surface,
    glass: GlassRenderer,
    brush: ID2D1SolidColorBrush,
    fonts: Fonts,
}

/// O que o dock pega emprestado da ilha para desenhar.
pub struct Env<'a> {
    pub gpu: &'a Gpu,
    pub capture: Option<&'a Capture>,
    pub live: bool,
    pub quality: Quality,
}

/// O que o menu do dock pediu para a ilha fazer.
pub enum Request {
    None,
    /// Ligar/desligar o esconder da barra do Windows.
    ToggleTaskbar,
    /// Desligar o dock.
    TurnOff,
}

pub struct Dock {
    pub hwnd: HWND,
    pub hmon: HMONITOR,
    gfx: Option<Gfx>,
    params: GlassParams,
    items: Vec<Item>,
    cache: HashMap<isize, Win>,
    own_pid: u32,
    pub scale: f32,
    icon: f32,
    magnify: bool,
    pub autohide: AutoHide,
    /// 0 = aparecendo, 1 = escondido.
    hide: Spring,
    pub win_rect: RECT,
    mouse: Option<(f32, f32)>,
    tracking: bool,
    left_at: Option<Instant>,
    pressed: Option<(usize, f32, f32)>,
    dragging: Option<usize>,
    pub taskbar_hidden: bool,
    /// Minimizar e restaurar voando para o ícone do dock (animação do próprio Windows).
    pub minimize_to_icon: bool,
    fullscreen: bool,
    overlap: bool,
    appbar: bool,
    pub dirty: bool,
    pub bg_dirty: bool,
    last_bg: Instant,
    last_frame: Instant,
    windows_dirty: Option<Instant>,
    region: Option<(i32, i32, i32, i32, i32, i32, i32)>,
    shell_msg: u32,
    foreground: HWND,
    /// A swapchain precisa mudar de tamanho (janela mudou).
    need_resize: bool,
    need_fonts: bool,
    /// Menu do dock aberto (o dock não se coloca por cima dele).
    menu_open: bool,
    /// Miniaturas das janelas do app sob o mouse.
    preview: Option<Preview>,
    /// Ícone sob o mouse e desde quando (para abrir as miniaturas).
    hover_item: Option<(usize, Instant)>,
    /// Ícone clicado: não abre miniaturas nele até o mouse ir para outro.
    suppress_item: Option<usize>,
    /// Desde quando o mouse está fora do dock e das miniaturas.
    preview_away: Option<Instant>,
    prints: bool,
    pub frames: u64,
    /// Monitor "de casa" do dock (o configurado). `hmon` é onde ele está agora.
    home: HMONITOR,
    hinst: HINSTANCE,
    /// Tela cheia no monitor de casa: vira o mini dock no topo.
    mini: bool,
    /// Mini dock sempre à mostra (senão aparece ao encostar no topo).
    mini_always: bool,
    /// Jogo em tela cheia exclusiva: dock escondido de vez.
    game: bool,
    /// O dock está visitando outro monitor (apareceu porque o mouse encostou embaixo dele).
    visiting: bool,
    /// Apareceu pela borda: a faixa inteira de baixo mantém o dock aberto.
    edge_reveal: bool,
    /// Mouse encostado na borda desde quando, e em qual monitor.
    edge_since: Option<(Instant, HMONITOR)>,
    /// Faixas de 1 pixel na borda de baixo de cada monitor (aparecem nos que não têm o dock).
    edges: Vec<(HWND, HMONITOR)>,
    /// Dentro do SetWindowPos de `place` (o WM_DPICHANGED que chega no meio é tratado depois).
    placing: bool,
}

const PREVIEW_DELAY: Duration = Duration::from_millis(550);
const PREVIEW_CLOSE: Duration = Duration::from_millis(350);

fn ease_wave(d: f32) -> f32 {
    if d.abs() >= RANGE { 0.0 } else { ((std::f32::consts::PI * d / RANGE).cos() + 1.0) * 0.5 }
}

impl Dock {
    pub fn apply_preferences(&mut self, settings: &Settings) {
        self.magnify = settings.get_bool("dock_ampliacao", true);
        self.mini_always = settings.get_bool("dock_mini_sempre", false);
        let autohide = AutoHide::from_key(settings.get("dock_ocultar"));
        let icon = ICON_SIZES.iter().find(|item| Some(item.2) == settings.get("dock_tamanho")).map_or(48.0, |item| item.1);
        if icon != self.icon {
            self.icon = icon;
            let size = self.ic();
            for item in &mut self.items {
                item.size.snap(size);
                item.icon = None;
                item.icon_tried = false;
            }
            self.region = None;
            self.update_appbar();
        }
        if autohide != self.autohide {
            self.autohide = autohide;
            self.overlap = false;
            self.check_overlap();
            self.update_appbar();
        }
        self.dirty = true;
    }

    pub fn create(hinst: HINSTANCE, hmon: HMONITOR, settings: &Settings, prints: bool, taskbar_hidden: bool) -> windows_core::Result<Self> {
        unsafe {
            let m = sys::monitor_info(hmon).rcMonitor;
            let hwnd = CreateWindowExW(
                WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
                CLASS_NAME,
                w!("Vitral Dock"),
                WS_POPUP,
                m.left,
                m.bottom - WIN_H as i32,
                m.right - m.left,
                WIN_H as i32,
                None,
                None,
                Some(hinst),
                None,
            )?;
            if !prints {
                let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE);
            }
            let shell_msg = RegisterWindowMessageW(w!("SHELLHOOK"));
            let _ = RegisterShellHookWindow(hwnd);
            let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
            let icon = ICON_SIZES.iter().find(|s| Some(s.2) == settings.get("dock_tamanho")).map(|s| s.1).unwrap_or(48.0);
            let mut params = GlassParams::default();
            params.corner_radius = 20.0;
            params.shadow_opacity = 0.0;
            params.tint = [0.06, 0.07, 0.09, 0.34];
            params.body_alpha = 0.85;
            params.refraction = 14.0;
            params.edge_width = 12.0;
            params.cursor_radius = 80.0;
            params.cursor_intensity = 0.06;
            let mut d = Self {
                hwnd,
                hmon,
                gfx: None,
                params,
                items: Vec::new(),
                cache: HashMap::new(),
                own_pid: std::process::id(),
                scale,
                icon,
                magnify: settings.get_bool("dock_ampliacao", true),
                autohide: AutoHide::from_key(settings.get("dock_ocultar")),
                hide: Spring::new(0.0, 0.22, 1.0),
                win_rect: RECT::default(),
                mouse: None,
                tracking: false,
                left_at: None,
                pressed: None,
                dragging: None,
                taskbar_hidden,
                minimize_to_icon: settings.get_bool("minimizar_no_dock", true),
                fullscreen: false,
                overlap: false,
                appbar: false,
                dirty: true,
                bg_dirty: true,
                last_bg: Instant::now() - Duration::from_secs(1),
                last_frame: Instant::now(),
                windows_dirty: None,
                region: None,
                shell_msg,
                foreground: GetForegroundWindow(),
                need_resize: false,
                need_fonts: false,
                menu_open: false,
                preview: None,
                hover_item: None,
                suppress_item: None,
                preview_away: None,
                prints,
                frames: 0,
                home: hmon,
                hinst,
                mini: false,
                mini_always: settings.get_bool("dock_mini_sempre", false),
                game: false,
                visiting: false,
                edge_reveal: false,
                edge_since: None,
                edges: Vec::new(),
                placing: false,
            };
            // Fixados: os salvos; na primeira vez, os da barra do Windows.
            let pins: Vec<String> = match settings.get("dock_fixados") {
                Some(s) => s.split('|').filter(|p| !p.is_empty()).map(String::from).collect(),
                None => apps::taskbar_pins(),
            };
            for p in pins {
                let a = AppRef::from_launch(&p);
                log::debug!("dock: fixado {:?} exe={:?} id={:?} ({p})", a.name, a.exe, a.aumid);
                d.items.push(Item::new(a, true, icon, true));
            }
            d.refresh_windows();
            for it in &mut d.items {
                it.appear.snap(1.0);
            }
            d.place();
            d.refresh_edges();
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            log::info!("dock pronto: {} apps ({} fixados)", d.items.len(), d.items.iter().filter(|i| i.pinned).count());
            Ok(d)
        }
    }

    pub fn init_graphics(&mut self, gpu: &Gpu) -> windows_core::Result<()> {
        self.gfx = None;
        let (w, h) = self.win_px();
        let surface = Surface::new(gpu, self.hwnd, w as u32, h as u32)?;
        let glass = GlassRenderer::new(gpu)?;
        let brush = unsafe { gpu.d2d.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None)? };
        let fonts = Fonts::new(&gpu.dwrite, self.scale)?;
        self.gfx = Some(Gfx { surface, glass, brush, fonts });
        for it in &mut self.items {
            it.icon = None;
            it.icon_tried = false;
        }
        self.dirty = true;
        self.bg_dirty = true;
        Ok(())
    }

    pub fn waitable(&self) -> Option<HANDLE> {
        self.gfx.as_ref().map(|g| g.surface.waitable())
    }

    fn win_px(&self) -> (i32, i32) {
        (self.win_rect.right - self.win_rect.left, self.win_rect.bottom - self.win_rect.top)
    }

    fn win_dip(&self) -> (f32, f32) {
        let (w, h) = self.win_px();
        (w as f32 / self.scale, h as f32 / self.scale)
    }

    /// Onde a janela fica: embaixo do monitor (ou em cima da barra do Windows, se ela estiver lá).
    pub fn place(&mut self) {
        for _ in 0..2 {
            let info = sys::monitor_info(self.hmon);
            let m = info.rcMonitor;
            let r = if self.mini_now() {
                let h = (MINI_WIN_H * self.scale).round() as i32;
                RECT { left: m.left, top: m.top, right: m.right, bottom: m.top + h }
            } else {
                let bottom = if self.taskbar_hidden { m.bottom } else { info.rcWork.bottom.min(m.bottom) };
                let h = (WIN_H * self.scale).round() as i32;
                RECT { left: m.left, top: bottom - h, right: m.right, bottom }
            };
            if r == self.win_rect {
                break;
            }
            self.win_rect = r;
            self.placing = true;
            unsafe {
                let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE);
            }
            self.placing = false;
            self.need_resize = true;
            self.region = None;
            self.bg_dirty = true;
            self.dirty = true;
            // Outro monitor com outra escala: refaz a conta com a escala nova.
            let sc = unsafe { GetDpiForWindow(self.hwnd) } as f32 / 96.0;
            if (sc - self.scale).abs() < 0.01 {
                break;
            }
            self.scale = sc;
            self.need_fonts = true;
            for it in &mut self.items {
                it.icon_tried = false;
            }
            self.win_rect = RECT::default();
        }
        self.update_appbar();
    }

    /// Tamanho atual dos ícones (pequenininho no mini dock).
    fn ic(&self) -> f32 {
        if self.mini_now() { MINI_ICON } else { self.icon }
    }

    /// Está como mini dock agora (tela cheia no monitor de casa)?
    fn mini_now(&self) -> bool {
        self.mini && !self.visiting
    }

    /// Espaço entre a base dos ícones e a base do corpo.
    fn icon_pad(&self) -> f32 {
        if self.mini_now() { 5.0 } else { 8.0 }
    }

    // ---------- bordas dos outros monitores ----------

    /// Recria as faixinhas de 1 pixel na borda de baixo de cada monitor.
    pub fn refresh_edges(&mut self) {
        unsafe {
            for (h, _) in self.edges.drain(..) {
                let _ = DestroyWindow(h);
            }
            let mons = sys::monitors();
            if !mons.contains(&self.home) {
                // O monitor de casa saiu: o dock vai para o principal.
                self.home = sys::primary_monitor();
                self.hmon = self.home;
                self.visiting = false;
            } else if !mons.contains(&self.hmon) {
                self.hmon = self.home;
                self.visiting = false;
            }
            for mon in mons {
                let m = sys::monitor_info(mon).rcMonitor;
                let Ok(h) = CreateWindowExW(
                    WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED,
                    CLASS_NAME,
                    w!("Vitral Dock (borda)"),
                    WS_POPUP,
                    m.left,
                    m.bottom - 1,
                    m.right - m.left,
                    1,
                    None,
                    None,
                    Some(self.hinst),
                    None,
                ) else {
                    continue;
                };
                // Quase invisível, mas recebe o mouse.
                let _ = SetLayeredWindowAttributes(h, COLORREF(0), 1, LWA_ALPHA);
                if !self.prints {
                    let _ = SetWindowDisplayAffinity(h, WDA_EXCLUDEFROMCAPTURE);
                }
                self.edges.push((h, mon));
            }
        }
        self.show_edges();
    }

    /// Só aparecem as bordas dos monitores onde o dock não está.
    fn show_edges(&self) {
        for (h, mon) in &self.edges {
            unsafe {
                if *mon == self.hmon {
                    let _ = ShowWindow(*h, SW_HIDE);
                } else {
                    let _ = SetWindowPos(*h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW);
                }
            }
        }
    }

    pub fn is_edge(&self, hwnd: HWND) -> bool {
        self.edges.iter().any(|e| e.0 == hwnd)
    }

    /// Mensagens das faixinhas da borda.
    pub fn handle_edge(&mut self, hwnd: HWND, msg: u32) -> Option<LRESULT> {
        let mon = self.edges.iter().find(|e| e.0 == hwnd)?.1;
        match msg {
            WM_MOUSEMOVE => {
                if self.edge_since.map(|e| e.1) != Some(mon) {
                    self.edge_since = Some((Instant::now(), mon));
                }
                let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                unsafe {
                    let _ = TrackMouseEvent(&mut tme);
                }
                Some(LRESULT(0))
            }
            0x02A3 /* WM_MOUSELEAVE */ => {
                if self.edge_since.is_some_and(|e| e.1 == mon) {
                    self.edge_since = None;
                }
                Some(LRESULT(0))
            }
            WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_PAINT => {
                // Pinta (nada) de verdade: só validar não basta numa janela em camadas.
                unsafe {
                    use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
                    let mut ps = PAINTSTRUCT::default();
                    let _ = BeginPaint(hwnd, &mut ps);
                    let _ = EndPaint(hwnd, &ps);
                }
                Some(LRESULT(0))
            }
            WM_ERASEBKGND => Some(LRESULT(1)),
            _ => None,
        }
    }

    /// O mouse ainda está encostado na borda (de baixo, ou de cima no mini dock) do monitor?
    fn cursor_on_edge(&self, mon: HMONITOR) -> Option<POINT> {
        let m = sys::monitor_info(mon).rcMonitor;
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p).ok()? };
        let top = mon == self.hmon && self.mini_now();
        on_edge(m, p, top).then_some(p)
    }

    /// Mostra o dock pela borda, levando-o para aquele monitor se preciso.
    fn reveal(&mut self, mon: HMONITOR, p: POINT) {
        if mon != self.hmon {
            self.move_to(mon);
        }
        self.edge_reveal = true;
        self.left_at = None;
        self.mouse = Some(((p.x - self.win_rect.left) as f32 / self.scale, (p.y - self.win_rect.top) as f32 / self.scale));
        let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
        self.tracking = unsafe { TrackMouseEvent(&mut tme).is_ok() };
        self.force_raise();
        self.dirty = true;
    }

    /// Leva o dock (escondido) para outro monitor.
    fn move_to(&mut self, mon: HMONITOR) {
        log::info!("dock: indo para outro monitor{}", if mon == self.home { " (de volta para casa)" } else { "" });
        drop(self.preview.take());
        self.hover_item = None;
        self.mouse = None;
        self.hmon = mon;
        self.visiting = mon != self.home;
        let ic = self.ic();
        for it in &mut self.items {
            it.size.snap(ic);
        }
        self.hide.snap(1.0);
        self.win_rect = RECT::default();
        self.place();
        self.show_edges();
    }


    /// Reserva o espaço do dock na tela (janelas maximizadas param em cima dele) quando
    /// a barra do Windows está escondida e o dock não se esconde sozinho.
    fn update_appbar(&mut self) {
        // Em tela cheia o dock só se esconde e mantém o espaço (como a barra do Windows).
        let want = self.taskbar_hidden && self.autohide == AutoHide::Never;
        {
            let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: self.hwnd, ..Default::default() };
            if want && !self.appbar {
                abd.uCallbackMessage = WM_APP_DOCK_APPBAR;
                crate::tray::appbar_msg(ABM_NEW, &mut abd);
                self.appbar = true;
            }
            if !want && self.appbar {
                crate::tray::appbar_msg(ABM_REMOVE, &mut abd);
                self.appbar = false;
                return;
            }
            if want {
                let m = sys::monitor_info(self.home).rcMonitor;
                let h = ((self.icon + 16.0 + BOTTOM) * sys::monitor_scale(self.home)).round() as i32;
                abd.uEdge = ABE_BOTTOM;
                abd.rc = RECT { left: m.left, top: m.bottom - h, right: m.right, bottom: m.bottom };
                crate::tray::appbar_msg(ABM_QUERYPOS, &mut abd);
                abd.rc.top = abd.rc.bottom - h;
                crate::tray::appbar_msg(ABM_SETPOS, &mut abd);
            }
        }
    }

    pub fn destroy(&mut self) {
        if self.appbar {
            {
                let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: self.hwnd, ..Default::default() };
                crate::tray::appbar_msg(ABM_REMOVE, &mut abd);
            }
            self.appbar = false;
        }
        unsafe {
            for (h, _) in self.edges.drain(..) {
                let _ = DestroyWindow(h);
            }
            let _ = DeregisterShellHookWindow(self.hwnd);
            let _ = DestroyWindow(self.hwnd);
        }
        self.gfx = None;
    }

    // ---------- modelo ----------

    fn pinned_count(&self) -> usize {
        self.items.iter().filter(|i| i.pinned).count()
    }

    /// Relê as janelas abertas e distribui pelos apps.
    pub fn refresh_windows(&mut self) {
        crate::watchdog::busy(crate::watchdog::Ui::Dock);
        struct S {
            own: u32,
            out: Vec<HWND>,
        }
        unsafe extern "system" fn each(h: HWND, lp: LPARAM) -> windows_core::BOOL {
            let s = unsafe { &mut *(lp.0 as *mut S) };
            if apps::is_app_window(h, s.own) {
                s.out.push(h);
            }
            TRUE
        }
        let mut s = S { own: self.own_pid, out: Vec::new() };
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut s as *mut _ as isize));
        }
        let alive: std::collections::HashSet<isize> = s.out.iter().map(|h| h.0 as isize).collect();
        self.cache.retain(|k, _| alive.contains(k));
        for it in &mut self.items {
            it.windows.clear();
        }
        for h in s.out {
            let w = self.cache.entry(h.0 as isize).or_insert_with(|| apps::describe(h)).clone();
            match self.items.iter_mut().find(|i| i.app.owns(&w)) {
                Some(it) => it.windows.push(h),
                None => {
                    let mut it = Item::new(AppRef::from_window(&w), false, self.ic(), false);
                    it.windows.push(h);
                    log::info!("dock: app aberto {}", it.app.name);
                    log::debug!("dock:   exe={:?} id={:?}", w.exe, w.aumid);
                    self.items.push(it);
                }
            }
        }
        for it in &mut self.items {
            it.badge = it
                .windows
                .iter()
                .filter_map(|h| self.cache.get(&(h.0 as isize)))
                .filter_map(|w| apps::badge_count(&w.title, &it.app.name))
                .max()
                .unwrap_or(0);
            if !it.windows.is_empty() {
                it.bounce_until = None;
                if it.removing() {
                    it.appear.target = 1.0;
                }
            } else {
                it.attention = false;
                if !it.pinned {
                    it.appear.target = 0.0;
                }
            }
        }
        self.dirty = true;
    }

    fn save_pins(&self, settings: &mut Settings) {
        let v: Vec<&str> = self.items.iter().filter(|i| i.pinned).map(|i| i.app.launch.as_str()).filter(|s| !s.is_empty()).collect();
        settings.set("dock_fixados", &v.join("|"));
        if let Err(e) = settings.save() {
            log::warn!("dock: não deu para salvar os fixados: {e}");
        }
    }

    // ---------- geometria (DIP, relativo à janela) ----------

    fn body_h(&self) -> f32 {
        if self.mini_now() { MINI_ICON + 10.0 } else { self.icon + 16.0 }
    }

    /// Parte de baixo do corpo, já com o deslize de esconder (no mini dock, desliza para cima).
    fn body_bottom(&self) -> f32 {
        if self.mini_now() {
            let top = MINI_TOP - self.hide.value * (self.body_h() + MINI_TOP + 6.0);
            return top + self.body_h();
        }
        let (_, h) = self.win_dip();
        h - BOTTOM + self.hide.value * (self.body_h() + BOTTOM + 6.0)
    }

    /// Índice depois do qual vai a linha separando fixados de abertos.
    fn separator_after(&self) -> Option<usize> {
        let p = self.pinned_count();
        let others = self.items.iter().filter(|i| !i.pinned && i.appear.value > 0.01).count();
        (p > 0 && others > 0).then(|| p - 1)
    }

    /// Centros dos ícones sem ampliação (para a onda não "tremer").
    fn base_centers(&self) -> Vec<f32> {
        let (w, _) = self.win_dip();
        let sep = self.separator_after();
        let mut total = PAD * 2.0 - GAP;
        for (i, it) in self.items.iter().enumerate() {
            total += (self.ic() + GAP) * it.appear.value;
            if sep == Some(i) {
                total += SEP_W;
            }
        }
        let mut x = (w - total) * 0.5 + PAD;
        let mut out = Vec::with_capacity(self.items.len());
        for (i, it) in self.items.iter().enumerate() {
            let slot = (self.ic() + GAP) * it.appear.value;
            out.push(x + self.ic() * 0.5 * it.appear.value);
            x += slot;
            if sep == Some(i) {
                x += SEP_W;
            }
        }
        out
    }

    /// Posições atuais: (centro x, tamanho) de cada ícone e o corpo (x, largura).
    fn layout(&self) -> (Vec<(f32, f32)>, f32, f32) {
        let (w, _) = self.win_dip();
        let sep = self.separator_after();
        let sizes: Vec<f32> = self.items.iter().map(|i| i.size.value * i.appear.value).collect();
        let mut total = PAD * 2.0 - GAP;
        for (i, (s, it)) in sizes.iter().zip(&self.items).enumerate() {
            total += s + GAP * it.appear.value;
            if sep == Some(i) {
                total += SEP_W;
            }
        }
        let total = total.max(self.ic() + PAD * 2.0);
        let left = (w - total) * 0.5;
        let mut x = left + PAD;
        let mut out = Vec::with_capacity(sizes.len());
        for (i, (s, it)) in sizes.iter().zip(&self.items).enumerate() {
            out.push((x + s * 0.5, *s));
            x += s + GAP * it.appear.value;
            if sep == Some(i) {
                x += SEP_W;
            }
        }
        (out, left, total)
    }

    /// Onde está (na tela) o ícone do app desta janela; sem ícone, o meio do dock.
    pub fn icon_rect_for(&self, h: HWND) -> Option<RECT> {
        if self.win_rect.right <= self.win_rect.left {
            return None;
        }
        let (pos, left, total) = self.layout();
        let s = self.scale;
        let (cx, size) = match self.items.iter().position(|i| i.windows.contains(&h)) {
            Some(i) => *pos.get(i)?,
            None => (left + total * 0.5, self.ic()),
        };
        let cy = self.body_bottom() - self.body_h() * 0.5;
        let half = size * 0.5;
        Some(RECT {
            left: self.win_rect.left + ((cx - half) * s) as i32,
            top: self.win_rect.top + ((cy - half) * s) as i32,
            right: self.win_rect.left + ((cx + half) * s) as i32,
            bottom: self.win_rect.top + ((cy + half) * s) as i32,
        })
    }

    fn body_shape(&self) -> ShapeRect {
        let (_, left, total) = self.layout();
        let h = self.body_h();
        let bottom = self.body_bottom();
        ShapeRect { x: left * self.scale, y: (bottom - h) * self.scale, w: total * self.scale, h: h * self.scale }
    }

    /// Ícone sob o mouse.
    fn hit(&self, x: f32, y: f32) -> Option<usize> {
        let (pos, _, _) = self.layout();
        let bottom = self.body_bottom();
        let pad = self.icon_pad();
        for (i, (cx, s)) in pos.iter().enumerate() {
            let top = bottom - pad - s - 6.0;
            if x >= cx - s * 0.5 - GAP * 0.5 && x <= cx + s * 0.5 + GAP * 0.5 && y >= top && y <= bottom {
                return Some(i);
            }
        }
        None
    }

    fn hovered(&self) -> bool {
        self.mouse.is_some()
    }

    fn update_targets(&mut self) {
        self.params.corner_radius = if self.mini_now() { 12.0 } else { 20.0 };
        let base = self.base_centers();
        let mx = if self.magnify && !crate::appearance::reduced_motion() && self.dragging.is_none() && !self.mini_now() { self.mouse.map(|m| m.0) } else { None };
        let icon = self.ic();
        for (it, c) in self.items.iter_mut().zip(base) {
            let k = mx.map(|x| ease_wave((x - c) / (icon + GAP))).unwrap_or(0.0);
            it.size.target = icon * (1.0 + (MAG - 1.0) * k * k.sqrt());
        }
        // Esconder: em tela cheia sempre; senão conforme o modo.
        // Em outro monitor e no mini dock: só aparece pela borda.
        let want_hidden = if self.visiting {
            true
        } else if self.mini {
            !self.mini_always
        } else {
            match self.autohide {
                AutoHide::Never => false,
                AutoHide::Smart => self.overlap,
                AutoHide::Always => true,
            }
        };
        let grace = self.left_at.is_some_and(|t| t.elapsed() < HIDE_GRACE);
        let show = self.hovered() || grace || self.dragging.is_some() || self.preview.is_some();
        self.hide.target = if want_hidden && !show { 1.0 } else { 0.0 };
    }

    fn animating(&self) -> bool {
        !self.hide.is_settled()
            || self.items.iter().any(|i| !i.size.is_settled() || !i.appear.is_settled() || i.bounce_until.is_some())
    }

    /// Quando acordar: None = dormir até chegar mensagem.
    pub fn next_wake(&mut self, now: Instant, capture_min: Duration, live: bool) -> Option<Instant> {
        if let Some(t) = self.windows_dirty {
            if now >= t {
                self.windows_dirty = None;
                self.refresh_windows();
            }
        }
        if self.left_at.is_some_and(|t| now.duration_since(t) >= HIDE_GRACE) {
            self.left_at = None;
            self.dirty = true;
        }
        let mut wake: Option<Instant> = self.windows_dirty;
        // Mouse encostado na borda: depois de um instante, o dock aparece (até em outro monitor).
        if let Some((t, mon)) = self.edge_since {
            let due = t + EDGE_DWELL;
            if now >= due {
                self.edge_since = None;
                if let Some(p) = self.cursor_on_edge(mon) {
                    self.reveal(mon, p);
                }
            } else {
                wake = Some(wake.map_or(due, |w| w.min(due)));
            }
        }
        if self.hide.value > 0.98 && self.mouse.is_none() && self.dragging.is_none() {
            if self.edge_reveal {
                self.edge_reveal = false;
                self.region = None;
            }
            // A visita a outro monitor acabou (o dock escondeu): volta para casa.
            if self.visiting && self.hide.target == 1.0 && self.edge_since.is_none() {
                self.move_to(self.home);
            }
        }
        // Miniaturas: fecham pouco depois de o mouse sair do dock e delas.
        let inside = self.hovered() || self.preview.as_ref().is_some_and(|p| p.mouse.is_some());
        if inside {
            self.preview_away = None;
        } else if self.preview.is_some() || self.hover_item.is_some() {
            let t = *self.preview_away.get_or_insert(now);
            if now.duration_since(t) >= PREVIEW_CLOSE {
                drop(self.preview.take());
                self.hover_item = None;
                self.preview_away = None;
                self.dirty = true;
            } else {
                wake = Some(wake.map_or(t + PREVIEW_CLOSE, |w| w.min(t + PREVIEW_CLOSE)));
            }
        }
        if self.preview_changes(now) {
            self.dirty = true;
        } else if let (Some((_, t)), None) = (self.hover_item, &self.preview) {
            if self.preview_target(t + PREVIEW_DELAY).is_some() {
                let t = t + PREVIEW_DELAY;
                wake = Some(wake.map_or(t, |w| w.min(t)));
            }
        }
        if let Some(p) = &self.preview {
            if p.dirty {
                self.dirty = true;
            } else if live && p.needs_bg() {
                let t = p.last_bg() + capture_min;
                if now >= t {
                    self.dirty = true;
                } else {
                    wake = Some(wake.map_or(t, |w| w.min(t)));
                }
            }
        }
        self.update_targets();
        if self.dirty || self.animating() {
            return Some(now);
        }
        if let Some(t) = self.left_at {
            let t = t + HIDE_GRACE;
            wake = Some(wake.map_or(t, |w| w.min(t)));
        }
        if live && self.bg_dirty && self.hide.value < 0.99 {
            let t = self.last_bg + capture_min;
            if now >= t {
                return Some(now);
            }
            wake = Some(wake.map_or(t, |w| w.min(t)));
        }
        wake
    }

    // ---------- desenho ----------

    fn apply_region(&mut self) {
        let s = self.scale;
        let (wpx, hpx) = self.win_px();
        let mini = self.mini_now();
        // Faixa inteira da borda (quando apareceu pela borda): dá para deslizar até o dock.
        let mut band = (0, 0);
        let key = if self.hide.value > 0.98 && !self.hovered() {
            // Escondido: só uma linha de 1 pixel na borda para o mouse fazer o dock voltar.
            if mini { (0, 0, wpx, 1, 0) } else { (0, hpx - 1, wpx, 1, 0) }
        } else if self.hovered() || self.dragging.is_some() {
            // Com o mouse em cima: corpo + ícones ampliados + nome.
            let b = self.body_shape();
            let (top, bottom) = if mini {
                (b.y.max(0.0), b.y + b.h + 40.0 * s)
            } else {
                ((b.y - (self.ic() * (MAG - 1.0) + 46.0) * s).max(0.0), b.y + b.h)
            };
            if self.edge_reveal {
                band = if mini { (0, (b.y + b.h) as i32 + 1) } else { (b.y as i32, hpx - b.y as i32) };
            }
            (b.x as i32 - (SIDE * s * 0.5) as i32, top as i32, (b.w + SIDE * s) as i32, (bottom - top) as i32 + 1, 0)
        } else {
            let b = self.body_shape();
            (b.x as i32, b.y as i32, b.w as i32, b.h as i32, (self.params.corner_radius * s * 2.0) as i32)
        };
        let full = (key.0, key.1, key.2, key.3, key.4, band.0, band.1);
        if self.region == Some(full) {
            return;
        }
        self.region = Some(full);
        unsafe {
            let rgn = if key.4 > 0 {
                CreateRoundRectRgn(key.0, key.1, key.0 + key.2 + 1, key.1 + key.3 + 1, key.4, key.4)
            } else {
                CreateRectRgn(key.0, key.1, key.0 + key.2, key.1 + key.3)
            };
            if band.1 > 0 {
                let extra = CreateRectRgn(0, band.0, wpx, band.0 + band.1);
                CombineRgn(Some(rgn), Some(rgn), Some(extra), RGN_OR);
                let _ = DeleteObject(extra.into());
            }
            SetWindowRgn(self.hwnd, Some(rgn), false);
        }
    }

    /// Retângulo do corpo na tela (para a captura do fundo).
    pub fn body_screen(&self) -> RECT {
        let b = self.body_shape();
        let pad = (24.0 * self.scale) as i32;
        RECT {
            left: self.win_rect.left + b.x as i32 - pad,
            top: self.win_rect.top + b.y as i32 - pad,
            right: self.win_rect.left + (b.x + b.w) as i32 + pad,
            bottom: self.win_rect.top + (b.y + b.h) as i32 + pad,
        }
    }

    pub fn frame(&mut self, env: &Env) -> windows_core::Result<()> {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame).as_secs_f32().clamp(1.0 / 240.0, 1.0 / 30.0);
        self.last_frame = now;
        self.update_targets();
        let reduced_motion = crate::appearance::reduced_motion();
        if reduced_motion { self.hide.snap(self.hide.target); } else { self.hide.step(dt); }
        for it in &mut self.items {
            if reduced_motion {
                it.size.snap(it.size.target);
                it.appear.snap(it.appear.target);
            } else {
                it.size.step(dt);
                it.appear.step(dt);
            }
            if reduced_motion || it.bounce_until.is_some_and(|t| now >= t) {
                it.bounce_until = None;
            }
        }
        // Remove de vez quem terminou de sumir.
        let before = self.items.len();
        self.items.retain(|i| !(i.removing() && i.appear.value < 0.02));
        if self.items.len() != before {
            self.pressed = None;
            self.dragging = None;
        }
        self.apply_region();
        self.render(env, now)?;
        self.dirty = false;
        self.update_preview(env, now);
        Ok(())
    }

    // ---------- miniaturas ----------

    /// O ícone cujas miniaturas devem aparecer agora.
    fn preview_target(&self, now: Instant) -> Option<usize> {
        if self.dragging.is_some() || self.pressed.is_some() || self.menu_open || self.hide.value > 0.5 || self.mini_now() {
            return None;
        }
        let (i, since) = self.hover_item?;
        let ready = self.preview.is_some() || now.duration_since(since) >= PREVIEW_DELAY;
        (ready && Some(i) != self.suppress_item && self.items.get(i).is_some_and(|it| !it.windows.is_empty())).then_some(i)
    }

    /// As miniaturas precisam abrir, trocar ou fechar?
    fn preview_changes(&self, now: Instant) -> bool {
        match (self.preview_target(now), &self.preview) {
            (Some(i), Some(p)) => p.item != i || self.items.get(i).is_some_and(|it| it.windows != p.windows),
            (Some(_), None) => true,
            (None, Some(_)) => self.preview_blocked(),
            (None, None) => false,
        }
    }

    /// Fecha as miniaturas mesmo com o mouse por perto (arrastando, menu, ícone sem janelas…).
    fn preview_blocked(&self) -> bool {
        self.dragging.is_some()
            || self.pressed.is_some()
            || self.menu_open
            || self.hide.value > 0.5
            || self.mini_now()
            || self.hover_item.is_some_and(|(i, _)| Some(i) == self.suppress_item || self.items.get(i).is_none_or(|it| it.windows.is_empty()))
    }

    fn update_preview(&mut self, env: &Env, now: Instant) {
        match self.preview_target(now) {
            Some(i) => {
                let wins = self.items[i].windows.clone();
                if !self.preview.as_ref().is_some_and(|p| p.item == i && p.windows == wins) {
                    drop(self.preview.take());
                    let (pos, _, _) = self.layout();
                    let s = self.scale;
                    // Acima do ícone ampliado e do nome dele.
                    let lift = if self.magnify { self.ic() * (MAG - 1.0) + 34.0 } else { 10.0 };
                    let anchor = self.win_rect.left + (pos.get(i).map_or(0.0, |p| p.0) * s) as i32;
                    let bottom = self.win_rect.top + ((self.body_bottom() - self.body_h() - lift) * s) as i32;
                    match Preview::new(env.gpu, i, &wins, anchor, bottom, self.hmon, s, self.prints) {
                        Ok(p) => self.preview = Some(p),
                        Err(e) => log::warn!("dock: miniaturas falharam: {e}"),
                    }
                }
            }
            None if self.preview.is_some() && self.preview_blocked() => drop(self.preview.take()),
            None => {}
        }
        if let Some(p) = &mut self.preview {
            let bg = env.live && p.needs_bg() && now >= p.last_bg() + Duration::from_millis(env.quality.min_capture_interval_ms());
            if p.dirty || bg {
                if let Err(e) = p.draw(env.gpu, env.capture, env.quality) {
                    log::warn!("dock: erro nas miniaturas: {e}");
                    drop(self.preview.take());
                }
            }
        }
    }

    pub fn preview_hwnd(&self) -> Option<HWND> {
        self.preview.as_ref().map(|p| p.hwnd())
    }

    pub fn preview_screen(&self) -> Option<RECT> {
        self.preview.as_ref().map(|p| p.screen_rect())
    }

    /// A captura viu mudança atrás do dock ou das miniaturas.
    pub fn on_capture(&mut self) {
        self.bg_dirty = true;
        if let Some(p) = &mut self.preview {
            p.mark_bg_dirty();
        }
    }

    /// Mensagens da janela das miniaturas.
    pub fn handle_preview(&mut self, msg: u32, wp: WPARAM, lp: LPARAM) -> Option<LRESULT> {
        let p = self.preview.as_mut()?;
        let (r, action) = p.handle(msg, wp, lp);
        match action {
            preview::Action::None => {}
            preview::Action::Activate(h) => {
                apps::activate(h);
                self.suppress_item = self.hover_item.map(|(i, _)| i);
                drop(self.preview.take());
            }
            preview::Action::Close(h) => {
                apps::close(h);
                self.schedule_refresh(300);
            }
        }
        self.dirty = true;
        r
    }

    fn render(&mut self, env: &Env, now: Instant) -> windows_core::Result<()> {
        let s = self.scale;
        let shape = self.body_shape();
        let (pos, _, _) = self.layout();
        let body_bottom = self.body_bottom();
        let sep = self.separator_after();
        let hover = self.mouse.and_then(|(x, y)| self.hit(x, y));
        let fg = self.foreground;
        let body_h = self.body_h();
        // Fora do monitor de casa (sem captura de lá) e em tela cheia: vidro sem captura.
        let live = env.live && self.hide.value < 0.99 && !self.visiting && !self.mini;
        let mini = self.mini_now();
        let pad = self.icon_pad();
        let magnify = self.magnify && !crate::appearance::reduced_motion();
        let pressed = self.pressed.filter(|_| self.dragging.is_none()).map(|p| p.0);
        let fade = (1.0 - self.hide.value * 0.5).clamp(0.0, 1.0);
        let win_w = self.win_dip().0;

        // Ícones que ainda não foram carregados.
        let need_resize = std::mem::take(&mut self.need_resize);
        let (wpx, hpx) = self.win_px();
        let Some(g) = self.gfx.as_mut() else { return Ok(()) };
        if need_resize {
            g.surface.resize(env.gpu, wpx as u32, hpx as u32)?;
        }
        if std::mem::take(&mut self.need_fonts) {
            g.fonts = Fonts::new(&env.gpu.dwrite, s)?;
        }
        for it in &mut self.items {
            if !it.icon_tried {
                it.icon_tried = true;
                crate::watchdog::busy(crate::watchdog::Ui::Dock);
                let px = ((self.icon * MAG * s).ceil() as u32).clamp(32, 256);
                it.icon = apps::load_icon(env.gpu, &it.app, px);
                if it.icon.is_none() {
                    log::info!("dock: sem ícone para {}", it.app.name);
                }
            }
        }

        if live && self.bg_dirty {
            if let Some(cap) = env.capture {
                if let Some((srv, mapping)) = cap.mirror() {
                    let mon = mapping.monitor;
                    let r = {
                        let b = shape;
                        let pad = (24.0 * s) as i32;
                        RECT {
                            left: self.win_rect.left + b.x as i32 - pad,
                            top: self.win_rect.top + b.y as i32 - pad,
                            right: self.win_rect.left + (b.x + b.w) as i32 + pad,
                            bottom: self.win_rect.top + (b.y + b.h) as i32 + pad,
                        }
                    };
                    let region = RECT {
                        left: r.left.max(mon.left),
                        top: r.top.max(mon.top),
                        right: r.right.min(mon.right),
                        bottom: r.bottom.min(mon.bottom),
                    };
                    if region.right > region.left && region.bottom > region.top {
                        g.glass.update_background(env.gpu, &srv, &mapping, region, env.quality)?;
                    }
                    self.bg_dirty = false;
                    self.last_bg = Instant::now();
                }
            }
        }

        let cursor = self.mouse.map(|(x, y)| (x * s, y * s));
        g.glass.composite(
            env.gpu,
            g.surface.rtv(),
            g.surface.width,
            g.surface.height,
            (self.win_rect.left, self.win_rect.top),
            shape,
            cursor,
            &crate::appearance::rendered(self.params),
            live,
            s,
        );

        let d2d = &env.gpu.d2d;
        unsafe {
            d2d.SetTarget(g.surface.d2d_target());
            d2d.BeginDraw();
            let ctx = draw::Ctx { d2d, brush: &g.brush, fonts: &g.fonts, scale: s, alpha: 1.0 };
            // Linha separando fixados de abertos.
            if let Some(i) = sep {
                if let (Some(a), Some(b)) = (pos.get(i), pos.get(i + 1)) {
                    let x = ((a.0 + a.1 * 0.5) + (b.0 - b.1 * 0.5)) * 0.5;
                    let inset = if mini { 8.0 } else { 14.0 };
                    ctx.white(0.22 * fade);
                    ctx.fill_round(rect(x * s - 0.5 * s, (body_bottom - body_h + inset) * s, 1.0 * s, (body_h - inset * 2.0) * s), 0.0);
                }
            }
            for (i, (it, (cx, size))) in self.items.iter().zip(&pos).enumerate() {
                if *size < 1.0 {
                    continue;
                }
                let mut bottom = body_bottom - pad;
                if let (Some(until), false) = (it.bounce_until, mini) {
                    let t = now.duration_since(it.bounce_start).as_secs_f32();
                    let left = until.saturating_duration_since(now).as_secs_f32();
                    bottom -= (t * std::f32::consts::PI * 2.4).sin().abs() * 16.0 * (left / 4.0).min(1.0);
                }
                let mut x = *cx;
                let dragged = self.dragging == Some(i);
                if dragged {
                    if let Some((mx, my)) = self.mouse {
                        x = mx;
                        bottom = bottom.min(my + size * 0.5);
                    }
                }
                // Apertado: o ícone encolhe um pouquinho (resposta ao clique).
                let down = pressed == Some(i);
                let sz = size * if down { 0.86 } else { 1.0 };
                let cy = bottom - size * 0.5;
                let r = rect((x - sz * 0.5) * s, (cy - sz * 0.5) * s, sz * s, sz * s);
                let alpha = it.appear.value.clamp(0.0, 1.0) * if dragged { 0.85 } else { 1.0 } * fade;
                // Sombra macia embaixo do ícone (três elipses sobrepostas fazem o desfoque).
                if !mini && sz > 12.0 {
                    for (f, a) in [(1.0f32, 0.06f32), (0.78, 0.08), (0.56, 0.10)] {
                        ctx.color(0.0, 0.0, 0.0, a * alpha);
                        d2d.FillEllipse(
                            &D2D1_ELLIPSE { point: Vector2 { x: x * s, y: (bottom - 0.5) * s }, radiusX: sz * 0.44 * f * s, radiusY: (sz * 0.09 * f + 1.0) * s },
                            &g.brush,
                        );
                    }
                }
                // Sem ampliação: um brilho discreto atrás do ícone sob o mouse.
                if (!magnify || mini) && hover == Some(i) && !dragged {
                    let e = if mini { 3.0 } else { 5.0 };
                    ctx.white(0.13 * fade);
                    ctx.fill_round(rect((x - sz * 0.5 - e) * s, (cy - sz * 0.5 - e) * s, (sz + e * 2.0) * s, (sz + e * 2.0) * s), (sz * 0.24 + e) * s);
                }
                let bmp_alpha = alpha * if down { 0.82 } else { 1.0 };
                match &it.icon {
                    Some(bmp) => {
                        d2d.DrawBitmap(bmp, Some(&r), bmp_alpha, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
                    }
                    None => {
                        ctx.color(0.35, 0.38, 0.45, 0.9 * bmp_alpha);
                        ctx.fill_round(r, sz * 0.22 * s);
                        ctx.white(0.9 * bmp_alpha);
                        let letter: String = it.app.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                        text::draw(d2d, if mini { &g.fonts.small } else { &g.fonts.title }, &g.brush, &letter, r);
                    }
                }
                // Não lidas: bolinha vermelha com o número no canto do ícone.
                if it.badge > 0 && !dragged {
                    let label = if it.badge > 99 { "99+".to_string() } else { it.badge.to_string() };
                    let d = (sz * 0.36).clamp(14.0, 22.0);
                    let w = d + (label.chars().count().saturating_sub(1) as f32) * d * 0.38;
                    let bx = x + sz * 0.5 - w * 0.62;
                    let by = cy - sz * 0.5 - d * 0.28;
                    ctx.color(0.0, 0.0, 0.0, 0.25 * fade);
                    ctx.fill_round(rect((bx - 1.0) * s, (by - 1.0) * s, (w + 2.0) * s, (d + 2.0) * s), (d * 0.5 + 1.0) * s);
                    ctx.color(0.93, 0.23, 0.21, fade);
                    ctx.fill_round(rect(bx * s, by * s, w * s, d * s), d * 0.5 * s);
                    ctx.white(fade);
                    text::draw(d2d, &g.fonts.small, &g.brush, &label, rect(bx * s, by * s, w * s, d * s));
                }
                // Indicador de aberto: pontinhos (um por janela, até 3); o app em foco ganha um traço
                // mais longo e claro; laranja quando pede atenção.
                if !it.windows.is_empty() && !dragged {
                    let focused = it.windows.contains(&fg);
                    let n = it.windows.len().min(3) as f32;
                    let dot = if mini { 3.0 } else { 4.0 };
                    let step = dot + if mini { 2.5 } else { 3.0 };
                    let y = body_bottom - if mini { 3.5 } else { 5.5 };
                    let a = if it.attention || focused { 0.95 } else { 0.55 } * fade;
                    if it.attention {
                        ctx.color(1.0, 0.62, 0.25, a);
                    } else {
                        ctx.white(a);
                    }
                    if focused && !it.attention {
                        let w = dot * 3.0 + (n - 1.0) * step;
                        ctx.fill_round(rect((cx - w * 0.5) * s, y * s, w * s, dot * 0.75 * s), dot * 0.4 * s);
                    } else {
                        let w = dot + (n - 1.0) * step;
                        for k in 0..n as usize {
                            let dx = cx - w * 0.5 + k as f32 * step;
                            ctx.fill_round(rect(dx * s, y * s, dot * s, dot * 0.75 * s), dot * 0.4 * s);
                        }
                    }
                }
            }
            // Nome do app sob o mouse (embaixo no mini dock), com a largura real do texto.
            if let (Some(i), None, false) = (hover, self.dragging, self.menu_open) {
                if let (Some(it), Some((cx, size))) = (self.items.get(i), pos.get(i)) {
                    let label = if it.windows.len() > 1 { format!("{} ({})", it.app.name, it.windows.len()) } else { it.app.name.clone() };
                    let u: Vec<u16> = label.encode_utf16().collect();
                    let text_w = env
                        .gpu
                        .dwrite
                        .CreateTextLayout(&u, &g.fonts.button, 4000.0, 100.0)
                        .and_then(|l| {
                            let mut m = windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_METRICS::default();
                            l.GetMetrics(&mut m).map(|_| m.width / s)
                        })
                        .unwrap_or(label.chars().count() as f32 * 7.2);
                    let tw = (text_w + 26.0).clamp(44.0, 360.0);
                    let th = 26.0;
                    let top = if mini { body_bottom + 6.0 } else { body_bottom - pad - size - 36.0 };
                    let lx = (cx - tw * 0.5).clamp(4.0, (win_w - tw - 4.0).max(4.0));
                    ctx.color(0.0, 0.0, 0.0, 0.20 * fade);
                    ctx.fill_round(rect((lx - 1.0) * s, (top + 1.5) * s, (tw + 2.0) * s, th * s), 10.0 * s);
                    ctx.color(0.07, 0.08, 0.10, 0.90 * fade);
                    let lr = rect(lx * s, top * s, tw * s, th * s);
                    ctx.fill_round(lr, 9.0 * s);
                    ctx.white(0.12 * fade);
                    d2d.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: lr, radiusX: 9.0 * s, radiusY: 9.0 * s }, &g.brush, 1.0, None);
                    ctx.white(0.96 * fade);
                    text::draw(d2d, &g.fonts.button, &g.brush, &label, lr);
                }
            }
            let end = d2d.EndDraw(None, None);
            d2d.SetTarget(None);
            end?;
        }
        g.surface.present()?;
        self.frames += 1;
        if let Some(c) = env.capture {
            c.note_present();
        }
        Ok(())
    }

    // ---------- eventos ----------

    /// Tela cheia no monitor de casa: vira o mini dock no topo (aparece ao encostar no topo).
    /// Jogo em tela cheia exclusiva: some de vez (nada desenha por cima dele).
    pub fn set_fullscreen(&mut self, fs: bool, game: bool) {
        let game = fs && game;
        if fs == self.fullscreen && game == self.game {
            return;
        }
        self.fullscreen = fs;
        self.game = game;
        let mini = fs && !game;
        if mini != self.mini {
            self.mini = mini;
            log::info!("dock: {}", if mini { "tela cheia, mini dock no topo" } else { "de volta embaixo" });
            drop(self.preview.take());
            self.hover_item = None;
            self.mouse = None;
            self.edge_reveal = false;
            self.edge_since = None;
            if self.visiting {
                self.hmon = self.home;
                self.visiting = false;
            }
            let ic = self.ic();
            for it in &mut self.items {
                it.size.snap(ic);
            }
            self.hide.snap(1.0);
            self.win_rect = RECT::default();
            self.place();
            self.show_edges();
        }
        unsafe {
            let _ = ShowWindow(self.hwnd, if game { SW_HIDE } else { SW_SHOWNOACTIVATE });
        }
        self.update_appbar();
        self.dirty = true;
    }

    /// Alguma janela (maximizada ou não) encosta no dock? (para o modo inteligente)
    pub fn check_overlap(&mut self) {
        if self.autohide != AutoHide::Smart {
            return;
        }
        let ov = unsafe {
            let fg = GetForegroundWindow();
            let mut r = RECT::default();
            let mut ov = false;
            if !fg.is_invalid() && apps::is_app_window(fg, self.own_pid) && !IsIconic(fg).as_bool() && GetWindowRect(fg, &mut r).is_ok() {
                // Área que o dock ocupa aparecendo (largura máxima atual, altura do corpo).
                let b = self.body_shape();
                let top = self.win_rect.bottom - ((self.body_h() + BOTTOM) * self.scale) as i32;
                let left = self.win_rect.left + b.x as i32;
                let right = left + b.w as i32;
                ov = r.bottom > top && r.top < self.win_rect.bottom && r.right > left && r.left < right;
            }
            ov
        };
        if ov != self.overlap {
            self.overlap = ov;
            self.dirty = true;
        }
    }

    pub fn raise(&self) {
        if self.menu_open || self.game {
            return;
        }
        self.force_raise();
    }

    fn force_raise(&self) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER);
        }
    }

    fn launch(&mut self, i: usize) {
        let Some(it) = self.items.get_mut(i) else { return };
        apps::launch(&it.app.launch);
        it.bounce_start = Instant::now();
        it.bounce_until = Some(Instant::now() + Duration::from_secs(4));
        self.dirty = true;
    }

    fn click(&mut self, i: usize) {
        let Some(it) = self.items.get(i) else { return };
        if it.windows.is_empty() {
            self.launch(i);
            return;
        }
        let fg = unsafe { GetForegroundWindow() };
        let wins = it.windows.clone();
        match wins.iter().position(|h| *h == fg) {
            Some(_) if wins.len() == 1 => apps::minimize(fg),
            // Várias janelas e uma já está na frente: vai para a mais antiga (dá a volta em todas).
            Some(_) => apps::activate(*wins.last().unwrap()),
            None => apps::activate(wins[0]),
        }
        if let Some(it) = self.items.get_mut(i) {
            it.attention = false;
        }
    }

    /// Mensagens da janela do dock. Devolve o que a ilha precisa fazer.
    pub fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM, settings: &mut Settings) -> (Option<LRESULT>, Request) {
        let s = self.scale;
        let pt = || ((lp.0 & 0xffff) as i16 as f32 / s, ((lp.0 >> 16) & 0xffff) as i16 as f32 / s);
        let mut req = Request::None;
        let r = match msg {
            WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_MOUSEMOVE => {
                if self.hide.value > 0.98 && self.mouse.is_none() && self.dragging.is_none() {
                    // Escondido: só aparece se o mouse ficar encostado na borda um instante.
                    if self.edge_since.map(|e| e.1) != Some(self.hmon) {
                        self.edge_since = Some((Instant::now(), self.hmon));
                    }
                    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
                    self.tracking = unsafe { TrackMouseEvent(&mut tme).is_ok() };
                    return (Some(LRESULT(0)), Request::None);
                }
                let (x, y) = pt();
                self.mouse = Some((x, y));
                self.left_at = None;
                // Ícone sob o mouse: depois de um instante, mostra as janelas dele.
                if let Some(i) = self.hit(x, y) {
                    if self.hover_item.map(|h| h.0) != Some(i) {
                        let since = if self.preview.is_some() { Instant::now() - PREVIEW_DELAY } else { Instant::now() };
                        self.hover_item = Some((i, since));
                        if self.suppress_item != Some(i) {
                            self.suppress_item = None;
                        }
                    }
                }
                if !self.tracking {
                    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
                    self.tracking = unsafe { TrackMouseEvent(&mut tme).is_ok() };
                }
                if let (Some((i, px, py)), None) = (self.pressed, self.dragging) {
                    if ((x - px).powi(2) + (y - py).powi(2)).sqrt() > DRAG_START && self.items.get(i).is_some_and(|it| it.pinned) {
                        self.dragging = Some(i);
                    }
                }
                if let Some(i) = self.dragging {
                    // Troca de lugar com o vizinho quando passa do centro dele (só entre fixados).
                    let base = self.base_centers();
                    let pinned = self.pinned_count();
                    if i + 1 < pinned && x > base[i + 1] {
                        self.items.swap(i, i + 1);
                        self.dragging = Some(i + 1);
                        self.pressed = self.pressed.map(|(_, a, b)| (i + 1, a, b));
                    } else if i > 0 && x < base[i - 1] {
                        self.items.swap(i, i - 1);
                        self.dragging = Some(i - 1);
                        self.pressed = self.pressed.map(|(_, a, b)| (i - 1, a, b));
                    }
                }
                self.dirty = true;
                Some(LRESULT(0))
            }
            0x02A3 /* WM_MOUSELEAVE */ => {
                self.tracking = false;
                if self.edge_since.is_some_and(|e| e.1 == self.hmon) {
                    self.edge_since = None;
                }
                if self.dragging.is_none() {
                    self.mouse = None;
                    self.left_at = Some(Instant::now());
                }
                self.dirty = true;
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                let (x, y) = pt();
                if let Some(i) = self.hit(x, y) {
                    drop(self.preview.take());
                    self.suppress_item = Some(i);
                    self.pressed = Some((i, x, y));
                    unsafe {
                        SetCapture(self.hwnd);
                    }
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                let (x, y) = pt();
                unsafe {
                    let _ = ReleaseCapture();
                }
                let pressed = self.pressed.take();
                if let Some(i) = self.dragging.take() {
                    let top = self.body_bottom() - self.body_h();
                    if y < top - REMOVE_ABOVE {
                        if let Some(it) = self.items.get_mut(i) {
                            log::info!("dock: desafixado {}", it.app.name);
                            it.pinned = false;
                            if it.windows.is_empty() {
                                it.appear.target = 0.0;
                            } else {
                                // Continua aberto: vai para o grupo dos abertos.
                                let it = self.items.remove(i);
                                self.items.push(it);
                            }
                        }
                    }
                    self.save_pins(settings);
                } else if let Some((i, _, _)) = pressed {
                    if self.hit(x, y) == Some(i) {
                        self.click(i);
                    }
                }
                if !unsafe { cursor_inside(self.hwnd) } {
                    self.mouse = None;
                    self.left_at = Some(Instant::now());
                }
                self.dirty = true;
                Some(LRESULT(0))
            }
            WM_MBUTTONUP => {
                let (x, y) = pt();
                if let Some(i) = self.hit(x, y) {
                    self.launch(i);
                }
                Some(LRESULT(0))
            }
            WM_RBUTTONUP => {
                let (x, y) = pt();
                req = self.menu(self.hit(x, y), settings);
                Some(LRESULT(0))
            }
            m if m == WM_APP_DOCK_APPBAR => {
                // A posição de alguma barra mudou: ajusta a reserva de espaço.
                if wp.0 as u32 == windows::Win32::UI::Shell::ABN_POSCHANGED {
                    self.update_appbar();
                }
                Some(LRESULT(0))
            }
            m if m == self.shell_msg && self.shell_msg != 0 => {
                let code = wp.0 as u32;
                // "Para onde esta janela minimiza?" (HSHELL_GETMINRECT): o ícone dela no dock.
                // Assim a própria animação do Windows voa até o dock e volta dele.
                if code == 5 && lp.0 != 0 && self.minimize_to_icon {
                    #[repr(C)]
                    struct ShellHookInfo {
                        hwnd: HWND,
                        rc: RECT,
                    }
                    let info = unsafe { &mut *(lp.0 as *mut ShellHookInfo) };
                    if let Some(rc) = self.icon_rect_for(info.hwnd) {
                        let h = info.hwnd;
                        info.rc = rc;
                        // Pedido feito antes de minimizar (a janela ainda não está minimizada): voa até o ícone.
                        unsafe {
                            if !crate::appearance::reduced_motion() && !IsIconic(h).as_bool() && IsWindowVisible(h).as_bool() {
                                let mut from = RECT::default();
                                if GetWindowRect(h, &mut from).is_ok() {
                                    crate::minfx::play(h, from, rc);
                                }
                            }
                        }
                        return (Some(LRESULT(1)), Request::None);
                    }
                    return (Some(LRESULT(0)), Request::None);
                }
                let h = HWND(lp.0 as *mut _);
                match code {
                    // Janela nova, fechada, título mudou.
                    1 | 2 | 6 => {
                        if code == 6 {
                            if let Some(w) = self.cache.get_mut(&(h.0 as isize)) {
                                w.title = apps::window_title(h);
                            }
                        }
                        self.schedule_refresh(if code == 6 { 400 } else { 60 });
                    }
                    // Janela ativada.
                    4 | 0x8004 => {
                        self.foreground = h;
                        if let Some(it) = self.items.iter_mut().find(|i| i.windows.contains(&h)) {
                            it.attention = false;
                            // A ativa vai para a frente da lista do app.
                            if let Some(p) = it.windows.iter().position(|x| *x == h) {
                                let w = it.windows.remove(p);
                                it.windows.insert(0, w);
                            }
                        } else {
                            self.schedule_refresh(60);
                        }
                        self.check_overlap();
                        self.dirty = true;
                    }
                    // Pedindo atenção.
                    0x8006 => {
                        if let Some(it) = self.items.iter_mut().find(|i| i.windows.contains(&h)) {
                            it.attention = h != self.foreground;
                            self.dirty = true;
                        }
                    }
                    _ => {}
                }
                Some(LRESULT(0))
            }
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
                if msg == WM_DISPLAYCHANGE {
                    self.refresh_edges();
                }
                self.place();
                Some(LRESULT(0))
            }
            WM_DPICHANGED if self.placing => Some(LRESULT(0)),
            WM_DPICHANGED => {
                self.scale = (wp.0 & 0xffff) as f32 / 96.0;
                self.win_rect = RECT::default();
                self.place();
                self.need_fonts = true;
                for it in &mut self.items {
                    it.icon_tried = false;
                }
                Some(LRESULT(0))
            }
            _ => None,
        };
        (r, req)
    }

    /// Demonstração: mouse parado em cima do dock (fração da largura do corpo).
    pub fn demo_hover(&mut self, frac: f32) {
        let (_, left, total) = self.layout();
        let y = self.body_bottom() - self.body_h() * 0.5;
        self.mouse = Some((left + total * frac, y));
        self.tracking = true;
        self.dirty = true;
    }

    pub fn schedule_refresh(&mut self, ms: u64) {
        let t = Instant::now() + Duration::from_millis(ms);
        self.windows_dirty = Some(self.windows_dirty.map_or(t, |w| w.min(t)));
    }

    /// Aviso de janela escondida/mostrada pelo Windows (apps da loja, outras áreas de trabalho).
    pub fn on_cloak_change(&mut self) {
        self.schedule_refresh(120);
    }

    fn menu(&mut self, item: Option<usize>, settings: &mut Settings) -> Request {
        const C_WIN: usize = 1000;
        const C_NEW: usize = 1;
        const C_PIN: usize = 2;
        const C_CLOSE: usize = 3;
        const C_HIDE_NEVER: usize = 10;
        const C_HIDE_SMART: usize = 11;
        const C_HIDE_ALWAYS: usize = 12;
        const C_MAG: usize = 13;
        const C_MINI: usize = 14;
        const C_SIZE: usize = 20;
        const C_TASKBAR: usize = 30;
        const C_OFF: usize = 31;
        let check = |on: bool| if on { MF_STRING | MF_CHECKED } else { MF_STRING };
        let cmd = unsafe {
            let Ok(menu) = CreatePopupMenu() else { return Request::None };
            if let Some(it) = item.and_then(|i| self.items.get(i)) {
                for (k, h) in it.windows.iter().enumerate().take(12) {
                    let t = apps::window_title(*h);
                    let t = if t.chars().count() > 60 { format!("{}…", t.chars().take(58).collect::<String>()) } else { t };
                    let _ = AppendMenuW(menu, MF_STRING, C_WIN + k, &crate::text::tw(&t));
                }
                if !it.windows.is_empty() {
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
                }
                let new_label = if it.windows.is_empty() { crate::text::trf("Abrir {}", &it.app.name) } else { "Nova janela".to_string() };
                let _ = AppendMenuW(menu, MF_STRING, C_NEW, &crate::text::tw(&new_label));
                crate::menu::set_icon(menu, C_NEW, '\u{E710}');
                let _ = AppendMenuW(menu, MF_STRING, C_PIN, &crate::text::tw(if it.pinned { "Tirar do dock" } else { "Fixar no dock" }));
                match it.windows.len() {
                    0 => {}
                    1 => {
                        let _ = AppendMenuW(menu, MF_STRING, C_CLOSE, &crate::text::tw("Fechar janela"));
                        crate::menu::set_icon(menu, C_CLOSE, '\u{E711}');
                    }
                    n => {
                        let _ = AppendMenuW(menu, MF_STRING, C_CLOSE, &crate::text::tw(&format!("Fechar as {n} janelas")));
                        crate::menu::set_icon(menu, C_CLOSE, '\u{E711}');
                    }
                }
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            }
            if let Ok(hide) = CreatePopupMenu() {
                let _ = AppendMenuW(hide, check(self.autohide == AutoHide::Never), C_HIDE_NEVER, &crate::text::tw("Nunca"));
                let _ = AppendMenuW(hide, check(self.autohide == AutoHide::Smart), C_HIDE_SMART, &crate::text::tw("Quando uma janela encostar"));
                let _ = AppendMenuW(hide, check(self.autohide == AutoHide::Always), C_HIDE_ALWAYS, &crate::text::tw("Sempre (aparece com o mouse embaixo)"));
                let _ = AppendMenuW(menu, MF_POPUP, hide.0 as usize, &crate::text::tw("Ocultar o dock"));
            }
            if let Ok(size) = CreatePopupMenu() {
                for (k, (label, v, _)) in ICON_SIZES.iter().enumerate() {
                    let _ = AppendMenuW(size, check((self.icon - v).abs() < 0.1), C_SIZE + k, &crate::text::tw(&*label));
                }
                let _ = AppendMenuW(menu, MF_POPUP, size.0 as usize, &crate::text::tw("Tamanho dos ícones"));
            }
            let _ = AppendMenuW(menu, check(self.magnify), C_MAG, &crate::text::tw("Ampliar ao passar o mouse"));
            let _ = AppendMenuW(menu, check(self.mini_always), C_MINI, &crate::text::tw("Em tela cheia: mini dock sempre à mostra no topo"));
            let _ = AppendMenuW(menu, check(self.taskbar_hidden), C_TASKBAR, &crate::text::tw("Esconder a barra de tarefas do Windows"));
            let _ = AppendMenuW(menu, MF_STRING, C_OFF, &crate::text::tw("Desligar o dock"));
            crate::menu::set_icon(menu, C_OFF, '\u{E7E8}');
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            // O menu abre acima do dock, sem cobrir os ícones.
            let top = self.win_rect.top + ((self.body_bottom() - self.body_h() - 4.0) * self.scale) as i32;
            let below = self.win_rect.top + ((self.body_bottom() + 4.0) * self.scale) as i32;
            let _ = SetForegroundWindow(self.hwnd);
            self.menu_open = true;
            crate::watchdog::busy(crate::watchdog::Ui::Menu);
            // No mini dock (topo da tela), o menu abre embaixo dele.
            let (flags, y) = if self.mini_now() { (TPM_TOPALIGN, p.y.max(below)) } else { (TPM_BOTTOMALIGN, p.y.min(top)) };
            let c = crate::menu::track(menu, TPM_RIGHTBUTTON | TPM_CENTERALIGN | flags, p.x, y, self.hwnd);
            let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            self.menu_open = false;
            c
        };
        self.dirty = true;
        let it = item.filter(|i| *i < self.items.len());
        match cmd {
            0 => {}
            c if c >= C_WIN => {
                if let Some(h) = it.and_then(|i| self.items[i].windows.get(c - C_WIN).copied()) {
                    apps::activate(h);
                }
            }
            C_NEW => {
                if let Some(i) = it {
                    self.launch(i);
                }
            }
            C_PIN => {
                if let Some(i) = it {
                    let pinned = self.items[i].pinned;
                    let mut x = self.items.remove(i);
                    x.pinned = !pinned;
                    log::info!("dock: {} {}", if x.pinned { "fixado" } else { "desafixado" }, x.app.name);
                    if x.pinned {
                        let at = self.pinned_count();
                        self.items.insert(at, x);
                    } else if x.windows.is_empty() {
                        x.appear.target = 0.0;
                        self.items.insert(i, x);
                    } else {
                        self.items.push(x);
                    }
                    self.save_pins(settings);
                }
            }
            C_CLOSE => {
                if let Some(i) = it {
                    for h in self.items[i].windows.clone() {
                        apps::close(h);
                    }
                }
            }
            C_HIDE_NEVER | C_HIDE_SMART | C_HIDE_ALWAYS => {
                self.autohide = match cmd {
                    C_HIDE_NEVER => AutoHide::Never,
                    C_HIDE_ALWAYS => AutoHide::Always,
                    _ => AutoHide::Smart,
                };
                settings.set("dock_ocultar", self.autohide.key());
                let _ = settings.save();
                self.overlap = false;
                self.check_overlap();
                self.update_appbar();
            }
            C_MINI => {
                self.mini_always = !self.mini_always;
                settings.set_bool("dock_mini_sempre", self.mini_always);
                let _ = settings.save();
            }
            C_MAG => {
                self.magnify = !self.magnify;
                settings.set_bool("dock_ampliacao", self.magnify);
                let _ = settings.save();
            }
            c if (C_SIZE..C_SIZE + ICON_SIZES.len()).contains(&c) => {
                let (_, v, key) = ICON_SIZES[c - C_SIZE];
                self.icon = v;
                for it in &mut self.items {
                    it.size.snap(v);
                    it.icon = None;
                    it.icon_tried = false;
                }
                settings.set("dock_tamanho", key);
                let _ = settings.save();
                self.region = None;
                self.update_appbar();
            }
            C_TASKBAR => return Request::ToggleTaskbar,
            C_OFF => return Request::TurnOff,
            _ => {}
        }
        Request::None
    }
}

/// O mouse está dentro da janela agora?
unsafe fn cursor_inside(hwnd: HWND) -> bool {
    unsafe {
        let mut r = RECT::default();
        let mut p = POINT::default();
        GetWindowRect(hwnd, &mut r).is_ok() && GetCursorPos(&mut p).is_ok() && p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave_is_smooth_and_bounded() {
        assert!((ease_wave(0.0) - 1.0).abs() < 1e-6);
        assert!(ease_wave(RANGE) == 0.0);
        assert!(ease_wave(RANGE * 0.5) > 0.4 && ease_wave(RANGE * 0.5) < 0.6);
        assert_eq!(ease_wave(-1.0), ease_wave(1.0));
    }

    #[test]
    fn autohide_keys_roundtrip() {
        for a in [AutoHide::Never, AutoHide::Smart, AutoHide::Always] {
            assert_eq!(AutoHide::from_key(Some(a.key())), a);
        }
        assert_eq!(AutoHide::from_key(None), AutoHide::Smart);
    }

    #[test]
    fn edge_activation_is_one_pixel_even_on_offset_monitors() {
        let r = RECT { left: -1080, top: -320, right: 0, bottom: 1600 };
        assert!(on_edge(r, POINT { x: -60, y: 1599 }, false));
        assert!(!on_edge(r, POINT { x: -60, y: 1598 }, false));
        assert!(!on_edge(r, POINT { x: 0, y: 1599 }, false));
        assert!(on_edge(r, POINT { x: -60, y: -320 }, true));
        assert!(!on_edge(r, POINT { x: -60, y: -321 }, true));
    }
}
