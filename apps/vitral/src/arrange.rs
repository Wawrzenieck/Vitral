//! "Arrumar os widgets": cada widget da área de trabalho ganha uma moldura que se arrasta, com
//! botões de tamanho, estilo e tirar. O desenho do widget continua sendo o de sempre, atrás dos
//! ícones; aqui só existem as molduras, as linhas de alinhamento e a barrinha do alto. Fechado,
//! não existe nada.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::{D2D_RECT_F, D2D1_COLOR_F};
use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1SolidColorBrush};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, HMONITOR, MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::w;
use windows_numerics::Vector2;

use vitral_core::i18n::tr;
use vitral_desktop::{Item, Place, Size, Style};
use vitral_glass::capture::Capture;
use vitral_glass::{Quality, ShapeRect};
use vitral_render::{Gpu, Surface};

use crate::draw::{Ctx, hit, rect};
use crate::glasswin::{GlassWin, panel_params};
use crate::text::{self, Fonts};
use crate::{appearance, sys};

/// O que o app deve fazer depois de uma mensagem.
pub enum Out {
    /// Um lugar, tamanho ou estilo mudou.
    Changed,
    Remove(Item),
    Add,
    Reset,
    Done,
}

/// Folga da moldura em volta do widget (DIP).
const PAD: f32 = 5.0;
const BTN: f32 = 32.0;
const BAR_W: f32 = 430.0;
const BAR_H: f32 = 84.0;

struct Mon {
    hmon: HMONITOR,
    /// Vazio no principal.
    name: String,
    rect: RECT,
    dpi: f32,
}

struct Frame {
    hwnd: HWND,
    item: Item,
    surface: Surface,
    fonts: Fonts,
    /// Moldura na tela (com a folga) e pixels por DIP.
    rect: RECT,
    scale: f32,
    over: bool,
    hot: Option<usize>,
    dirty: bool,
}

struct Drag {
    item: Item,
    /// Onde o mouse pegou, em fração do widget.
    grab: (f32, f32),
    from: POINT,
    moved: bool,
}

struct View {
    frames: Vec<Frame>,
    places: Vec<Place>,
    cities: usize,
    mons: Vec<Mon>,
    home: usize,
    brush: ID2D1SolidColorBrush,
    bar: GlassWin,
    bar_hot: Option<usize>,
    bar_dirty: bool,
    drag: Option<Drag>,
    sel: Option<Item>,
    guides: [HWND; 2],
    opened: Instant,
}

thread_local! {
    static V: RefCell<Option<View>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut View) -> R) -> Option<R> {
    V.try_with(|v| v.try_borrow_mut().ok().and_then(|mut v| v.as_mut().map(f))).ok().flatten()
}

pub fn is_open() -> bool {
    with(|_| ()).is_some()
}

pub fn owns(h: HWND) -> bool {
    with(|v| v.bar.hwnd == h || v.frames.iter().any(|f| f.hwnd == h)).unwrap_or(false)
}

pub fn dirty() -> bool {
    with(|v| v.bar_dirty || v.frames.iter().any(|f| f.dirty)).unwrap_or(false)
}

pub fn invalidate() {
    with(|v| {
        v.bar_dirty = true;
        v.bar.bg_dirty = true;
        v.frames.iter_mut().for_each(|f| f.dirty = true);
    });
}

pub fn places() -> Option<Vec<Place>> {
    with(|v| v.places.clone())
}

/// Aberta há tempo bastante para outro programa na frente querer dizer "já acabei".
pub fn settled() -> bool {
    with(|v| v.opened.elapsed() > Duration::from_secs(2)).unwrap_or(false)
}

