//! Barra superior: botão Iniciar, app em uso, áreas de trabalho, bandeja, rede, som,
//! bateria, CPU/memória (opcional), data e hora. Painel de controles e calendário.
//!
//! A barra reserva o espaço no topo da tela (janelas maximizadas param embaixo dela).
//! Só redesenha quando algo muda (o relógio, uma vez por minuto).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC;
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::Shell::{ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABN_FULLSCREENAPP, ABN_POSCHANGED, APPBARDATA, SHAppBarMessage, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PCWSTR, w};

use vitral_core::settings::Settings;
use vitral_glass::capture::Capture;
use vitral_glass::{Quality, ShapeRect};
use vitral_render::Gpu;
use vitral_system::network::{NetKind, NetState};
use vitral_system::radios::Radios;
use vitral_system::stats::CpuMeter;

use crate::draw::{self, Ctx, rect};
use crate::glasswin::{GlassWin, panel_params};
use crate::sys;
use crate::text::{self, glyph};
use crate::tray::{self, Tray};

pub const BAR_H: f32 = 30.0;
pub const WM_APP_BAR_APPBAR: u32 = WM_APP + 42;
/// Dados do painel chegaram (rádios, brilho de monitor externo).
pub const WM_APP_PANEL_DATA: u32 = WM_APP + 43;

const ACCENT: (f32, f32, f32) = (0.29, 0.56, 1.0);
const TIP_DELAY: Duration = Duration::from_millis(550);

const DIAS: [&str; 7] = ["dom.", "seg.", "ter.", "qua.", "qui.", "sex.", "sáb."];
const DIAS_LONGOS: [&str; 7] = ["domingo", "segunda-feira", "terça-feira", "quarta-feira", "quinta-feira", "sexta-feira", "sábado"];
const MESES: [&str; 12] = ["janeiro", "fevereiro", "março", "abril", "maio", "junho", "julho", "agosto", "setembro", "outubro", "novembro", "dezembro"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Start,
    Desk(usize),
    Tray(usize),
    Net,
    Volume,
    Battery,
    Clock,
    Stats,
}

