//! Boas-vindas do primeiro uso: o vidro "se forma" na tela e, em 4 passos, a pessoa escolhe
//! o tema (e claro ou escuro), o idioma, o lugar do dock e como a barra divide a tela (e se o
//! Vitral aparece nos prints). Cada escolha vale na hora.
//! Esc pula; dá para rever pelas Configurações › Diagnóstico.

use std::cell::RefCell;
use std::time::Instant;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::UI::Input::KeyboardAndMouse::{SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent};
use windows::Win32::UI::WindowsAndMessaging::*;

use vitral_core::i18n::Lang;
use vitral_glass::capture::Capture;
use vitral_glass::{Quality, ShapeRect};
use vitral_render::Gpu;

use crate::draw::{Ctx, hit, rect};
use crate::glasswin::{GlassWin, panel_params};
use crate::text;
use crate::topbar::BarMode;

const TIMER: usize = 1;
const WM_MOUSE_LEAVE: u32 = 0x02A3;
/// Tamanho da janela (pixels lógicos).
const W: f32 = 640.0;
const H: f32 = 430.0;
/// Quanto tempo o vidro leva para "se formar" ao abrir (s).
const FORM_S: f32 = 0.75;
/// Último passo (contando do zero).
const LAST: usize = 3;

/// O que a pessoa escolheu (a janela principal aplica).
pub enum Out {
    Theme(&'static str),
    Mode(&'static str),
    Lang(&'static str),
    /// Borda do dock (`dock::Edge::key`).
    Edge(&'static str),
    /// Como a barra divide a tela.
    Bar(BarMode),
    /// Aparecer nos prints.
    Prints(bool),
    Done,
}

pub const THEMES: [(&str, &str); 5] = [("vidro_liquido", "Vidro Líquido"), ("vidro", "Vidro"), ("acrilico", "Acrílico"), ("suave", "Suave"), ("preto", "Preto")];
pub const MODES: [(&str, &str); 3] = [("escuro", "Escuro"), ("claro", "Claro"), ("auto", "Igual ao Windows")];
pub const EDGES: [(&str, &str, &str); 4] = [("baixo", "Embaixo", "\u{E74B}"), ("esquerda", "À esquerda", "\u{E76B}"), ("direita", "À direita", "\u{E76C}"), ("cima", "Em cima", "\u{E74A}")];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Theme(usize),
    Mode(usize),
    Lang(usize),
    Edge(usize),
    Bar(usize),
    Prints,
    Back,
    Next,
    Skip,
}

struct Welcome {
    win: GlassWin,
    step: usize,
    /// Quando o passo atual começou (para o texto entrar deslizando).
    step_at: Instant,
    opened: Instant,
    hover: Option<Hit>,
    tracking: bool,
    theme: &'static str,
    mode: &'static str,
    lang: Lang,
    edge: &'static str,
    bar: BarMode,
    prints: bool,
    dirty: bool,
}

thread_local! {
    static OPEN: RefCell<Option<Welcome>> = const { RefCell::new(None) };
}

/// Abre as boas-vindas com as escolhas de agora marcadas.
pub fn open(gpu: &Gpu, prints: bool, theme: &str, mode: &str, edge: &str, bar: BarMode) -> windows_core::Result<()> {
    close();
    let hmon = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
    let work = crate::sys::monitor_info(hmon).rcWork;
    let s = crate::sys::monitor_scale(hmon);
    let (w, h) = ((W * s) as i32, (H * s) as i32);
    let left = work.left + (work.right - work.left - w) / 2;
    let top = work.top + (work.bottom - work.top - h) / 2;
    let mut params = panel_params(28.0);
    params.tint = [0.04, 0.045, 0.06, 0.55];
    params.cursor_radius = 140.0;
    params.cursor_intensity = 0.07;
    let win = GlassWin::new(gpu, RECT { left, top, right: left + w, bottom: top + h }, s, true, prints, params)?;
    win.show(true);
    unsafe {
        let _ = SetForegroundWindow(win.hwnd);
        let _ = SetFocus(Some(win.hwnd));
        SetTimer(Some(win.hwnd), TIMER, 16, None);
    }
    let pick = |list: &[(&'static str, &'static str)], k: &str| list.iter().find(|x| x.0 == k).map_or(list[0].0, |x| x.0);
    log::info!("boas-vindas: abertas");
    let now = Instant::now();
    OPEN.with(|o| {
        *o.borrow_mut() = Some(Welcome {
            win,
            step: 0,
            step_at: now,
            opened: now,
            hover: None,
            tracking: false,
            theme: pick(&THEMES, theme),
            mode: pick(&MODES, mode),
            lang: vitral_core::i18n::current(),
            edge: EDGES.iter().find(|x| x.0 == edge).map_or(EDGES[0].0, |x| x.0),
            bar,
            prints,
            dirty: true,
        })
    });
    Ok(())
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

impl Welcome {
    fn s(&self) -> f32 {
        self.win.scale
    }

    fn animating(&self) -> bool {
        !crate::appearance::reduced_motion() && (self.opened.elapsed().as_secs_f32() < FORM_S + 0.1 || self.step_at.elapsed().as_secs_f32() < 0.4)
    }

    /// Lugares dos botões deste passo (pixels da janela).
    fn hits(&self) -> Vec<(Hit, D2D_RECT_F)> {
        let s = self.s();
        let mut v = Vec::new();
        let (x0, y0) = (40.0 * s, 150.0 * s);
        match self.step {
            0 => {
                let cw = 104.0 * s;
                for i in 0..THEMES.len() {
                    v.push((Hit::Theme(i), rect(x0 + i as f32 * (cw + 7.0 * s), y0, cw, 96.0 * s)));
                }
                let mw = 180.0 * s;
                for i in 0..MODES.len() {
                    v.push((Hit::Mode(i), rect(x0 + i as f32 * (mw + 10.0 * s), y0 + 120.0 * s, mw, 38.0 * s)));
                }
            }
            1 => {
                let (cw, ch) = (132.0 * s, 46.0 * s);
                for (i, _) in Lang::ALL.iter().enumerate() {
                    let (c, r) = (i % 4, i / 4);
                    v.push((Hit::Lang(i), rect(x0 + c as f32 * (cw + 8.0 * s), y0 + r as f32 * (ch + 10.0 * s), cw, ch)));
                }
            }
            LAST => {
                let cw = 180.0 * s;
                for i in 0..BarMode::ALL.len() {
                    v.push((Hit::Bar(i), rect(x0 + i as f32 * (cw + 10.0 * s), y0, cw, 116.0 * s)));
                }
                v.push((Hit::Prints, rect(x0, y0 + 128.0 * s, (W - 80.0) * s, 50.0 * s)));
            }
            _ => {
                let cw = 128.0 * s;
                for i in 0..EDGES.len() {
                    v.push((Hit::Edge(i), rect(x0 + i as f32 * (cw + 10.0 * s), y0, cw, 120.0 * s)));
                }
            }
        }
        let by = (H - 64.0) * s;
        if self.step > 0 {
            v.push((Hit::Back, rect(40.0 * s, by, 110.0 * s, 38.0 * s)));
        } else {
            v.push((Hit::Skip, rect(40.0 * s, by, 110.0 * s, 38.0 * s)));
        }
        v.push((Hit::Next, rect((W - 40.0 - 150.0) * s, by, 150.0 * s, 38.0 * s)));
        v
    }

    fn selected(&self, h: Hit) -> bool {
        match h {
            Hit::Theme(i) => THEMES[i].0 == self.theme,
            Hit::Mode(i) => MODES[i].0 == self.mode,
            Hit::Lang(i) => Lang::ALL[i] == self.lang,
            Hit::Edge(i) => EDGES[i].0 == self.edge,
            Hit::Bar(i) => BarMode::ALL[i] == self.bar,
            Hit::Prints => self.prints,
            _ => false,
        }
    }

    fn frame(&mut self, gpu: &Gpu, capture: Option<&Capture>, quality: Quality) -> windows_core::Result<()> {
        let s = self.s();
        let (wp, hp) = self.win.size_px();
        let reduced = crate::appearance::reduced_motion();
        // O vidro se forma: cresce do centro (88% → 100%) e o conteúdo aparece depois.
        let form = if reduced { 1.0 } else { ease(self.opened.elapsed().as_secs_f32() / FORM_S) };
        let grow = 0.88 + 0.12 * form;
        let (gw, gh) = (wp * grow, hp * grow);
        let shape = ShapeRect { x: (wp - gw) / 2.0, y: (hp - gh) / 2.0, w: gw, h: gh };
        let content_a = if reduced { 1.0 } else { ((self.opened.elapsed().as_secs_f32() - FORM_S * 0.45) / (FORM_S * 0.55)).clamp(0.0, 1.0) };
        let slide = if reduced { 1.0 } else { ease(self.step_at.elapsed().as_secs_f32() / 0.35) };
        // Um brilho passa em diagonal enquanto o vidro se forma.
        let sheen = if reduced { None } else { Some(self.opened.elapsed().as_secs_f32() / (FORM_S * 1.2)).filter(|t| *t < 1.0) };
        self.dirty = self.animating();
        let hits = self.hits();
        let step = self.step;
        let hover = self.hover;
        let sel: Vec<bool> = hits.iter().map(|(h, _)| self.selected(*h)).collect();
        self.win.draw(gpu, capture, quality, shape, None, |c0: &Ctx| {
            let c = Ctx { d2d: c0.d2d, brush: c0.brush, fonts: c0.fonts, scale: c0.scale, alpha: content_a };
            let c = &c;
            if let Some(t) = sheen {
                let x = -wp * 0.3 + t * wp * 1.6;
                let band = 70.0 * s;
                unsafe {
                    let old = {
                        let mut m = windows_numerics::Matrix3x2::default();
                        c0.d2d.GetTransform(&mut m);
                        m
                    };
                    c0.d2d.SetTransform(&(windows_numerics::Matrix3x2::translation(-wp / 2.0, -hp / 2.0) * windows_numerics::Matrix3x2::rotation(20.0) * windows_numerics::Matrix3x2::translation(wp / 2.0, hp / 2.0)));
                    c0.brush.SetColor(&windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.10 * (1.0 - t) });
                    c0.d2d.FillRectangle(&rect(x, -hp, band, hp * 3.0), c0.brush);
                    c0.d2d.SetTransform(&old);
                }
            }
            let dx = (1.0 - slide) * 24.0 * s;
            let (title, sub) = match step {
                0 => ("Bem-vindo ao Vitral", "Escolha o visual do vidro. Dá para mudar quando quiser."),
                1 => ("Idioma", "Em que idioma o Vitral fala com você?"),
                LAST => ("A barra de cima", "Como ela divide a tela com as janelas?"),
                _ => ("Onde fica o dock?", "O dock guarda seus apps. Ele some quando você não precisa."),
            };
            // Os pontinhos dos passos.
            for i in 0..=LAST {
                let on = i == step;
                if on {
                    c.accent(0.95);
                } else {
                    c.white(0.25);
                }
                c.fill_round(rect(40.0 * s + i as f32 * 22.0 * s, 34.0 * s, if on { 16.0 * s } else { 8.0 * s }, 6.0 * s), 3.0 * s);
            }
            c.white(0.97);
            let big = c.fonts.big.clone();
            unsafe {
                let _ = big.SetTextAlignment(windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_LEADING);
            }
            text::draw(c.d2d, &big, c.brush, title, rect(38.0 * s + dx, 52.0 * s, wp - 80.0 * s, 54.0 * s));
            unsafe {
                let _ = big.SetTextAlignment(windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            c.white(0.62);
            text::draw(c.d2d, &c.fonts.body, c.brush, sub, rect(40.0 * s + dx, 106.0 * s, wp - 80.0 * s, 26.0 * s));
            for (k, (h, r)) in hits.iter().enumerate() {
                let r = D2D_RECT_F { left: r.left + dx, right: r.right + dx, ..*r };
                let on = sel[k];
                let hov = hover == Some(*h);
                match h {
                    Hit::Back | Hit::Skip => {
                        c.white(if hov { 0.14 } else { 0.07 });
                        c.fill_round(r, 19.0 * s);
                        c.white(0.85);
                        text::draw(c.d2d, &c.fonts.button, c.brush, if *h == Hit::Back { "Voltar" } else { "Pular" }, r);
                    }
                    Hit::Next => {
                        c.accent(if hov { 1.0 } else { 0.88 });
                        c.fill_round(r, 19.0 * s);
                        c.on_accent(1.0);
                        text::draw(c.d2d, &c.fonts.button, c.brush, if step == LAST { "Começar" } else { "Próximo" }, r);
                    }
                    _ => {
                        if on {
                            c.accent(0.30);
                        } else {
                            c.white(if hov { 0.13 } else { 0.07 });
                        }
                        c.fill_round(r, 14.0 * s);
                        if on {
                            c.accent(1.0);
                            unsafe {
                                c.d2d.DrawRoundedRectangle(
                                    &windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT { rect: r, radiusX: 14.0 * s, radiusY: 14.0 * s },
                                    c.brush,
                                    2.0 * s,
                                    None,
                                );
                            }
                        }
                        match h {
                            Hit::Theme(i) => {
                                // Amostra do material: um vidrinho com o brilho de cada tema.
                                let sw = rect(r.left + 14.0 * s, r.top + 12.0 * s, r.right - r.left - 28.0 * s, 44.0 * s);
                                let (a, rim) = match THEMES[*i].0 {
                                    "preto" => (0.85, 0.10),
                                    "acrilico" => (0.40, 0.18),
                                    "suave" => (0.22, 0.10),
                                    "vidro" => (0.16, 0.25),
                                    _ => (0.10, 0.45),
                                };
                                c.color(0.02, 0.025, 0.04, a);
                                c.fill_round(sw, 10.0 * s);
                                c.white(rim);
                                unsafe {
                                    c.d2d.DrawRoundedRectangle(
                                        &windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT { rect: sw, radiusX: 10.0 * s, radiusY: 10.0 * s },
                                        c.brush,
                                        1.2 * s,
                                        None,
                                    );
                                }
                                c.white(0.92);
                                text::draw(c.d2d, &c.fonts.button, c.brush, THEMES[*i].1, rect(r.left, r.bottom - 34.0 * s, r.right - r.left, 26.0 * s));
                            }
                            Hit::Mode(i) => {
                                c.white(0.92);
                                text::draw(c.d2d, &c.fonts.button, c.brush, MODES[*i].1, r);
                            }
                            Hit::Lang(i) => {
                                c.white(0.92);
                                let name: &'static str = Lang::ALL[*i].native_name();
                                let wide: Vec<u16> = name.encode_utf16().collect();
                                unsafe {
                                    c.d2d.DrawText(
                                        &wide,
                                        &c.fonts.body_center,
                                        &r,
                                        c.brush,
                                        windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                                        windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                                    );
                                }
                            }
                            Hit::Edge(i) => {
                                // Desenho da tela com o dock no lado escolhido.
                                let scr = rect(r.left + 24.0 * s, r.top + 14.0 * s, r.right - r.left - 48.0 * s, 56.0 * s);
                                c.white(0.10);
                                c.fill_round(scr, 6.0 * s);
                                c.accent(if on { 1.0 } else { 0.6 });
                                let t = 6.0 * s;
                                let bar = match EDGES[*i].0 {
                                    "esquerda" => rect(scr.left + 3.0 * s, scr.top + 12.0 * s, t, scr.bottom - scr.top - 24.0 * s),
                                    "direita" => rect(scr.right - 3.0 * s - t, scr.top + 12.0 * s, t, scr.bottom - scr.top - 24.0 * s),
                                    "cima" => rect(scr.left + 16.0 * s, scr.top + 3.0 * s, scr.right - scr.left - 32.0 * s, t),
                                    _ => rect(scr.left + 16.0 * s, scr.bottom - 3.0 * s - t, scr.right - scr.left - 32.0 * s, t),
                                };
                                c.fill_round(bar, 3.0 * s);
                                c.white(0.92);
                                text::draw(c.d2d, &c.fonts.button, c.brush, EDGES[*i].1, rect(r.left, r.bottom - 38.0 * s, r.right - r.left, 28.0 * s));
                            }
                            Hit::Bar(i) => {
                                // Tela com a barra em cima e uma janela embaixo, atrás, ou ocupando tudo.
                                let scr = rect(r.left + 38.0 * s, r.top + 12.0 * s, r.right - r.left - 76.0 * s, 58.0 * s);
                                let m = BarMode::ALL[*i];
                                c.white(0.10);
                                c.fill_round(scr, 6.0 * s);
                                let top = if m == BarMode::Reserve { 11.0 * s } else { 3.0 * s };
                                c.white(0.22);
                                c.fill_round(rect(scr.left + 3.0 * s, scr.top + top, scr.right - scr.left - 6.0 * s, scr.bottom - scr.top - top - 3.0 * s), 4.0 * s);
                                // Escondida: só um fio no topo.
                                let t = if m == BarMode::Hide { 1.5 * s } else { 6.0 * s };
                                c.accent(if on { 1.0 } else { 0.6 });
                                c.fill_round(rect(scr.left + 3.0 * s, scr.top + if m == BarMode::Hide { 0.0 } else { 2.5 * s }, scr.right - scr.left - 6.0 * s, t), t * 0.5);
                                c.white(0.92);
                                text::draw(c.d2d, &c.fonts.button, c.brush, m.label(), rect(r.left, r.bottom - 38.0 * s, r.right - r.left, 28.0 * s));
                            }
                            Hit::Prints => {
                                let tw = r.right - r.left - 90.0 * s;
                                c.white(0.94);
                                text::draw(c.d2d, &c.fonts.title, c.brush, "Aparecer nos prints", rect(r.left + 16.0 * s, r.top + 5.0 * s, tw, 22.0 * s));
                                c.white(0.6);
                                text::draw(c.d2d, &c.fonts.small, c.brush, "Também nas gravações. Enquanto estiver ligado, o vidro fica fixo.", rect(r.left + 16.0 * s, r.top + 26.0 * s, tw, 18.0 * s));
                                let k = rect(r.right - 60.0 * s, r.top + 13.0 * s, 44.0 * s, 24.0 * s);
                                if on { c.accent(0.95) } else { c.white(0.16) }
                                c.fill_round(k, 12.0 * s);
                                c.color(1.0, 1.0, 1.0, 0.96);
                                c.fill_round(rect(if on { k.right - 21.0 * s } else { k.left + 3.0 * s }, k.top + 3.0 * s, 18.0 * s, 18.0 * s), 9.0 * s);
                            }
                            _ => {}
                        }
                    }
                }
            }
        })
    }

    fn click(&mut self, h: Hit, out: &mut Vec<Out>) -> bool {
        match h {
            Hit::Theme(i) => {
                self.theme = THEMES[i].0;
                out.push(Out::Theme(self.theme));
            }
            Hit::Mode(i) => {
                self.mode = MODES[i].0;
                out.push(Out::Mode(self.mode));
            }
            Hit::Lang(i) => {
                self.lang = Lang::ALL[i];
                out.push(Out::Lang(self.lang.code()));
            }
            Hit::Edge(i) => {
                self.edge = EDGES[i].0;
                out.push(Out::Edge(self.edge));
            }
            Hit::Bar(i) => {
                self.bar = BarMode::ALL[i];
                out.push(Out::Bar(self.bar));
            }
            Hit::Prints => {
                self.prints = !self.prints;
                out.push(Out::Prints(self.prints));
            }
            Hit::Back => self.go(self.step.saturating_sub(1)),
            Hit::Next if self.step < LAST => self.go(self.step + 1),
            Hit::Next | Hit::Skip => {
                out.push(Out::Done);
                return true;
            }
        }
        crate::sounds::play(crate::sounds::Sound::Pin);
        self.dirty = true;
        false
    }

    fn go(&mut self, step: usize) {
        self.step = step;
        self.step_at = Instant::now();
        self.hover = None;
        self.dirty = true;
    }

    /// (resposta, fechar)
    fn handle(&mut self, msg: u32, wp: WPARAM, lp: LPARAM, out: &mut Vec<Out>) -> (Option<LRESULT>, bool) {
        let pt = || ((lp.0 & 0xffff) as i16 as f32, ((lp.0 >> 16) & 0xffff) as i16 as f32);
        match msg {
            WM_MOUSEACTIVATE => (Some(LRESULT(MA_ACTIVATE as isize)), false),
            WM_TIMER if wp.0 == TIMER => {
                if self.animating() {
                    self.dirty = true;
                    unsafe {
                        let _ = PostMessageW(None, WM_NULL, WPARAM(0), LPARAM(0));
                    }
                }
                (Some(LRESULT(0)), false)
            }
            WM_MOUSEMOVE => {
                if !self.tracking {
                    let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.win.hwnd, dwHoverTime: 0 };
                    unsafe {
                        let _ = TrackMouseEvent(&mut t);
                    }
                    self.tracking = true;
                }
                let (x, y) = pt();
                let h = self.hits().into_iter().find(|(_, r)| hit(r, x, y)).map(|(h, _)| h);
                if h != self.hover {
                    self.hover = h;
                    self.dirty = true;
                }
                (Some(LRESULT(0)), false)
            }
            WM_MOUSE_LEAVE => {
                self.tracking = false;
                self.hover = None;
                self.dirty = true;
                (Some(LRESULT(0)), false)
            }
            WM_LBUTTONUP => {
                let (x, y) = pt();
                let h = self.hits().into_iter().find(|(_, r)| hit(r, x, y)).map(|(h, _)| h);
                let close = h.is_some_and(|h| self.click(h, out));
                (Some(LRESULT(0)), close)
            }
            WM_KEYDOWN => match wp.0 as u16 {
                0x1B => {
                    out.push(Out::Done);
                    (Some(LRESULT(0)), true)
                }
                0x0D | 0x27 => (Some(LRESULT(0)), self.click(Hit::Next, out)),
                0x25 => {
                    self.go(self.step.saturating_sub(1));
                    (Some(LRESULT(0)), false)
                }
                _ => (Some(LRESULT(0)), false),
            },
            _ => (None, false),
        }
    }
}

/// Vai direto a um passo (demonstração).
pub fn show_step(step: usize) {
    OPEN.with(|o| {
        if let Ok(mut g) = o.try_borrow_mut() {
            if let Some(w) = g.as_mut() {
                w.go(step.min(LAST));
            }
        }
    });
}

pub fn close() {
    let w = OPEN.with(|o| o.try_borrow_mut().ok().and_then(|mut g| g.take()));
    if let Some(w) = &w {
        unsafe {
            let _ = KillTimer(Some(w.win.hwnd), TIMER);
        }
    }
    drop(w);
}

pub fn hwnd() -> Option<HWND> {
    OPEN.with(|o| o.try_borrow().ok().and_then(|g| g.as_ref().map(|w| w.win.hwnd)))
}

pub fn dirty() -> bool {
    OPEN.with(|o| o.try_borrow().ok().is_some_and(|g| g.as_ref().is_some_and(|w| w.dirty)))
}

fn with(f: impl FnOnce(&mut Welcome)) {
    OPEN.with(|o| {
        if let Ok(mut g) = o.try_borrow_mut() {
            if let Some(w) = g.as_mut() {
                f(w);
            }
        }
    });
}

pub fn invalidate() {
    with(|w| w.dirty = true);
}

pub fn mark_bg_dirty() {
    with(|w| {
        w.win.bg_dirty = true;
        w.dirty = true;
    });
}

pub fn frame(gpu: &Gpu, capture: Option<&Capture>, quality: Quality) {
    let failed = OPEN.with(|o| {
        let Ok(mut g) = o.try_borrow_mut() else { return false };
        let Some(w) = g.as_mut() else { return false };
        if !w.dirty {
            return false;
        }
        match w.frame(gpu, capture, quality) {
            Ok(()) => false,
            Err(e) => {
                log::warn!("boas-vindas: erro ao desenhar ({e})");
                true
            }
        }
    });
    if failed {
        close();
    }
}

/// Mensagens da janela: a resposta e o que a pessoa escolheu.
pub fn handle(msg: u32, wp: WPARAM, lp: LPARAM) -> (Option<LRESULT>, Vec<Out>) {
    let mut out = Vec::new();
    let mut want_close = false;
    let r = OPEN.with(|o| {
        let Ok(mut g) = o.try_borrow_mut() else { return None };
        let w = g.as_mut()?;
        let (r, c) = w.handle(msg, wp, lp, &mut out);
        want_close = c;
        r
    });
    if want_close {
        close();
        return (Some(LRESULT(0)), out);
    }
    (r, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_match_dock_keys() {
        for (k, _, _) in EDGES {
            assert_eq!(crate::dock::Edge::from_key(Some(k)).key(), k);
        }
    }
}