/// `home`: o monitor onde fica o que não tem monitor escolhido (o principal).
pub fn open(gpu: &Gpu, prints: bool, home: HMONITOR, places: Vec<Place>, cities: usize) -> windows_core::Result<()> {
    close();
    let mons: Vec<Mon> = sys::monitors()
        .into_iter()
        .map(|h| Mon { hmon: h, name: if h == home { String::new() } else { vitral_desktop::monitor_name(h) }, rect: sys::monitor_info(h).rcMonitor, dpi: sys::monitor_scale(h) })
        .collect();
    let home = mons.iter().position(|m| m.hmon == home).unwrap_or(0);
    let Some(m) = mons.get(home) else { return Err(windows_core::Error::from(E_FAIL)) };
    let s = m.dpi;
    // Abaixo da ilha, mesmo com a barra superior desligada.
    let top = m.rect.top + ((sys::monitor_info(m.hmon).rcWork.top - m.rect.top) + (16.0 * s) as i32).max((56.0 * s) as i32);
    let (bw, bh) = ((BAR_W * s) as i32, (BAR_H * s) as i32);
    let left = (m.rect.left + m.rect.right - bw) / 2;
    let bar = GlassWin::new(gpu, RECT { left, top, right: left + bw, bottom: top + bh }, s, true, prints, panel_params(24.0))?;
    let brush = unsafe { gpu.d2d.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None)? };
    let mut v = View {
        frames: Vec::new(),
        places,
        cities,
        mons,
        home,
        brush,
        bar,
        bar_hot: None,
        bar_dirty: true,
        drag: None,
        sel: None,
        guides: guides(),
        opened: Instant::now(),
    };
    v.sync_frames(gpu, prints);
    v.bar.set_topmost(true);
    log::info!("widgets: arrumando {} widget(s)", v.places.len());
    V.set(Some(v));
    Ok(())
}

/// Mostra as janelas (e recebe o teclado, se não for uma demonstração).
pub fn show(focus: bool) {
    let list: Vec<HWND> = with(|v| v.frames.iter().map(|f| f.hwnd).chain([v.bar.hwnd]).collect()).unwrap_or_default();
    for h in &list {
        unsafe {
            let _ = ShowWindow(*h, SW_SHOWNOACTIVATE);
        }
    }
    if let (true, Some(h)) = (focus, list.last()) {
        unsafe {
            let _ = SetForegroundWindow(*h);
        }
    }
}

/// "Voltar ao canto": sem lugar nenhum guardado.
pub fn set_places_empty() {
    with(|v| v.places.clear());
}

/// Troca a lista (um widget entrou ou saiu).
pub fn set_places(gpu: &Gpu, prints: bool, places: Vec<Place>, cities: usize) {
    with(|v| {
        v.places = places;
        v.cities = cities;
        v.sync_frames(gpu, prints);
    });
    show(false);
}

pub fn close() {
    let Some(v) = V.try_with(|v| v.try_borrow_mut().ok().and_then(|mut v| v.take())).ok().flatten() else { return };
    unsafe {
        for g in v.guides {
            let _ = DestroyWindow(g);
        }
        for f in &v.frames {
            let _ = DestroyWindow(f.hwnd);
        }
    }
}

/// Demonstração: um widget com o mouse em cima e outro encaixando no vizinho.
pub fn demo() {
    with(|v| {
        if let Some(f) = v.frames.first_mut() {
            (f.over, f.hot, f.dirty) = (true, Some(1), true);
        }
        v.sel = v.frames.first().map(|f| f.item);
        if let Some(p) = v.places.get(1).cloned() {
            let r = v.place_rect(&p);
            v.show_guides(Some(r.left), Some(r.top), v.mon_of(&p));
        }
    });
}

/// As duas linhas de alinhamento: janelas de um pixel, na cor de destaque, que deixam o clique passar.
fn guides() -> [HWND; 2] {
    let (r, g, b) = appearance::accent();
    let c = |v: f32| (v * 255.0) as u32;
    unsafe {
        let module = GetModuleHandleW(None).unwrap_or_default();
        let _ = RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(guide_proc),
            hInstance: module.into(),
            hbrBackground: CreateSolidBrush(COLORREF(c(r) | c(g) << 8 | c(b) << 16)),
            lpszClassName: w!("VitralGuia"),
            ..Default::default()
        });
        [(); 2].map(|_| {
            let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
            let h = CreateWindowExW(ex, w!("VitralGuia"), w!("Vitral"), WS_POPUP, 0, 0, 1, 1, None, None, Some(module.into()), None).unwrap_or_default();
            let _ = SetLayeredWindowAttributes(h, COLORREF(0), 210, LWA_ALPHA);
            h
        })
    }
}