/// O que a barra pediu para a ilha fazer.
pub enum Request {
    None,
    TurnOff,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelKind {
    Control,
    Calendar,
}

#[derive(Default)]
struct PanelData {
    radios: Option<Radios>,
    /// Brilho do monitor externo (DDC/CI), se ele aceitar.
    ext_brightness: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum PHit {
    Wifi,
    Bluetooth,
    Mute,
    Volume,
    Brightness,
    Networks,
    BtSettings,
    Settings,
    Power,
    PrevMonth,
    NextMonth,
    Today,
}

struct Panel {
    kind: PanelKind,
    win: GlassWin,
    mouse: Option<(f32, f32)>,
    month: i32,
    drag: Option<PHit>,
    hits: Vec<(PHit, D2D_RECT_F)>,
    data: Arc<Mutex<PanelData>>,
    opened: Instant,
    dirty: bool,
}

struct Tip {
    /// Mantém a janela da dica aberta enquanto existir.
    _win: GlassWin,
    text: String,
}

pub struct TopBar {
    pub hwnd: HWND,
    pub hmon: HMONITOR,
    win: GlassWin,
    pub scale: f32,
    appbar: bool,
    in_appbar: bool,
    pub dirty: bool,
    fullscreen: bool,
    mouse: Option<(f32, f32)>,
    tracking: bool,
    hover_since: Option<(Hit, Instant)>,
    hits: Vec<(Hit, D2D_RECT_F)>,
    app_name: String,
    desks: Option<(usize, usize)>,
    pub net: NetState,
    pub battery: Option<(bool, u8)>,
    pub volume: Option<(f32, bool)>,
    /// Brilho da tela do notebook (o Windows avisa quando muda).
    pub brightness: Option<u32>,
    stats_on: bool,
    cpu: CpuMeter,
    cpu_pct: Option<f32>,
    mem_pct: Option<u32>,
    minute: u16,
    panel: Option<Panel>,
    tip: Option<Tip>,
    prints: bool,
    notify: HWND,
    pub frames: u64,
}

fn now_local() -> windows::Win32::Foundation::SYSTEMTIME {
    unsafe { GetLocalTime() }
}

fn days_in_month(y: i32, m: i32) -> i32 {
    match m {
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Dia da semana (0 = domingo).
fn weekday(y: i32, m: i32, d: i32) -> i32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    (y + y / 4 - y / 100 + y / 400 + T[(m - 1) as usize] + d).rem_euclid(7)
}

fn open_uri(uri: &str) {
    unsafe {
        ShellExecuteW(None, w!("open"), &HSTRING::from(uri), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

fn inside(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

impl TopBar {
    pub fn create(gpu: &Gpu, hmon: HMONITOR, settings: &Settings, prints: bool, notify: HWND) -> windows_core::Result<Self> {
        let m = sys::monitor_info(hmon).rcMonitor;
        let scale = sys::monitor_scale(hmon);
        let h = (BAR_H * scale).round() as i32;
        let r = RECT { left: m.left, top: m.top, right: m.right, bottom: m.top + h };
        let mut params = panel_params(0.0);
        params.tint = [0.04, 0.045, 0.06, 0.42];
        params.edge_width = 6.0;
        params.refraction = 6.0;
        let win = GlassWin::new(gpu, r, scale, false, prints, params)?;
        let mut b = Self {
            hwnd: win.hwnd,
            hmon,
            win,
            scale,
            appbar: false,
            in_appbar: false,
            dirty: true,
            fullscreen: false,
            mouse: None,
            tracking: false,
            hover_since: None,
            hits: Vec::new(),
            app_name: String::new(),
            desks: None,
            net: NetState::default(),
            battery: None,
            volume: None,
            brightness: None,
            stats_on: settings.get_bool("barra_cpu_memoria", false),
            cpu: CpuMeter::default(),
            cpu_pct: None,
            mem_pct: None,
            minute: u16::MAX,
            panel: None,
            tip: None,
            prints,
            notify,
            frames: 0,
        };
        b.update_appbar();
        b.win.show(false);
        b.on_foreground();
        log::info!("barra superior pronta ({} px)", r.right - r.left);
        Ok(b)
    }

    pub fn destroy(&mut self) {
        self.panel = None;
        self.tip = None;
        if self.appbar {
            unsafe {
                let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: self.hwnd, ..Default::default() };
                SHAppBarMessage(ABM_REMOVE, &mut abd);
            }
            self.appbar = false;
        }
    }

    /// Reserva o topo da tela (como a barra do Windows faz embaixo).
    fn update_appbar(&mut self) {
        // O Explorer pode avisar no meio da própria chamada: não entra de novo.
        if self.in_appbar {
            return;
        }
        self.in_appbar = true;
        self.update_appbar_now();
        self.in_appbar = false;
    }

    fn update_appbar_now(&mut self) {
        let want = !self.fullscreen;
        unsafe {
            let mut abd = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: self.hwnd, ..Default::default() };
            if want && !self.appbar {
                abd.uCallbackMessage = WM_APP_BAR_APPBAR;
                SHAppBarMessage(ABM_NEW, &mut abd);
                self.appbar = true;
            }
            if !want {
                if self.appbar {
                    SHAppBarMessage(ABM_REMOVE, &mut abd);
                    self.appbar = false;
                }
                return;
            }
            let m = sys::monitor_info(self.hmon).rcMonitor;
            let h = (BAR_H * self.scale).round() as i32;
            abd.uEdge = ABE_TOP;
            abd.rc = RECT { left: m.left, top: m.top, right: m.right, bottom: m.top + h };
            SHAppBarMessage(ABM_QUERYPOS, &mut abd);
            abd.rc.bottom = abd.rc.top + h;
            SHAppBarMessage(ABM_SETPOS, &mut abd);
        }
    }

    /// O Explorer reiniciou: o lugar reservado precisa ser pedido de novo.
    pub fn place_appbar_again(&mut self) {
        self.appbar = false;
        self.update_appbar();
        self.dirty = true;
    }

    pub fn place(&mut self, gpu: &Gpu) {
        let m = sys::monitor_info(self.hmon).rcMonitor;
        let scale = sys::monitor_scale(self.hmon);
        let _ = self.win.set_scale(gpu, scale);
        self.scale = scale;
        let h = (BAR_H * scale).round() as i32;
        let _ = self.win.move_to(gpu, RECT { left: m.left, top: m.top, right: m.right, bottom: m.top + h });
        self.update_appbar();
        self.dirty = true;
    }

    /// Retângulos de tela que a captura precisa vigiar (barra e painel).
    pub fn regions(&self, out: &mut Vec<RECT>) {
        if !self.fullscreen {
            out.push(self.win.rect);
        }
        if let Some(p) = &self.panel {
            out.push(p.win.rect);
        }
    }

    pub fn set_fullscreen(&mut self, fs: bool) {
        if fs == self.fullscreen {
            return;
        }
        self.fullscreen = fs;
        self.panel = None;
        self.tip = None;
        unsafe {
            let _ = ShowWindow(self.hwnd, if fs { SW_HIDE } else { SW_SHOWNOACTIVATE });
        }
        self.update_appbar();
        self.dirty = true;
    }

    pub fn raise(&self) {
        if self.fullscreen || self.panel.is_some() {
            return;
        }
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER);
        }
    }

    pub fn mark_bg_dirty(&mut self) {
        self.win.bg_dirty = true;
        if let Some(p) = &mut self.panel {
            p.win.bg_dirty = true;
        }
    }

    /// A janela em primeiro plano mudou: nome do app e área de trabalho.
    pub fn on_foreground(&mut self) {
        let fg = unsafe { GetForegroundWindow() };
        let mut name = String::new();
        if !fg.is_invalid() && crate::apps::is_app_window(fg, std::process::id()) {
            let w = crate::apps::describe(fg);
            name = crate::apps::AppRef::from_window(&w).name;
        }
        if name.is_empty() {
            name = "Área de trabalho".into();
        }
        if name != self.app_name {
            self.app_name = name;
            self.dirty = true;
        }
        self.check_desks();
    }

    pub fn check_desks(&mut self) {
        let d = vitral_shell::vdesk::state();
        if d != self.desks {
            self.desks = d;
            self.dirty = true;
        }
    }

    /// A cada 2 s: CPU e memória (se ligados).
    pub fn tick(&mut self) {
        if self.stats_on && !self.fullscreen {
            let c = self.cpu.sample();
            let m = vitral_system::stats::memory_percent();
            let rc = c.map(|v| v.round());
            if rc != self.cpu_pct.map(|v| v.round()) || m != self.mem_pct {
                self.cpu_pct = c;
                self.mem_pct = m;
                self.dirty = true;
            }
        }
        if self.panel.as_ref().is_some_and(|p| p.kind == PanelKind::Calendar) {
            // Virou o dia com o calendário aberto.
            if let Some(p) = &mut self.panel {
                p.dirty = true;
            }
        }
    }

    pub fn on_panel_data(&mut self) {
        if let Some(p) = &mut self.panel {
            p.dirty = true;
        }
    }

    /// Quando acordar para redesenhar (None = só quando chegar mensagem).
    pub fn next_wake(&mut self, now: Instant, capture_min: Duration, live: bool) -> Option<Instant> {
        if self.fullscreen {
            return None;
        }
        let t = now_local();
        if t.wMinute != self.minute {
            self.dirty = true;
        }
        if let Some((h, since)) = self.hover_since {
            if matches!(h, Hit::Tray(_)) && self.tip.is_none() && now.duration_since(since) >= TIP_DELAY {
                self.dirty = true;
            }
        }
        if self.dirty || self.panel.as_ref().is_some_and(|p| p.dirty) {
            return Some(now);
        }
        // Próximo minuto.
        let secs = 60 - t.wSecond as u64;
        let mut wake = now + Duration::from_millis(secs * 1000 - t.wMilliseconds as u64 + 5);
        if let Some((Hit::Tray(_), since)) = self.hover_since {
            if self.tip.is_none() {
                wake = wake.min(since + TIP_DELAY);
            }
        }
        if live && (self.win.bg_dirty || self.panel.as_ref().is_some_and(|p| p.win.bg_dirty)) {
            let t = self.win.last_bg + capture_min;
            if now >= t {
                self.dirty = true;
                return Some(now);
            }
            wake = wake.min(t);
        }
        Some(wake)
    }

    pub fn waitable(&self) -> HANDLE {
        self.win.waitable()
    }

    // ---------- desenho ----------

    pub fn frame(&mut self, gpu: &Gpu, capture: Option<&Capture>, quality: Quality, mut tray: Option<&mut Tray>) -> windows_core::Result<()> {
        let now = Instant::now();
        let t = now_local();
        self.minute = t.wMinute;
        if let Some(tr) = tray.as_deref_mut() {
            tr.update_bitmaps(gpu);
        }
        // Dados para o desenho (cópias baratas).
        let icons: Vec<(usize, Option<windows::Win32::Graphics::Direct2D::ID2D1Bitmap1>)> =
            tray.as_deref().map(|tr| tr.visible().map(|(i, ic)| (i, ic.bmp.clone())).collect()).unwrap_or_default();
        let (w, h) = self.win.size_px();
        let s = self.scale;
        let shape = ShapeRect { x: 0.0, y: 0.0, w, h };
        let cursor = self.mouse.map(|(x, y)| (x * s, y * s));
        let hover = self.mouse.and_then(|(x, y)| self.hits.iter().find(|(_, r)| inside(r, x, y)).map(|(h, _)| *h));
        let mut hits: Vec<(Hit, D2D_RECT_F)> = Vec::new();
        let clock = format!("{} {} de {}  {:02}:{:02}", DIAS[t.wDayOfWeek as usize % 7], t.wDay, &MESES[(t.wMonth as usize + 11) % 12][..3], t.wHour, t.wMinute);
        let app_name = self.app_name.clone();
        let desks = self.desks;
        let net = self.net.clone();
        let battery = self.battery;
        let volume = self.volume;
        let stats = self.stats_on.then_some((self.cpu_pct, self.mem_pct));
        let bh = BAR_H;
        self.win.draw(gpu, capture, quality, shape, cursor, |c| {
            let cy = bh * 0.5;
            let hl = |c: &Ctx, r: D2D_RECT_F, id: Hit| {
                if hover == Some(id) {
                    c.white(0.13);
                    c.fill_round(sr(c, r), c.s(6.0));
                }
            };
            // --- esquerda ---
            let mut x = 8.0;
            let r = rect(x, 3.0, 30.0, bh - 6.0);
            hl(c, r, Hit::Start);
            c.white(0.92);
            for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                c.fill_round(sr(c, rect(x + 9.0 + dx * 6.5, cy - 6.0 + dy * 6.5, 5.5, 5.5)), c.s(1.4));
            }
            hits.push((Hit::Start, r));
            x += 36.0;
            c.white(0.95);
            let name_w = 220.0;
            unsafe {
                c.d2d.DrawText(
                    &app_name.encode_utf16().collect::<Vec<u16>>(),
                    &c.fonts.title,
                    &sr(c, rect(x + 4.0, 0.0, name_w, bh)),
                    c.brush,
                    windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            x += name_w + 10.0;
            if let Some((n, cur)) = desks {
                for i in 0..n.min(9) {
                    let r = rect(x, 6.0, 22.0, bh - 12.0);
                    let id = Hit::Desk(i);
                    if i == cur {
                        c.white(0.85);
                        c.fill_round(sr(c, r), c.s(5.0));
                        c.color(0.05, 0.05, 0.07, 1.0);
                    } else {
                        hl(c, r, id);
                        c.white(0.7);
                    }
                    text::draw(c.d2d, &c.fonts.button, c.brush, &(i + 1).to_string(), sr(c, r));
                    hits.push((id, r));
                    x += 26.0;
                }
            }
            // --- direita ---
            let right = w / s - 10.0;
            let cw = 150.0;
            let r = rect(right - cw, 3.0, cw, bh - 6.0);
            hl(c, r, Hit::Clock);
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.body_right, c.brush, &clock, sr(c, rect(r.left, 0.0, cw - 8.0, bh)));
            hits.push((Hit::Clock, r));
            let mut x = right - cw - 4.0;
            if let Some((charging, pct)) = battery {
                let bw = 78.0;
                let r = rect(x - bw, 3.0, bw, bh - 6.0);
                hl(c, r, Hit::Battery);
                let col = if pct <= 20 && !charging { (1.0, 0.36, 0.32) } else if charging { (0.35, 0.85, 0.45) } else { (1.0, 1.0, 1.0) };
                c.white(0.9);
                text::draw(c.d2d, &c.fonts.body_right, c.brush, &format!("{pct}%"), sr(c, rect(r.left, 0.0, 38.0, bh)));
                draw::battery_icon(c, c.s(r.left + 44.0), c.s(cy), pct as f32 / 100.0, col, charging);
                hits.push((Hit::Battery, r));
                x -= bw + 2.0;
            }
            // Som.
            let r = rect(x - 30.0, 3.0, 30.0, bh - 6.0);
            hl(c, r, Hit::Volume);
            let g = match volume {
                Some((_, true)) => glyph::MUTE,
                Some((v, _)) if v < 0.01 => glyph::VOL0,
                Some((v, _)) if v < 0.34 => glyph::VOL1,
                Some((v, _)) if v < 0.67 => glyph::VOL2,
                _ => glyph::VOL3,
            };
            c.white(0.92);
            text::draw(c.d2d, &c.fonts.icon, c.brush, g, sr(c, r));
            hits.push((Hit::Volume, r));
            x -= 32.0;
            // Rede.
            let r = rect(x - 30.0, 3.0, 30.0, bh - 6.0);
            hl(c, r, Hit::Net);
            let (g, a) = match net.kind {
                NetKind::Wifi => (glyph::WIFI, if net.internet { 0.92 } else { 0.5 }),
                NetKind::Ethernet => (glyph::ETHERNET, if net.internet { 0.92 } else { 0.5 }),
                NetKind::Cellular => (glyph::CELL, 0.92),
                NetKind::None => (glyph::WIFI, 0.3),
            };
            c.white(a);
            text::draw(c.d2d, &c.fonts.icon, c.brush, g, sr(c, r));
            if net.kind == NetKind::Wifi && net.bars < 3 {
                // Sinal fraco: risquinho laranja.
                c.color(1.0, 0.62, 0.25, 0.95);
                c.fill_round(sr(c, rect(r.right - 9.0, cy + 4.0, 4.0, 4.0)), c.s(2.0));
            }
            hits.push((Hit::Net, r));
            x -= 34.0;
            // CPU e memória.
            if let Some((cpu, mem)) = stats {
                let sw = 118.0;
                let r = rect(x - sw, 3.0, sw, bh - 6.0);
                hl(c, r, Hit::Stats);
                c.white(0.8);
                let t = format!("CPU {:>2.0}%   RAM {}%", cpu.unwrap_or(0.0), mem.unwrap_or(0));
                text::draw(c.d2d, &c.fonts.small, c.brush, &t, sr(c, rect(r.left + 6.0, 0.0, sw - 6.0, bh)));
                hits.push((Hit::Stats, r));
                x -= sw + 4.0;
            }
            // Bandeja (da direita para a esquerda, na ordem em que os programas abriram).
            if !icons.is_empty() {
                c.white(0.18);
                c.fill_round(sr(c, rect(x - 1.0, 9.0, 1.0, bh - 18.0)), 0.0);
                x -= 6.0;
            }
            for (i, bmp) in icons.iter().rev() {
                let r = rect(x - 26.0, 3.0, 26.0, bh - 6.0);
                hl(c, r, Hit::Tray(*i));
                if let Some(b) = bmp {
                    let ir = rect(r.left + 5.0, cy - 8.0, 16.0, 16.0);
                    unsafe {
                        c.d2d.DrawBitmap(b, Some(&sr(c, ir)), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
                    }
                }
                hits.push((Hit::Tray(*i), r));
                x -= 26.0;
                if x < w / s * 0.62 {
                    break;
                }
            }
        })?;
        // Onde cada ícone da bandeja ficou na tela (os programas perguntam).
        if let Some(tr) = tray.as_deref_mut() {
            for (h, r) in &hits {
                if let Hit::Tray(i) = h {
                    if let Some(ic) = tr.icons.get_mut(*i) {
                        ic.screen = RECT {
                            left: self.win.rect.left + (r.left * s) as i32,
                            top: self.win.rect.top + (r.top * s) as i32,
                            right: self.win.rect.left + (r.right * s) as i32,
                            bottom: self.win.rect.top + (r.bottom * s) as i32,
                        };
                    }
                }
            }
        }
        self.hits = hits;
        self.frames += 1;
        self.dirty = false;
        // Dica do ícone da bandeja.
        self.update_tip(gpu, capture, quality, tray.as_deref(), now)?;
        // Painel aberto.
        if self.panel.as_ref().is_some_and(|p| p.dirty || p.win.bg_dirty) {
            self.draw_panel(gpu, capture, quality)?;
        }
        Ok(())
    }

    fn update_tip(&mut self, gpu: &Gpu, capture: Option<&Capture>, quality: Quality, tray: Option<&Tray>, now: Instant) -> windows_core::Result<()> {
        let want = match (self.hover_since, tray) {
            (Some((Hit::Tray(i), since)), Some(tr)) if now.duration_since(since) >= TIP_DELAY && self.panel.is_none() => {
                let r = self.hits.iter().find(|(h, _)| *h == Hit::Tray(i)).map(|(_, r)| *r);
                tr.icons.get(i).filter(|ic| !ic.tip.is_empty()).zip(r).map(|(ic, r)| (ic.tip.clone(), r))
            }
            _ => None,
        };
        let Some((text, r)) = want else {
            self.tip = None;
            return Ok(());
        };
        if self.tip.as_ref().is_some_and(|t| t.text == text) {
            return Ok(());
        }
        let s = self.scale;
        let first = text.lines().next().unwrap_or("").to_string();
        let tw = (first.chars().count() as f32 * 6.8 + 24.0).clamp(60.0, 360.0);
        let cx = self.win.rect.left as f32 + (r.left + r.right) * 0.5 * s;
        let m = sys::monitor_info(self.hmon).rcMonitor;
        let left = (cx - tw * s * 0.5).clamp(m.left as f32 + 4.0, m.right as f32 - tw * s - 4.0) as i32;
        let top = self.win.rect.bottom + (4.0 * s) as i32;
        let rc = RECT { left, top, right: left + (tw * s) as i32, bottom: top + (28.0 * s) as i32 };
        let mut win = GlassWin::new(gpu, rc, s, false, self.prints, panel_params(8.0))?;
        win.show(false);
        let (w, h) = win.size_px();
        let t2 = first.clone();
        win.draw(gpu, capture, quality, ShapeRect { x: 0.0, y: 0.0, w, h }, None, |c| {
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.body_center, c.brush, &t2, rect(0.0, 0.0, w, h));
        })?;
        self.tip = Some(Tip { _win: win, text });
        Ok(())
    }

    // ---------- painéis ----------

    fn open_panel(&mut self, gpu: &Gpu, kind: PanelKind, anchor: D2D_RECT_F) -> windows_core::Result<()> {
        if self.panel.as_ref().is_some_and(|p| p.kind == kind) {
            self.panel = None;
            return Ok(());
        }
        self.tip = None;
        let s = self.scale;
        let (pw, ph) = match kind {
            PanelKind::Control => (330.0, 330.0),
            PanelKind::Calendar => (300.0, 318.0),
        };
        let m = sys::monitor_info(self.hmon).rcMonitor;
        let ax = self.win.rect.left as f32 + anchor.right * s;
        let left = (ax - pw * s).clamp(m.left as f32 + 6.0, m.right as f32 - pw * s - 6.0) as i32;
        let top = self.win.rect.bottom + (6.0 * s) as i32;
        let rc = RECT { left, top, right: left + (pw * s) as i32, bottom: top + (ph * s) as i32 };
        let win = GlassWin::new(gpu, rc, s, true, self.prints, panel_params(16.0))?;
        win.show(true);
        let data = Arc::new(Mutex::new(PanelData::default()));
        if kind == PanelKind::Control {
            // Rádios e brilho externo demoram: busca fora da interface.
            let d = data.clone();
            let hmon = self.hmon.0 as isize;
            let notify = self.notify.0 as isize;
            std::thread::spawn(move || {
                let r = vitral_system::radios::query();
                d.lock().unwrap().radios = Some(r);
                let ext = vitral_system::brightness::ddc_get(HMONITOR(hmon as *mut _));
                d.lock().unwrap().ext_brightness = ext;
                unsafe {
                    let _ = PostMessageW(Some(HWND(notify as *mut _)), WM_APP_PANEL_DATA, WPARAM(0), LPARAM(0));
                }
            });
        }
        self.panel = Some(Panel { kind, win, mouse: None, month: 0, drag: None, hits: Vec::new(), data, opened: Instant::now(), dirty: true });
        Ok(())
    }

    /// Demonstração: abre um painel como se tivesse clicado.
    pub fn demo_panel(&mut self, gpu: &Gpu, kind: PanelKind) {
        let w = self.win.size_px().0 / self.scale;
        let _ = self.open_panel(gpu, kind, rect(w - 160.0, 3.0, 150.0, BAR_H - 6.0));
    }

    pub fn panel_hwnd(&self) -> Option<HWND> {
        self.panel.as_ref().map(|p| p.win.hwnd)
    }

    fn draw_panel(&mut self, gpu: &Gpu, capture: Option<&Capture>, quality: Quality) -> windows_core::Result<()> {
        let Some(p) = self.panel.as_mut() else { return Ok(()) };
        let (w, h) = p.win.size_px();
        let s = p.win.scale;
        let shape = ShapeRect { x: 0.0, y: 0.0, w, h };
        let cursor = p.mouse.map(|(x, y)| (x * s, y * s));
        let hover = p.mouse.and_then(|(x, y)| p.hits.iter().find(|(_, r)| inside(r, x, y)).map(|(h, _)| *h));
        let mut hits: Vec<(PHit, D2D_RECT_F)> = Vec::new();
        let data = p.data.lock().unwrap();
        let radios = data.radios;
        let ext = data.ext_brightness;
        drop(data);
        let kind = p.kind;
        let month = p.month;
        let (net, vol, bat, bright) = (self.net.clone(), self.volume, self.battery, self.brightness.or(ext));
        let (pw, ph) = (w / s, h / s);
        p.win.draw(gpu, capture, quality, shape, cursor, |c| match kind {
            PanelKind::Control => draw_control(c, pw, &mut hits, hover, radios, &net, vol, bat, bright),
            PanelKind::Calendar => draw_calendar(c, pw, ph, &mut hits, hover, month),
        })?;
        p.hits = hits;
        p.dirty = false;
        Ok(())
    }

    // ---------- eventos ----------

    fn hit(&self, x: f32, y: f32) -> Option<(Hit, D2D_RECT_F)> {
        self.hits.iter().find(|(_, r)| inside(r, x, y)).copied()
    }

    /// Mensagens da janela da barra.
    pub fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM, gpu: Option<&Gpu>, tray: Option<&Tray>, volume: Option<&vitral_system::volume::VolumeWatcher>, settings: &mut Settings) -> (Option<LRESULT>, Request) {
        let s = self.scale;
        let pt = || ((lp.0 & 0xffff) as i16 as f32 / s, ((lp.0 >> 16) & 0xffff) as i16 as f32 / s);
        let mut req = Request::None;
        let r = match msg {
            WM_MOUSEACTIVATE => Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_MOUSEMOVE => {
                let (x, y) = pt();
                self.mouse = Some((x, y));
                if !self.tracking {
                    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
                    self.tracking = unsafe { TrackMouseEvent(&mut tme).is_ok() };
                }
                let h = self.hit(x, y).map(|(h, _)| h);
                if h != self.hover_since.map(|(h, _)| h) {
                    self.hover_since = h.map(|h| (h, Instant::now()));
                    self.tip = None;
                    if let (Some(Hit::Tray(i)), Some(tr)) = (h, tray) {
                        tr.click(i, tray::Button::Hover, self.cursor_screen());
                    }
                }
                self.dirty = true;
                Some(LRESULT(0))
            }
            0x02A3 /* WM_MOUSELEAVE */ => {
                self.tracking = false;
                self.mouse = None;
                self.hover_since = None;
                self.tip = None;
                self.dirty = true;
                Some(LRESULT(0))
            }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_LBUTTONDBLCLK => {
                let (x, y) = pt();
                self.hover_since = None;
                self.tip = None;
                match self.hit(x, y) {
                    Some((Hit::Tray(i), _)) => {
                        if let Some(tr) = tray {
                            let b = match msg {
                                WM_RBUTTONUP => tray::Button::Right,
                                WM_LBUTTONDBLCLK => tray::Button::Double,
                                _ => tray::Button::Left,
                            };
                            tr.click(i, b, self.cursor_screen());
                        }
                    }
                    Some((h, r)) if msg == WM_LBUTTONUP => match h {
                        Hit::Start => vitral_shell::vdesk::open_start(),
                        Hit::Desk(i) => {
                            if let Some((_, cur)) = self.desks {
                                vitral_shell::vdesk::switch(i as i32 - cur as i32);
                                self.check_desks();
                            }
                        }
                        Hit::Clock => {
                            if let Some(g) = gpu {
                                let _ = self.open_panel(g, PanelKind::Calendar, r);
                            }
                        }
                        Hit::Net | Hit::Volume | Hit::Battery => {
                            if let Some(g) = gpu {
                                let _ = self.open_panel(g, PanelKind::Control, r);
                            }
                        }
                        Hit::Stats => open_uri("taskmgr.exe"),
                        Hit::Tray(_) => {}
                    },
                    _ if msg == WM_RBUTTONUP => req = self.menu(settings),
                    _ => {}
                }
                self.dirty = true;
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                // Rodinha sobre a barra (som): volume.
                let (sx, sy) = self.cursor_screen_xy();
                let x = (sx - self.win.rect.left) as f32 / s;
                let y = (sy - self.win.rect.top) as f32 / s;
                if matches!(self.hit(x, y), Some((Hit::Volume, _))) {
                    let delta = ((wp.0 >> 16) & 0xffff) as i16 as f32 / 120.0;
                    if let Some(v) = volume {
                        if let Some((level, _)) = v.get() {
                            v.set(((level * 50.0).round() + delta) / 50.0);
                        }
                    }
                }
                Some(LRESULT(0))
            }
            m if m == WM_APP_BAR_APPBAR => {
                match wp.0 as u32 {
                    ABN_POSCHANGED => self.update_appbar(),
                    ABN_FULLSCREENAPP => self.set_fullscreen(lp.0 != 0),
                    _ => {}
                }
                Some(LRESULT(0))
            }
            _ => None,
        };
        (r, req)
    }

    fn cursor_screen_xy(&self) -> (i32, i32) {
        let mut p = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut p);
        }
        (p.x, p.y)
    }

    fn cursor_screen(&self) -> POINT {
        let (x, y) = self.cursor_screen_xy();
        POINT { x, y }
    }

    fn menu(&mut self, settings: &mut Settings) -> Request {
        const C_STATS: usize = 1;
        const C_DATE: usize = 2;
        const C_TASKMGR: usize = 3;
        const C_OFF: usize = 9;
        let cmd = unsafe {
            let Ok(menu) = CreatePopupMenu() else { return Request::None };
            let _ = AppendMenuW(menu, if self.stats_on { MF_STRING | MF_CHECKED } else { MF_STRING }, C_STATS, w!("Mostrar uso de CPU e memória"));
            let _ = AppendMenuW(menu, MF_STRING, C_DATE, w!("Ajustar data e hora…"));
            let _ = AppendMenuW(menu, MF_STRING, C_TASKMGR, w!("Gerenciador de Tarefas"));
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(menu, MF_STRING, C_OFF, w!("Desligar a barra superior"));
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = SetForegroundWindow(self.hwnd);
            let c = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, p.x, self.win.rect.bottom, None, self.hwnd, None);
            let _ = PostMessageW(Some(self.hwnd), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            c.0 as usize
        };
        match cmd {
            C_STATS => {
                self.stats_on = !self.stats_on;
                settings.set_bool("barra_cpu_memoria", self.stats_on);
                let _ = settings.save();
                self.cpu = CpuMeter::default();
                self.cpu.sample();
                self.cpu_pct = Some(0.0);
                self.mem_pct = vitral_system::stats::memory_percent();
            }
            C_DATE => open_uri("ms-settings:dateandtime"),
            C_TASKMGR => open_uri("taskmgr.exe"),
            C_OFF => return Request::TurnOff,
            _ => {}
        }
        self.dirty = true;
        Request::None
    }