unsafe extern "system" fn guide_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, m, w, l) }
}

fn button(f: &Frame, i: usize) -> D2D_RECT_F {
    let s = f.scale;
    let (w, h) = ((f.rect.right - f.rect.left) as f32, (f.rect.bottom - f.rect.top) as f32);
    let up = if labeled(f) { 11.0 * s } else { 0.0 };
    let cx = w / 2.0 + (i as f32 - 1.0) * (BTN + 8.0) * s;
    rect(cx - BTN * s / 2.0, h / 2.0 - up - BTN * s / 2.0, BTN * s, BTN * s)
}

/// Cabe o texto embaixo dos botões?
fn labeled(f: &Frame) -> bool {
    (f.rect.bottom - f.rect.top) as f32 >= 82.0 * f.scale
}

fn bar_buttons(s: f32) -> [D2D_RECT_F; 3] {
    let (gap, y, h) = (8.0, 12.0, 34.0);
    let w = (BAR_W - 24.0 - 2.0 * gap) / 3.0;
    [0, 1, 2].map(|i| rect((12.0 + i as f32 * (w + gap)) * s, y * s, w * s, h * s))
}

fn size_name(s: Size) -> &'static str {
    match s {
        Size::Small => "Pequeno",
        Size::Medium => "Médio",
        Size::Large => "Grande",
    }
}

impl View {
    /// Monitor do widget (o principal, se o dele não estiver ligado).
    fn mon_of(&self, p: &Place) -> usize {
        self.mons.iter().position(|m| !p.monitor.is_empty() && m.name == p.monitor).unwrap_or(self.home)
    }

    /// O widget na tela.
    fn place_rect(&self, p: &Place) -> RECT {
        let m = &self.mons[self.mon_of(p)];
        let r = p.rect((m.rect.right - m.rect.left, m.rect.bottom - m.rect.top), m.dpi, self.cities);
        RECT { left: r.left + m.rect.left, top: r.top + m.rect.top, right: r.right + m.rect.left, bottom: r.bottom + m.rect.top }
    }

    fn frame_rect(&self, p: &Place) -> (RECT, f32) {
        let r = self.place_rect(p);
        let s = self.mons[self.mon_of(p)].dpi;
        let e = (PAD * s).round() as i32;
        (RECT { left: r.left - e, top: r.top - e, right: r.right + e, bottom: r.bottom + e }, s)
    }

    /// Uma moldura para cada widget, no lugar certo.
    fn sync_frames(&mut self, gpu: &Gpu, prints: bool) {
        let places = self.places.clone();
        self.frames.retain(|f| {
            let keep = places.iter().any(|p| p.item == f.item);
            if !keep {
                unsafe {
                    let _ = DestroyWindow(f.hwnd);
                }
            }
            keep
        });
        for p in &places {
            if !self.frames.iter().any(|f| f.item == p.item) {
                let (r, s) = self.frame_rect(p);
                match new_frame(gpu, prints, p.item, r, s) {
                    Ok(f) => self.frames.push(f),
                    Err(e) => log::warn!("widgets: moldura não criada ({e})"),
                }
            }
            self.move_frame(gpu, p.item);
        }
    }