    /// Mensagens da janela do painel aberto.
    pub fn handle_panel(&mut self, msg: u32, wp: WPARAM, lp: LPARAM, volume: Option<&vitral_system::volume::VolumeWatcher>) -> Option<LRESULT> {
        let Some(p) = self.panel.as_mut() else { return None };
        let s = p.win.scale;
        let pt = ((lp.0 & 0xffff) as i16 as f32 / s, ((lp.0 >> 16) & 0xffff) as i16 as f32 / s);
        let hit = |p: &Panel, x: f32, y: f32| p.hits.iter().find(|(_, r)| inside(r, x, y)).copied();
        match msg {
            WM_ACTIVATE => {
                // Clicou fora: fecha (menos logo ao abrir, quando o foco ainda está chegando).
                if (wp.0 & 0xffff) as u32 == WA_INACTIVE && p.opened.elapsed() > Duration::from_millis(150) {
                    self.panel = None;
                    self.dirty = true;
                }
                Some(LRESULT(0))
            }
            WM_KEYDOWN if wp.0 as u16 == 0x1B => {
                self.panel = None;
                self.dirty = true;
                Some(LRESULT(0))
            }
            WM_MOUSEMOVE => {
                p.mouse = Some(pt);
                if let Some(d) = p.drag {
                    let r = p.hits.iter().find(|(h, _)| *h == d).map(|(_, r)| *r);
                    if let Some(r) = r {
                        let v = ((pt.0 - r.left) / (r.right - r.left)).clamp(0.0, 1.0);
                        apply_slider(d, v, volume, self.hmon, &mut self.brightness, p);
                    }
                }
                p.dirty = true;
                Some(LRESULT(0))
            }
            WM_LBUTTONDOWN => {
                if let Some((h @ (PHit::Volume | PHit::Brightness), r)) = hit(p, pt.0, pt.1) {
                    p.drag = Some(h);
                    unsafe {
                        SetCapture(p.win.hwnd);
                    }
                    let v = ((pt.0 - r.left) / (r.right - r.left)).clamp(0.0, 1.0);
                    apply_slider(h, v, volume, self.hmon, &mut self.brightness, p);
                    p.dirty = true;
                }
                Some(LRESULT(0))
            }
            WM_LBUTTONUP => {
                if p.drag.take().is_some() {
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    return Some(LRESULT(0));
                }
                let mut close = false;
                match hit(p, pt.0, pt.1).map(|(h, _)| h) {
                    Some(PHit::Wifi) | Some(PHit::Bluetooth) => {
                        let wifi = matches!(hit(p, pt.0, pt.1), Some((PHit::Wifi, _)));
                        let data = p.data.clone();
                        let cur = data.lock().unwrap().radios.and_then(|r| if wifi { r.wifi } else { r.bluetooth });
                        if let Some(on) = cur {
                            // Mostra na hora; confirma quando o Windows terminar.
                            if let Some(r) = data.lock().unwrap().radios.as_mut() {
                                if wifi { r.wifi = Some(!on) } else { r.bluetooth = Some(!on) }
                            }
                            let notify = self.notify.0 as isize;
                            std::thread::spawn(move || {
                                vitral_system::radios::set(wifi, !on);
                                let r = vitral_system::radios::query();
                                data.lock().unwrap().radios = Some(r);
                                unsafe {
                                    let _ = PostMessageW(Some(HWND(notify as *mut _)), WM_APP_PANEL_DATA, WPARAM(0), LPARAM(0));
                                }
                            });
                        }
                    }
                    Some(PHit::Mute) => {
                        if let Some(v) = volume {
                            if let Some((_, m)) = v.get() {
                                v.set_mute(!m);
                            }
                        }
                    }
                    Some(PHit::Networks) => {
                        open_uri("ms-availablenetworks:");
                        close = true;
                    }
                    Some(PHit::BtSettings) => {
                        open_uri("ms-settings:bluetooth");
                        close = true;
                    }
                    Some(PHit::Settings) => {
                        open_uri("ms-settings:");
                        close = true;
                    }
                    Some(PHit::Power) => {
                        open_uri("ms-settings:batterysaver");
                        close = true;
                    }
                    Some(PHit::PrevMonth) => p.month -= 1,
                    Some(PHit::NextMonth) => p.month += 1,
                    Some(PHit::Today) => p.month = 0,
                    _ => {}
                }
                if close {
                    self.panel = None;
                    self.dirty = true;
                } else if let Some(p) = self.panel.as_mut() {
                    p.dirty = true;
                }
                Some(LRESULT(0))
            }
            WM_MOUSEWHEEL => {
                if p.kind == PanelKind::Calendar {
                    let d = ((wp.0 >> 16) & 0xffff) as i16;
                    p.month += if d > 0 { -1 } else { 1 };
                    p.dirty = true;
                }
                Some(LRESULT(0))
            }
            _ => None,
        }
    }

    pub fn set_volume(&mut self, v: Option<(f32, bool)>) {
        if v != self.volume {
            self.volume = v;
            self.dirty = true;
            if let Some(p) = &mut self.panel {
                p.dirty = true;
            }
        }
    }
}

/// Retângulo em DIP → pixels.
fn sr(c: &Ctx, r: D2D_RECT_F) -> D2D_RECT_F {
    D2D_RECT_F { left: c.s(r.left), top: c.s(r.top), right: c.s(r.right), bottom: c.s(r.bottom) }
}

fn apply_slider(h: PHit, v: f32, volume: Option<&vitral_system::volume::VolumeWatcher>, hmon: HMONITOR, bright: &mut Option<u32>, p: &Panel) {
    match h {
        PHit::Volume => {
            if let Some(vw) = volume {
                vw.set(v);
            }
        }
        PHit::Brightness => {
            let pct = (v * 100.0).round() as u32;
            *bright = Some(pct);
            let ext = p.data.lock().unwrap().ext_brightness.is_some();
            if ext {
                p.data.lock().unwrap().ext_brightness = Some(pct);
            }
            // Mudar o brilho demora um pouco: fora da interface, só o último valor vale.
            static PENDING: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(u32::MAX);
            static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            use std::sync::atomic::Ordering::SeqCst;
            PENDING.store(pct, SeqCst);
            if !BUSY.swap(true, SeqCst) {
                let hm = hmon.0 as isize;
                std::thread::spawn(move || {
                    loop {
                        let v = PENDING.swap(u32::MAX, SeqCst);
                        if v == u32::MAX {
                            break;
                        }
                        if ext {
                            vitral_system::brightness::ddc_set(HMONITOR(hm as *mut _), v);
                        } else {
                            vitral_system::brightness::set_internal(v);
                        }
                    }
                    BUSY.store(false, SeqCst);
                });
            }
        }
        _ => {}
    }
}