    fn move_frame(&mut self, gpu: &Gpu, item: Item) {
        let Some((r, s)) = self.places.iter().find(|p| p.item == item).map(|p| self.frame_rect(p)) else { return };
        let Some(f) = self.frames.iter_mut().find(|f| f.item == item) else { return };
        if f.rect == r && f.scale == s {
            return;
        }
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let resize = (f.rect.right - f.rect.left, f.rect.bottom - f.rect.top) != (w, h);
        f.rect = r;
        if f.scale != s {
            f.scale = s;
            if let Ok(fonts) = Fonts::new(&gpu.dwrite, s) {
                f.fonts = fonts;
            }
        }
        unsafe {
            let _ = SetWindowPos(f.hwnd, None, r.left, r.top, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
        }
        if resize {
            let _ = f.surface.resize(gpu, w.max(1) as u32, h.max(1) as u32);
            f.dirty = true;
        }
    }

    fn mark(&mut self, item: Item) {
        for f in self.frames.iter_mut().filter(|f| f.item == item) {
            f.dirty = true;
        }
    }

    fn select(&mut self, item: Option<Item>) {
        if self.sel != item {
            for i in [self.sel, item].into_iter().flatten() {
                self.mark(i);
            }
            self.sel = item;
        }
    }

    /// Muda o tamanho ou o estilo sem tirar o widget do lugar (o meio dele fica parado).
    fn reshape(&mut self, gpu: &Gpu, item: Item, f: impl FnOnce(&mut Place)) {
        let Some(i) = self.places.iter().position(|p| p.item == item) else { return };
        let before = self.place_rect(&self.places[i]);
        f(&mut self.places[i]);
        let after = self.place_rect(&self.places[i]);
        let (dx, dy) = (((after.right - after.left) - (before.right - before.left)) / 2, ((after.bottom - after.top) - (before.bottom - before.top)) / 2);
        self.put(gpu, i, before.left - dx, before.top - dy);
    }

    /// Põe o canto do widget neste ponto da tela.
    fn put(&mut self, gpu: &Gpu, i: usize, left: i32, top: i32) {
        let m = &self.mons[self.mon_of(&self.places[i])];
        let (o, size, dpi) = ((m.rect.left, m.rect.top), (m.rect.right - m.rect.left, m.rect.bottom - m.rect.top), m.dpi);
        self.places[i].set_corner(left - o.0, top - o.1, size, dpi, self.cities);
        let item = self.places[i].item;
        self.move_frame(gpu, item);
        self.mark(item);
    }

    /// O mouse andou com um widget na mão. `loose`: sem encaixe (Alt).
    fn drag_to(&mut self, gpu: &Gpu, at: POINT, loose: bool) -> bool {
        let Some(d) = &mut self.drag else { return false };
        if !d.moved && (at.x - d.from.x).abs().max((at.y - d.from.y).abs()) < 4 {
            return false;
        }
        d.moved = true;
        let (item, grab) = (d.item, d.grab);
        let Some(i) = self.places.iter().position(|p| p.item == item) else { return false };
        let hmon = unsafe { MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST) };
        let mi = self.mons.iter().position(|m| m.hmon == hmon).unwrap_or(self.home);
        self.places[i].monitor = self.mons[mi].name.clone();
        let now = self.place_rect(&self.places[i]);
        let (w, h) = (now.right - now.left, now.bottom - now.top);
        let (l, t) = (at.x - (grab.0 * w as f32) as i32, at.y - (grab.1 * h as f32) as i32);
        let r = RECT { left: l, top: t, right: l + w, bottom: t + h };
        let others: Vec<RECT> = self.places.iter().filter(|p| p.item != item && self.mon_of(p) == mi).map(|p| self.place_rect(p)).collect();
        let (x, y, gx, gy) = if loose { (l, t, None, None) } else { vitral_desktop::snap(r, &others, self.mons[mi].rect, self.mons[mi].dpi) };
        self.put(gpu, i, x, y);
        self.show_guides(gx, gy, mi);
        true
    }