fn tile(c: &Ctx, r: D2D_RECT_F, on: Option<bool>, hover: bool, g: &str, title: &str, sub: &str) {
    match on {
        Some(true) => c.color(ACCENT.0, ACCENT.1, ACCENT.2, if hover { 0.95 } else { 0.85 }),
        _ => c.white(if hover { 0.17 } else { 0.1 }),
    }
    c.fill_round(sr(c, r), c.s(12.0));
    c.white(if on.is_some() { 0.98 } else { 0.4 });
    text::draw(c.d2d, &c.fonts.icon_big, c.brush, g, sr(c, rect(r.left + 10.0, r.top + 8.0, 26.0, 26.0)));
    unsafe {
        let t: Vec<u16> = title.encode_utf16().collect();
        c.d2d.DrawText(&t, &c.fonts.title, &sr(c, rect(r.left + 12.0, r.top + 34.0, r.right - r.left - 20.0, 20.0)), c.brush, windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP, windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL);
    }
    c.white(0.75);
    text::draw(c.d2d, &c.fonts.small, c.brush, sub, sr(c, rect(r.left + 12.0, r.top + 52.0, r.right - r.left - 20.0, 16.0)));
}

fn slider(c: &Ctx, r: D2D_RECT_F, v: f32) {
    let cy = (r.top + r.bottom) * 0.5;
    c.white(0.18);
    c.fill_round(sr(c, rect(r.left, cy - 3.0, r.right - r.left, 6.0)), c.s(3.0));
    c.white(0.92);
    let fw = (r.right - r.left) * v.clamp(0.0, 1.0);
    c.fill_round(sr(c, rect(r.left, cy - 3.0, fw.max(6.0), 6.0)), c.s(3.0));
    c.fill_round(sr(c, rect(r.left + fw - 8.0, cy - 8.0, 16.0, 16.0)), c.s(8.0));
}