    fn show_guides(&self, x: Option<i32>, y: Option<i32>, mon: usize) {
        let r = self.mons[mon].rect;
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        for (g, at) in [(self.guides[0], x.map(|x| (x, r.top, 1, h))), (self.guides[1], y.map(|y| (r.left, y, w, 1)))] {
            unsafe {
                match at {
                    Some((x, y, w, h)) => {
                        let _ = SetWindowPos(g, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                    }
                    None => {
                        let _ = ShowWindow(g, SW_HIDE);
                    }
                }
            }
        }
    }

    fn draw_frame(&mut self, gpu: &Gpu, i: usize) -> windows_core::Result<()> {
        let dragging = self.drag.as_ref().is_some_and(|d| d.moved && d.item == self.frames[i].item);
        let f = &self.frames[i];
        let Some(p) = self.places.iter().find(|p| p.item == f.item) else { return Ok(()) };
        let s = f.scale;
        let (w, h) = ((f.rect.right - f.rect.left) as f32, (f.rect.bottom - f.rect.top) as f32);
        let on = f.over || self.sel == Some(f.item);
        let d = &gpu.d2d;
        unsafe {
            d.SetTarget(f.surface.d2d_target());
            d.BeginDraw();
            d.Clear(Some(&D2D1_COLOR_F::default()));
            let c = Ctx { d2d: d, brush: &self.brush, fonts: &f.fonts, scale: s, alpha: 1.0 };
            let (accent, e) = (appearance::accent(), PAD * s);
            let radius = if p.style == Style::Hands { w / 2.0 - e } else { 22.0 * p.size.k() * s };
            let card = rect(e, e, w - 2.0 * e, h - 2.0 * e);
            let line = |r: &D2D_RECT_F, o: f32, t: f32| {
                let q = D2D_RECT_F { left: r.left - o, top: r.top - o, right: r.right + o, bottom: r.bottom + o };
                d.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q, radiusX: radius + o, radiusY: radius + o }, &self.brush, t, None);
            };
            // Quase transparente: a moldura inteira recebe o mouse, mesmo no estilo sem cartão.
            c.color(0.0, 0.0, 0.0, if f.over && !dragging { 0.50 } else { 0.06 });
            c.fill_round(card, radius);
            if on || dragging {
                c.color(accent.0, accent.1, accent.2, 1.0);
                line(&card, 1.5 * s, 2.5 * s);
            } else {
                c.color(0.0, 0.0, 0.0, 0.30);
                line(&card, 1.5 * s, 3.0 * s);
                c.color(1.0, 1.0, 1.0, 0.75);
                line(&card, 1.5 * s, 1.3 * s);
            }
            if f.over && !dragging {
                for (k, g) in ["\u{E740}", "\u{E790}", "\u{E711}"].into_iter().enumerate() {
                    let r = button(f, k);
                    let hot = f.hot == Some(k);
                    let r2 = BTN * s / 2.0;
                    match (hot, k) {
                        (true, 2) => c.color(0.90, 0.24, 0.22, 1.0),
                        (true, _) => c.color(accent.0, accent.1, accent.2, 1.0),
                        _ => c.color(1.0, 1.0, 1.0, 0.24),
                    }
                    d.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { x: r.left + r2, y: r.top + r2 }, radiusX: r2, radiusY: r2 }, &self.brush);
                    if hot && k != 2 { c.on_accent(1.0) } else { c.color(1.0, 1.0, 1.0, 0.98) }
                    text::draw_raw(d, &f.fonts.icon, &self.brush, g, r);
                }
                if labeled(f) {
                    let t = match f.hot {
                        Some(0) => format!("{}: {}", tr("Tamanho"), tr(size_name(p.size))),
                        Some(1) => format!("{}: {}", tr("Estilo"), tr(p.style.name())),
                        Some(2) => tr("Tirar").into_owned(),
                        _ => tr(p.item.name()).into_owned(),
                    };
                    let b = button(f, 1);
                    c.color(1.0, 1.0, 1.0, 0.96);
                    text::draw_raw(d, &f.fonts.small_center, &self.brush, &t, rect(e + 6.0 * s, b.bottom + 4.0 * s, w - 2.0 * e - 12.0 * s, 18.0 * s));
                }
            }
            let end = d.EndDraw(None, None);
            d.SetTarget(None);
            end?;
        }
        f.surface.present()?;
        self.frames[i].dirty = false;
        Ok(())
    }

    fn draw_bar(&mut self, gpu: &Gpu, capture: Option<&Capture>, quality: Quality) -> windows_core::Result<()> {
        let s = self.bar.scale;
        let (w, h) = self.bar.size_px();
        let hot = self.bar_hot;
        self.bar_dirty = false;
        self.bar.draw(gpu, capture, quality, ShapeRect { x: 0.0, y: 0.0, w, h }, None, |c| {
            for (i, (r, t)) in bar_buttons(s).iter().zip(["Adicionar widget", "Voltar ao canto", "Pronto"]).enumerate() {
                let over = hot == Some(i);
                if i == 2 {
                    c.accent(if over { 1.0 } else { 0.90 });
                    c.fill_round(*r, 11.0 * s);
                    c.on_accent(1.0);
                } else {
                    c.white(if over { 0.20 } else { 0.10 });
                    c.fill_round(*r, 11.0 * s);
                    c.white(0.95);
                }
                text::draw(c.d2d, &c.fonts.button, c.brush, t, *r);
            }
            c.white(0.62);
            text::draw(c.d2d, &c.fonts.small_center, c.brush, "Arraste para mover. Segure Alt para não encaixar.", rect(10.0 * s, 53.0 * s, w - 20.0 * s, 20.0 * s));
        })
    }
}