fn link(c: &Ctx, r: D2D_RECT_F, hover: bool, label: &str) {
    c.white(if hover { 0.2 } else { 0.1 });
    c.fill_round(sr(c, r), c.s(8.0));
    c.white(0.9);
    text::draw(c.d2d, &c.fonts.button, c.brush, label, sr(c, r));
}

#[allow(clippy::too_many_arguments)]
fn draw_control(c: &Ctx, pw: f32, hits: &mut Vec<(PHit, D2D_RECT_F)>, hover: Option<PHit>, radios: Option<Radios>, net: &NetState, vol: Option<(f32, bool)>, bat: Option<(bool, u8)>, bright: Option<u32>) {
    let pad = 14.0;
    let tw = (pw - pad * 3.0) * 0.5;
    let mut y = pad;
    let wifi_on = radios.and_then(|r| r.wifi);
    let wifi_sub = match (wifi_on, net.kind) {
        (Some(false), _) => "Desligado".to_string(),
        (_, NetKind::Wifi) => net.name.clone(),
        (_, NetKind::Ethernet) => "Cabo conectado".to_string(),
        (None, _) if radios.is_none() => "…".to_string(),
        (None, _) => "Sem Wi-Fi".to_string(),
        _ => "Sem conexão".to_string(),
    };
    let r = rect(pad, y, tw, 74.0);
    tile(c, r, wifi_on, hover == Some(PHit::Wifi), glyph::WIFI, "Wi-Fi", &wifi_sub);
    hits.push((PHit::Wifi, r));
    let bt = radios.and_then(|r| r.bluetooth);
    let bt_sub = match bt {
        Some(true) => "Ligado",
        Some(false) => "Desligado",
        None if radios.is_none() => "…",
        None => "Indisponível",
    };
    let r = rect(pad * 2.0 + tw, y, tw, 74.0);
    tile(c, r, bt, hover == Some(PHit::Bluetooth), glyph::BLUETOOTH, "Bluetooth", bt_sub);
    hits.push((PHit::Bluetooth, r));
    y += 74.0 + 16.0;
    // Som.
    c.white(0.6);
    text::draw(c.d2d, &c.fonts.small, c.brush, "Som", sr(c, rect(pad, y, 100.0, 14.0)));
    y += 18.0;
    let (v, muted) = vol.unwrap_or((0.0, false));
    let r = rect(pad, y, 28.0, 28.0);
    if hover == Some(PHit::Mute) {
        c.white(0.15);
        c.fill_round(sr(c, r), c.s(8.0));
    }
    c.white(0.92);
    text::draw(c.d2d, &c.fonts.icon, c.brush, if muted { glyph::MUTE } else { glyph::VOLUME }, sr(c, r));
    hits.push((PHit::Mute, r));
    let r = rect(pad + 38.0, y, pw - pad * 2.0 - 38.0 - 44.0, 28.0);
    slider(c, r, if muted { 0.0 } else { v });
    hits.push((PHit::Volume, r));
    c.white(0.8);
    text::draw(c.d2d, &c.fonts.body_right, c.brush, &format!("{:.0}%", v * 100.0), sr(c, rect(pw - pad - 40.0, y, 40.0, 28.0)));
    y += 28.0 + 12.0;
    // Brilho.
    if let Some(b) = bright {
        c.white(0.6);
        text::draw(c.d2d, &c.fonts.small, c.brush, "Brilho", sr(c, rect(pad, y, 100.0, 14.0)));
        y += 18.0;
        c.white(0.92);
        text::draw(c.d2d, &c.fonts.icon, c.brush, glyph::BRIGHTNESS, sr(c, rect(pad, y, 28.0, 28.0)));
        let r = rect(pad + 38.0, y, pw - pad * 2.0 - 38.0 - 44.0, 28.0);
        slider(c, r, b as f32 / 100.0);
        hits.push((PHit::Brightness, r));
        c.white(0.8);
        text::draw(c.d2d, &c.fonts.body_right, c.brush, &format!("{b}%"), sr(c, rect(pw - pad - 40.0, y, 40.0, 28.0)));
        y += 28.0 + 12.0;
    }
    // Bateria.
    if let Some((charging, pct)) = bat {
        let col = if pct <= 20 && !charging { (1.0, 0.36, 0.32) } else if charging { (0.35, 0.85, 0.45) } else { (1.0, 1.0, 1.0) };
        draw::battery_icon(c, c.s(pad + 2.0), c.s(y + 14.0), pct as f32 / 100.0, col, charging);
        c.white(0.9);
        let t = format!("{pct}%{}", if charging { " · carregando" } else { "" });
        text::draw(c.d2d, &c.fonts.body, c.brush, &t, sr(c, rect(pad + 38.0, y, 140.0, 28.0)));
        let r = rect(pw - pad - 132.0, y, 132.0, 28.0);
        link(c, r, hover == Some(PHit::Power), "Economia de energia");
        hits.push((PHit::Power, r));
        y += 28.0 + 12.0;
    }
    // Atalhos.
    let lw = (pw - pad * 2.0 - 16.0) / 3.0;
    for (k, (id, label)) in [(PHit::Networks, "Redes"), (PHit::BtSettings, "Dispositivos"), (PHit::Settings, "Configurações")].into_iter().enumerate() {
        let r = rect(pad + k as f32 * (lw + 8.0), y, lw, 30.0);
        link(c, r, hover == Some(id), label);
        hits.push((id, r));
    }
}