fn new_frame(gpu: &Gpu, prints: bool, item: Item, r: RECT, scale: f32) -> windows_core::Result<Frame> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    unsafe {
        let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let hwnd = CreateWindowExW(ex, crate::glasswin::CLASS_NAME, w!("Vitral"), WS_POPUP, r.left, r.top, w, h, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
        sys::guard_capture(hwnd, prints);
        match Surface::new(gpu, hwnd, w.max(1) as u32, h.max(1) as u32).and_then(|s| Ok((s, Fonts::new(&gpu.dwrite, scale)?))) {
            Ok((surface, fonts)) => Ok(Frame { hwnd, item, surface, fonts, rect: r, scale, over: false, hot: None, dirty: true }),
            Err(e) => {
                let _ = DestroyWindow(hwnd);
                Err(e)
            }
        }
    }
}

pub fn frame(gpu: &Gpu, capture: Option<&Capture>, quality: Quality) -> windows_core::Result<()> {
    with(|v| {
        for i in 0..v.frames.len() {
            if v.frames[i].dirty {
                v.draw_frame(gpu, i)?;
            }
        }
        if v.bar_dirty { v.draw_bar(gpu, capture, quality) } else { Ok(()) }
    })
    .unwrap_or(Ok(()))
}

pub fn handle(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM, gpu: Option<&Gpu>) -> (Option<LRESULT>, Option<Out>) {
    let done = Some(LRESULT(0));
    // Fora do empréstimo: soltar e prender o mouse manda mensagens para nós mesmos.
    match msg {
        WM_LBUTTONDOWN => unsafe {
            SetCapture(hwnd);
        },
        WM_LBUTTONUP => unsafe {
            let _ = ReleaseCapture();
        },
        _ => {}
    }
    let Some(gpu) = gpu else { return (None, None) };
    let pt = ((lp.0 & 0xffff) as i16 as f32, ((lp.0 >> 16) & 0xffff) as i16 as f32);
    let key_down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) } < 0;
    with(|v| {
        let which = v.frames.iter().position(|f| f.hwnd == hwnd);
        match msg {
            WM_MOUSEACTIVATE => (Some(LRESULT(MA_ACTIVATE as isize)), None),
            WM_SETCURSOR => {
                let hand = if let Some(i) = which { v.frames[i].hot.is_some() } else { v.bar_hot.is_some() };
                let c = if hand { IDC_HAND } else if which.is_some() { IDC_SIZEALL } else { IDC_ARROW };
                unsafe {
                    SetCursor(LoadCursorW(None, c).ok());
                }
                (Some(LRESULT(1)), None)
            }
            WM_MOUSEMOVE => {
                if v.drag.is_some() {
                    let mut at = POINT::default();
                    unsafe {
                        let _ = GetCursorPos(&mut at);
                    }
                    return (done, v.drag_to(gpu, at, key_down(VK_MENU)).then_some(Out::Changed));
                }
                let mut leave = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                unsafe {
                    let _ = TrackMouseEvent(&mut leave);
                }
                if let Some(i) = which {
                    let f = &v.frames[i];
                    let hot = (0..3).find(|k| hit(&button(f, *k), pt.0, pt.1));
                    if !f.over || f.hot != hot {
                        let f = &mut v.frames[i];
                        (f.over, f.hot, f.dirty) = (true, hot, true);
                    }
                } else {
                    let hot = bar_buttons(v.bar.scale).iter().position(|r| hit(r, pt.0, pt.1));
                    v.bar_dirty |= hot != v.bar_hot;
                    v.bar_hot = hot;
                }
                (done, None)
            }
            WM_MOUSELEAVE => {
                match which {
                    Some(i) => {
                        let f = &mut v.frames[i];
                        (f.over, f.hot, f.dirty) = (false, None, true);
                    }
                    None => {
                        v.bar_dirty |= v.bar_hot.is_some();
                        v.bar_hot = None;
                    }
                }
                (done, None)
            }
            WM_LBUTTONDOWN => {
                if let Some(i) = which {
                    let item = v.frames[i].item;
                    v.select(Some(item));
                    if !(0..3).any(|k| hit(&button(&v.frames[i], k), pt.0, pt.1)) {
                        let mut from = POINT::default();
                        unsafe {
                            let _ = GetCursorPos(&mut from);
                        }
                        if let Some(r) = v.places.iter().find(|p| p.item == item).map(|p| v.place_rect(p)) {
                            let part = |at: i32, lo: i32, hi: i32| ((at - lo) as f32 / (hi - lo).max(1) as f32).clamp(0.0, 1.0);
                            v.drag = Some(Drag { item, grab: (part(from.x, r.left, r.right), part(from.y, r.top, r.bottom)), from, moved: false });
                        }
                    }
                }
                (done, None)
            }
            WM_LBUTTONUP => {
                if let Some(d) = v.drag.take() {
                    v.show_guides(None, None, v.home);
                    v.mark(d.item);
                    return (done, None);
                }
                let out = if let Some(i) = which {
                    let item = v.frames[i].item;
                    match (0..3).find(|k| hit(&button(&v.frames[i], *k), pt.0, pt.1)) {
                        Some(0) => {
                            v.reshape(gpu, item, |p| p.size = p.size.next());
                            Some(Out::Changed)
                        }
                        Some(1) => {
                            v.reshape(gpu, item, |p| p.style = p.style.next(item));
                            Some(Out::Changed)
                        }
                        Some(2) => Some(Out::Remove(item)),
                        _ => None,
                    }
                } else {
                    match bar_buttons(v.bar.scale).iter().position(|r| hit(r, pt.0, pt.1)) {
                        Some(0) => Some(Out::Add),
                        Some(1) => Some(Out::Reset),
                        Some(2) => Some(Out::Done),
                        _ => None,
                    }
                };
                (done, out)
            }
            WM_CAPTURECHANGED => {
                if v.drag.take().is_some() {
                    v.show_guides(None, None, v.home);
                }
                v.frames.iter_mut().for_each(|f| f.dirty = true);
                (done, None)
            }
            // Alt sozinho não abre o menu da janela (ele solta o encaixe).
            WM_SYSKEYDOWN | WM_SYSKEYUP if wp.0 == VK_MENU.0 as usize => (done, None),
            WM_KEYDOWN => {
                let step = if key_down(VK_SHIFT) { 10 } else { 1 };
                let by = match VIRTUAL_KEY(wp.0 as u16) {
                    VK_ESCAPE | VK_RETURN => return (done, Some(Out::Done)),
                    VK_DELETE => return (done, v.sel.map(Out::Remove)),
                    VK_TAB => {
                        let at = v.frames.iter().position(|f| Some(f.item) == v.sel);
                        let n = v.frames.len();
                        let next = match (at, key_down(VK_SHIFT)) {
                            _ if n == 0 => return (done, None),
                            (None, _) => 0,
                            (Some(i), false) => (i + 1) % n,
                            (Some(i), true) => (i + n - 1) % n,
                        };
                        let item = v.frames[next].item;
                        v.select(Some(item));
                        return (done, None);
                    }
                    VK_LEFT => (-step, 0),
                    VK_RIGHT => (step, 0),
                    VK_UP => (0, -step),
                    VK_DOWN => (0, step),
                    _ => return (None, None),
                };
                let Some(i) = v.places.iter().position(|p| Some(p.item) == v.sel) else { return (done, None) };
                let r = v.place_rect(&v.places[i]);
                v.put(gpu, i, r.left + by.0, r.top + by.1);
                (done, Some(Out::Changed))
            }
            WM_CLOSE => (done, Some(Out::Done)),
            _ => (None, None),
        }
    })
    .unwrap_or((None, None))
}