fn draw_calendar(c: &Ctx, pw: f32, _ph: f32, hits: &mut Vec<(PHit, D2D_RECT_F)>, hover: Option<PHit>, month_off: i32) {
    let t = now_local();
    let total = t.wYear as i32 * 12 + (t.wMonth as i32 - 1) + month_off;
    let (y, m) = (total.div_euclid(12), total.rem_euclid(12) + 1);
    let pad = 14.0;
    // Cabeçalho.
    let title = format!("{} de {y}", MESES[(m - 1) as usize]);
    let r = rect(pad, pad, pw - pad * 2.0 - 64.0, 28.0);
    c.white(0.95);
    text::draw(c.d2d, &c.fonts.title, c.brush, &title, sr(c, r));
    hits.push((PHit::Today, r));
    for (k, (id, g)) in [(PHit::PrevMonth, glyph::LEFT), (PHit::NextMonth, glyph::RIGHT)].into_iter().enumerate() {
        let r = rect(pw - pad - 60.0 + k as f32 * 32.0, pad, 28.0, 28.0);
        if hover == Some(id) {
            c.white(0.15);
            c.fill_round(sr(c, r), c.s(8.0));
        }
        c.white(0.85);
        text::draw(c.d2d, &c.fonts.icon, c.brush, g, sr(c, r));
        hits.push((id, r));
    }
    let cw = (pw - pad * 2.0) / 7.0;
    let mut yy = pad + 36.0;
    c.white(0.5);
    for (i, d) in ["D", "S", "T", "Q", "Q", "S", "S"].iter().enumerate() {
        text::draw(c.d2d, &c.fonts.body_center, c.brush, d, sr(c, rect(pad + i as f32 * cw, yy, cw, 20.0)));
    }
    yy += 24.0;
    let first = weekday(y, m, 1);
    let n = days_in_month(y, m);
    for d in 1..=n {
        let cell = first + d - 1;
        let (col, row) = (cell % 7, cell / 7);
        let r = rect(pad + col as f32 * cw, yy + row as f32 * 32.0, cw, 30.0);
        let today = month_off == 0 && d == t.wDay as i32;
        if today {
            let cx = (r.left + r.right) * 0.5;
            c.color(ACCENT.0, ACCENT.1, ACCENT.2, 0.95);
            c.fill_round(sr(c, rect(cx - 14.0, r.top + 1.0, 28.0, 28.0)), c.s(14.0));
            c.white(1.0);
        } else {
            c.white(if col == 0 { 0.55 } else { 0.88 });
        }
        text::draw(c.d2d, &c.fonts.body_center, c.brush, &d.to_string(), sr(c, r));
    }
    // Rodapé: hoje por extenso.
    let foot = format!("{}, {} de {}", DIAS_LONGOS[t.wDayOfWeek as usize % 7], t.wDay, MESES[(t.wMonth as usize + 11) % 12]);
    c.white(0.65);
    text::draw(c.d2d, &c.fonts.small, c.brush, &foot, sr(c, rect(pad, yy + 6.0 * 32.0 + 6.0, pw - pad * 2.0, 18.0)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_math() {
        assert_eq!(weekday(2026, 12, 10), 4); // quinta? 10/12/2026 é quinta-feira
        assert_eq!(weekday(2024, 1, 1), 1); // segunda
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2026, 2), 28);
        assert_eq!(days_in_month(2026, 12), 31);
    }
}
