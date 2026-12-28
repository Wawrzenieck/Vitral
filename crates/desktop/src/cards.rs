//! O desenho de cada widget solto: um cartão com a própria imagem de tela, do tamanho exato dele.
//! Mover só muda a posição; redesenha apenas quando o que ele mostra muda.

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectComposition::IDCompositionVisual;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::{DXGI_PRESENT, IDXGISwapChain1};
use windows_core::{Interface, w};
use windows_numerics::{Matrix3x2, Vector2};

use crate::place::Style;
use crate::scene::{BYTES, Gfx, chain_bytes, load_image};
use crate::{Item, Sky};
use vitral_core::i18n::tr;

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Clock(u32, u32),
    /// Dia da semana (0 = domingo), dia e mês.
    Date(usize, u32, u32),
    Weather(crate::WeatherNow),
    /// Cidade, hora e " +1" quando já é outro dia.
    World(Vec<(String, String)>),
    /// O quê e quando.
    Reminder(String, String),
    /// Quantas abertas e as primeiras.
    Tasks(usize, Vec<String>),
    Timer(String),
    Batteries(Vec<(String, u8, bool)>),
    System(u32, u32),
    Music(String, String),
    Photo(std::path::PathBuf),
    /// Arrumando e sem nada para mostrar agora: o nome do widget.
    Empty(Item),
}

/// Como um cartão deve estar agora.
#[derive(Clone, Debug, PartialEq)]
pub struct Want {
    pub item: Item,
    pub style: Style,
    /// Dentro do monitor, em pixels.
    pub rect: RECT,
    /// Pixels por DIP deste cartão (escala da tela × tamanho escolhido).
    pub k: f32,
    pub content: Content,
    pub accent: [f32; 3],
}

/// O papel de parede (em pixels da tela) e quanto dele sobra à esquerda e em cima.
type Behind<'a> = Option<(&'a ID2D1Bitmap1, (f32, f32))>;

pub struct Card {
    pub want: Want,
    swap: IDXGISwapChain1,
    target: ID2D1Bitmap1,
    pub visual: IDCompositionVisual,
    bytes: usize,
    photo: Option<(std::path::PathBuf, ID2D1Bitmap1)>,
}

impl Card {
    pub fn new(gfx: &Gfx, want: Want) -> windows_core::Result<Self> {
        let (w, h) = ((want.rect.right - want.rect.left).max(1) as u32, (want.rect.bottom - want.rect.top).max(1) as u32);
        let (swap, target) = gfx.chain(w, h, true)?;
        let visual = unsafe { gfx.dcomp.CreateVisual()? };
        unsafe {
            visual.SetContent(&swap)?;
        }
        let bytes = chain_bytes(w, h);
        BYTES.fetch_add(bytes, std::sync::atomic::Ordering::Relaxed);
        let c = Self { want, swap, target, visual, bytes, photo: None };
        c.place();
        Ok(c)
    }

    pub fn place(&self) {
        unsafe {
            let _ = self.visual.SetOffsetX2(self.want.rect.left as f32);
            let _ = self.visual.SetOffsetY2(self.want.rect.top as f32);
        }
    }

    pub fn same_size(&self, r: &RECT) -> bool {
        let o = &self.want.rect;
        (o.right - o.left, o.bottom - o.top) == (r.right - r.left, r.bottom - r.top)
    }

    pub fn draw(&mut self, gfx: &Gfx, behind: Behind) {
        let (w, h) = ((self.want.rect.right - self.want.rect.left) as f32, (self.want.rect.bottom - self.want.rect.top) as f32);
        match &self.want.content {
            Content::Photo(p) if self.photo.as_ref().is_none_or(|(q, _)| q != p) => {
                self.photo = load_image(gfx, p, w as u32, h as u32, None).map_err(|e| log::info!("widgets: foto não abriu ({e})")).ok().map(|b| (p.clone(), b));
            }
            Content::Photo(_) => {}
            _ => self.photo = None,
        }
        paint(gfx, &self.target, &self.want, behind, self.photo.as_ref().map(|x| &x.1));
        unsafe {
            let _ = self.swap.Present(0, DXGI_PRESENT(0));
        }
    }
}

fn paint(gfx: &Gfx, target: &ID2D1Bitmap1, want: &Want, behind: Behind, photo: Option<&ID2D1Bitmap1>) {
    let (w, h) = ((want.rect.right - want.rect.left) as f32, (want.rect.bottom - want.rect.top) as f32);
    unsafe {
        let d = &gfx.d2d;
        d.SetTarget(target);
        d.BeginDraw();
        d.Clear(Some(&D2D1_COLOR_F::default()));
        if let Ok(brush) = d.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None) {
            let p = Pen::new(gfx, &brush, want, w, h);
            p.back(want, behind, photo);
            p.content(want);
        }
        if let Err(e) = d.EndDraw(None, None) {
            log::warn!("widgets: {} não desenhou ({e})", want.item.name());
        }
        d.SetTarget(None);
    }
}

impl Drop for Card {
    fn drop(&mut self) {
        BYTES.fetch_sub(self.bytes, std::sync::atomic::Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
    Right,
}

struct Pen<'a> {
    gfx: &'a Gfx,
    brush: &'a ID2D1SolidColorBrush,
    k: f32,
    /// Tamanho em DIP do cartão.
    w: f32,
    h: f32,
    /// Cor do texto; a de destaque já escolhida para dar leitura neste estilo.
    ink: [f32; 3],
    hot: [f32; 3],
    shadow: bool,
}

fn rc(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

fn color(c: [f32; 3], a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a }
}

fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

impl<'a> Pen<'a> {
    fn new(gfx: &'a Gfx, brush: &'a ID2D1SolidColorBrush, w: &Want, pw: f32, ph: f32) -> Self {
        let on_color = w.style == Style::Color;
        let dark = on_color && luma(w.accent) > 0.62;
        let ink = if dark { [0.07, 0.08, 0.10] } else { [1.0; 3] };
        // Sobre o papel de parede a cor de destaque é clareada até dar leitura; sem cartão atrás
        // (estilo limpo), só o branco se lê em qualquer foto.
        let hot = if on_color || w.style == Style::Clean { ink } else { mix(w.accent, [1.0; 3], ((0.62 - luma(w.accent)) * 1.1).clamp(0.0, 0.7)) };
        Self { gfx, brush, k: w.k, w: pw / w.k, h: ph / w.k, ink, hot, shadow: w.style == Style::Clean }
    }

    fn px(&self, r: D2D_RECT_F) -> D2D_RECT_F {
        D2D_RECT_F { left: r.left * self.k, top: r.top * self.k, right: r.right * self.k, bottom: r.bottom * self.k }
    }

    fn fill(&self, r: D2D_RECT_F, radius: f32, c: [f32; 3], a: f32) {
        unsafe {
            if self.shadow {
                let o = self.k;
                self.brush.SetColor(&color([0.0; 3], 0.28 * a));
                let q = self.px(r);
                let q = D2D_RECT_F { left: q.left + o, top: q.top + o, right: q.right + o, bottom: q.bottom + o };
                self.gfx.d2d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: q, radiusX: radius * self.k, radiusY: radius * self.k }, self.brush);
            }
            self.brush.SetColor(&color(c, a));
            self.gfx.d2d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: self.px(r), radiusX: radius * self.k, radiusY: radius * self.k }, self.brush);
        }
    }

    fn layout(&self, t: &str, font: windows_core::PCWSTR, size: f32, weight: i32, r: &D2D_RECT_F, align: Align) -> Option<IDWriteTextLayout> {
        let wide: Vec<u16> = t.encode_utf16().collect();
        unsafe {
            let f = &self.gfx.dwrite;
            let make = |font| f.CreateTextFormat(font, None, DWRITE_FONT_WEIGHT(weight), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size * self.k, w!("pt-br"));
            let fmt = make(font).ok()?;
            let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = fmt.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let l = f.CreateTextLayout(&wide, &fmt, ((r.right - r.left) * self.k).max(1.0), ((r.bottom - r.top) * self.k).max(1.0)).ok()?;
            if let Ok(dots) = f.CreateEllipsisTrimmingSign(&fmt) {
                let _ = l.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots);
            }
            Some(l)
        }
    }

    fn put(&self, l: &IDWriteTextLayout, r: &D2D_RECT_F, c: [f32; 3], a: f32) {
        let at = |o: f32| Vector2 { x: r.left * self.k + o, y: r.top * self.k + o };
        unsafe {
            if self.shadow {
                for (o, sa) in [(1.6, 0.30), (0.7, 0.26)] {
                    self.brush.SetColor(&color([0.0; 3], sa * a));
                    self.gfx.d2d.DrawTextLayout(at(o * self.k), l, self.brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
            }
            self.brush.SetColor(&color(c, a));
            self.gfx.d2d.DrawTextLayout(at(0.0), l, self.brush, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }

    fn text(&self, t: &str, size: f32, weight: i32, r: D2D_RECT_F, align: Align, c: [f32; 3], a: f32) {
        // A variável do Windows 11; no 10, o DirectWrite cai na Segoe UI.
        let font = if self.gfx.variable { w!("Segoe UI Variable Display") } else { w!("Segoe UI") };
        if let Some(l) = self.layout(t, font, size, weight, &r, align) {
            self.put(&l, &r, c, a);
        }
    }

    fn glyph(&self, g: &str, size: f32, r: D2D_RECT_F, c: [f32; 3], a: f32) {
        if let Some(l) = self.layout(g, w!("Segoe MDL2 Assets"), size, 400, &r, Align::Center) {
            self.put(&l, &r, c, a);
        }
    }

    fn radius(&self, w: &Want) -> f32 {
        if w.style == Style::Hands { self.w / 2.0 } else { 22.0 }
    }

    /// O fundo do cartão no estilo escolhido.
    fn back(&self, w: &Want, behind: Behind, photo: Option<&ID2D1Bitmap1>) {
        let d = &self.gfx.d2d;
        let full = self.px(rc(0.0, 0.0, self.w, self.h));
        let rad = self.radius(w) * self.k;
        let shape = D2D1_ROUNDED_RECT { rect: full, radiusX: rad, radiusY: rad };
        let edge = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: 0.5, top: 0.5, right: full.right - 0.5, bottom: full.bottom - 0.5 }, radiusX: rad - 0.5, radiusY: rad - 0.5 };
        unsafe {
            if let Some(bmp) = photo {
                if let Ok(b) = d.CreateBitmapBrush(bmp, None, None) {
                    d.FillRoundedRectangle(&shape, &b);
                }
                match w.style {
                    Style::Color => {
                        let t = 3.0 * self.k;
                        let r = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: t / 2.0, top: t / 2.0, right: full.right - t / 2.0, bottom: full.bottom - t / 2.0 }, radiusX: rad - t / 2.0, radiusY: rad - t / 2.0 };
                        self.brush.SetColor(&color(w.accent, 1.0));
                        d.DrawRoundedRectangle(&r, self.brush, t, None);
                    }
                    Style::Clean => {}
                    _ => {
                        self.brush.SetColor(&color([1.0; 3], 0.22));
                        d.DrawRoundedRectangle(&edge, self.brush, 1.0, None);
                    }
                }
                return;
            }
            match w.style {
                Style::Clean => {}
                Style::Color => {
                    // Da cor de destaque para uma um pouco mais funda, na diagonal.
                    let deep = mix(w.accent, [w.accent[2] * 0.35, w.accent[0] * 0.20, w.accent[1] * 0.55], 0.45);
                    let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: color(mix(w.accent, [1.0; 3], 0.10), 0.96) }, D2D1_GRADIENT_STOP { position: 1.0, color: color(deep, 0.96) }];
                    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { x: 0.0, y: 0.0 }, endPoint: Vector2 { x: full.right, y: full.bottom } };
                    let base: Result<ID2D1RenderTarget, _> = d.cast();
                    if let Ok(rt) = base {
                        if let Ok(g) = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).and_then(|s| rt.CreateLinearGradientBrush(&props, None, &s)) {
                            d.FillRoundedRectangle(&shape, &g);
                        }
                    }
                    self.brush.SetColor(&color([1.0; 3], 0.20));
                    d.DrawRoundedRectangle(&edge, self.brush, 1.0, None);
                }
                Style::Glass | Style::Hands => {
                    if let Some((img, at)) = behind {
                        self.frost(img, at, w, &shape);
                    }
                    self.brush.SetColor(&color([0.03, 0.035, 0.05], if behind.is_some() { 0.34 } else { 0.40 }));
                    d.FillRoundedRectangle(&shape, self.brush);
                    self.brush.SetColor(&color([1.0; 3], 0.17));
                    d.DrawRoundedRectangle(&edge, self.brush, 1.0, None);
                }
            }
        }
    }

    /// O pedaço do papel de parede atrás do cartão, desfocado.
    fn frost(&self, img: &ID2D1Bitmap1, at: (f32, f32), w: &Want, shape: &D2D1_ROUNDED_RECT) {
        let d = &self.gfx.d2d;
        unsafe {
            let Ok(blur) = d.CreateEffect(&CLSID_D2D1GaussianBlur) else { return };
            blur.SetInput(0, img, true);
            let sigma = (16.0 * self.k).min(40.0);
            let _ = blur.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &sigma.to_ne_bytes());
            let _ = blur.SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_BORDER_MODE_HARD.0 as u32).to_ne_bytes());
            let (Ok(out), Ok(factory)) = (blur.GetOutput(), d.GetFactory()) else { return };
            let Ok(geo) = factory.CreateRoundedRectangleGeometry(shape) else { return };
            let Ok(geo) = geo.cast::<ID2D1Geometry>() else { return };
            let params = D2D1_LAYER_PARAMETERS1 {
                contentBounds: shape.rect,
                geometricMask: std::mem::ManuallyDrop::new(Some(geo)),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                opacityBrush: std::mem::ManuallyDrop::new(None),
                layerOptions: D2D1_LAYER_OPTIONS1_NONE,
            };
            d.PushLayer(&params, None);
            let src = D2D_RECT_F { left: w.rect.left as f32 + at.0, top: w.rect.top as f32 + at.1, right: w.rect.right as f32 + at.0, bottom: w.rect.bottom as f32 + at.1 };
            d.DrawImage(&out, Some(&Vector2 { x: 0.0, y: 0.0 }), Some(&src), D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            d.PopLayer();
            drop(std::mem::ManuallyDrop::into_inner(params.geometricMask));
        }
    }

    fn bar(&self, x: f32, y: f32, w: f32, part: f32, c: [f32; 3]) {
        self.fill(rc(x, y, w, 6.0), 3.0, self.ink, 0.18);
        if part > 0.0 {
            self.fill(rc(x, y, (w * part.clamp(0.0, 1.0)).max(6.0), 6.0), 3.0, c, 0.95);
        }
    }

    fn content(&self, w: &Want) {
        let (cw, ch) = (self.w, self.h);
        let (ink, hot) = (self.ink, self.hot);
        use Align::*;
        match &w.content {
            Content::Clock(h, m) if w.style == Style::Hands => self.hands(*h, *m),
            Content::Clock(h, m) => {
                let size = if self.shadow { 94.0 } else { 78.0 };
                self.text(&format!("{h:02}:{m:02}"), size, 350, rc(0.0, -3.0, cw, ch), Center, ink, 0.97);
            }
            Content::Date(wd, day, month) => {
                self.text(&vitral_core::i18n::weekday(*wd), 15.0, 600, rc(8.0, 17.0, cw - 16.0, 22.0), Center, hot, 0.95);
                self.text(&day.to_string(), 78.0, 350, rc(0.0, 34.0, cw, 94.0), Center, ink, 0.97);
                self.text(&vitral_core::i18n::month((*month as usize + 11) % 12), 15.0, 400, rc(8.0, 126.0, cw - 16.0, 22.0), Center, ink, 0.72);
            }
            Content::Weather(n) => {
                self.text(&format!("{}°", n.temp), 50.0, 350, rc(18.0, 10.0, 130.0, 62.0), Left, ink, 0.97);
                self.sky(n.sky, cw - 84.0, 14.0);
                self.text(&n.desc, 15.0, 600, rc(18.0, 72.0, cw - 36.0, 20.0), Left, ink, 0.92);
                let mut sub = n.place.clone();
                if let Some((hi, lo)) = n.range {
                    let r = format!("↑ {hi}°  ↓ {lo}°");
                    sub = if sub.is_empty() { r } else { format!("{sub}  ·  {r}") };
                }
                self.text(&sub, 13.0, 400, rc(18.0, 92.0, cw - 36.0, 18.0), Left, ink, 0.66);
            }
            Content::World(v) => {
                for (i, (city, time)) in v.iter().take(4).enumerate() {
                    let y = 13.0 + 30.0 * i as f32;
                    self.text(city, 15.0, 400, rc(18.0, y, cw - 130.0, 30.0), Left, ink, 0.78);
                    self.text(time, 18.0, 600, rc(cw - 118.0, y, 100.0, 30.0), Right, ink, 0.96);
                }
            }
            Content::Reminder(what, when) => self.pair("\u{EA8F}", what, when),
            Content::Timer(end) => {
                self.tile("\u{E916}");
                self.text(&tr("Temporizador até"), 13.0, 400, rc(70.0, 15.0, cw - 84.0, 18.0), Left, ink, 0.66);
                self.text(end, 30.0, 400, rc(70.0, 31.0, cw - 84.0, 38.0), Left, ink, 0.97);
            }
            Content::Music(title, artist) => self.pair("\u{E8D6}", title, artist),
            Content::Tasks(n, list) => {
                self.text(&tr("Tarefas"), 15.0, 600, rc(18.0, 13.0, cw - 80.0, 22.0), Left, hot, 0.96);
                self.text(&n.to_string(), 15.0, 600, rc(cw - 78.0, 13.0, 60.0, 22.0), Right, ink, 0.66);
                for (i, t) in list.iter().take(4).enumerate() {
                    let y = 42.0 + 26.0 * i as f32;
                    self.ring(25.0, y + 13.0, 6.0, 1.4, ink, 0.55);
                    self.text(t, 14.5, 400, rc(42.0, y, cw - 58.0, 26.0), Left, ink, 0.90);
                }
            }
            Content::Batteries(v) => {
                let n = v.len().min(3);
                let top = (ch - 34.0 * n as f32) / 2.0;
                for (i, (name, pct, plug)) in v.iter().take(3).enumerate() {
                    let y = top + 34.0 * i as f32;
                    self.text(name, 13.5, 400, rc(18.0, y, cw - 100.0, 20.0), Left, ink, 0.84);
                    let t = if *plug { format!("⚡ {pct}%") } else { format!("{pct}%") };
                    self.text(&t, 13.5, 600, rc(cw - 98.0, y, 80.0, 20.0), Right, ink, 0.94);
                    self.bar(18.0, y + 22.0, cw - 36.0, *pct as f32 / 100.0, if *pct <= 20 && !plug { [1.0, 0.42, 0.36] } else { hot });
                }
            }
            Content::System(cpu, mem) => {
                for (i, (name, v)) in [("Processador", *cpu), ("Memória", *mem)].into_iter().enumerate() {
                    let y = 12.0 + 34.0 * i as f32;
                    self.text(&tr(name), 13.5, 400, rc(18.0, y, cw - 100.0, 20.0), Left, ink, 0.84);
                    self.text(&format!("{v}%"), 13.5, 600, rc(cw - 98.0, y, 80.0, 20.0), Right, ink, 0.94);
                    self.bar(18.0, y + 22.0, cw - 36.0, v as f32 / 100.0, if v >= 90 { [1.0, 0.42, 0.36] } else { hot });
                }
            }
            Content::Photo(_) => {}
            Content::Empty(i) => {
                let y = ch / 2.0 - 22.0;
                self.text(&tr(i.name()), 16.0, 600, rc(14.0, y, cw - 28.0, 24.0), Center, ink, 0.92);
                self.text(&tr("Aparece quando houver algo"), 12.5, 400, rc(10.0, y + 24.0, cw - 20.0, 18.0), Center, ink, 0.62);
            }
        }
    }

    /// Quadradinho com o ícone, à esquerda.
    fn tile(&self, g: &str) {
        let r = rc(16.0, (self.h - 42.0) / 2.0, 42.0, 42.0);
        if !self.shadow {
            self.fill(r, 12.0, self.hot, 0.20);
        }
        self.glyph(g, 19.0, r, self.hot, 0.98);
    }

    fn pair(&self, g: &str, top: &str, under: &str) {
        self.tile(g);
        let (x, w) = (70.0, self.w - 86.0);
        if under.is_empty() {
            self.text(top, 16.0, 600, rc(x, 0.0, w, self.h), Align::Left, self.ink, 0.96);
        } else {
            self.text(top, 16.0, 600, rc(x, 19.0, w, 24.0), Align::Left, self.ink, 0.96);
            self.text(under, 13.5, 400, rc(x, 42.0, w, 20.0), Align::Left, self.ink, 0.68);
        }
    }

    fn ring(&self, x: f32, y: f32, r: f32, t: f32, c: [f32; 3], a: f32) {
        unsafe {
            self.brush.SetColor(&color(c, a));
            let e = D2D1_ELLIPSE { point: Vector2 { x: x * self.k, y: y * self.k }, radiusX: r * self.k, radiusY: r * self.k };
            self.gfx.d2d.DrawEllipse(&e, self.brush, t * self.k, None);
        }
    }

    fn dot(&self, x: f32, y: f32, r: f32, c: [f32; 3], a: f32) {
        self.fill(rc(x - r, y - r, r * 2.0, r * 2.0), r, c, a);
    }

    fn hands(&self, h: u32, m: u32) {
        let c = self.w / 2.0;
        let d = &self.gfx.d2d;
        // Cada traço é uma barrinha em pé, girada em volta do centro.
        let stick = |deg: f32, from: f32, to: f32, t: f32, col: [f32; 3], a: f32| unsafe {
            d.SetTransform(&Matrix3x2::rotation_around(deg, Vector2 { x: c * self.k, y: c * self.k }));
            self.fill(rc(c - t / 2.0, c - to, t, to - from), t / 2.0, col, a);
            d.SetTransform(&Matrix3x2::identity());
        };
        for i in 0..12 {
            let main = i % 3 == 0;
            stick(i as f32 * 30.0, c - if main { 22.0 } else { 17.0 }, c - 11.0, if main { 3.0 } else { 2.0 }, self.ink, if main { 0.85 } else { 0.42 });
        }
        stick((h % 12) as f32 * 30.0 + m as f32 * 0.5, -8.0, 40.0, 6.0, self.ink, 0.97);
        stick(m as f32 * 6.0, -10.0, 60.0, 4.0, self.ink, 0.97);
        self.dot(c, c, 5.5, self.hot, 1.0);
    }

    /// O céu em formas simples, numa área de 66 × 56.
    fn sky(&self, s: Sky, x: f32, y: f32) {
        let sun = [1.0, 0.80, 0.32];
        let cloud = |dx: f32, dy: f32, a: f32| {
            let c = mix([1.0; 3], [0.80, 0.86, 0.96], 0.4);
            self.fill(rc(x + 8.0 + dx, y + 26.0 + dy, 46.0, 18.0), 9.0, c, a);
            self.dot(x + 24.0 + dx, y + 25.0 + dy, 11.0, c, a);
            self.dot(x + 39.0 + dx, y + 28.0 + dy, 8.5, c, a);
        };
        let drops = |c: [f32; 3], tall: f32| {
            for i in 0..3 {
                self.fill(rc(x + 18.0 + 12.0 * i as f32, y + 48.0 + (i % 2) as f32 * 3.0, 3.0, tall), 1.5, c, 0.95);
            }
        };
        match s {
            Sky::Sun => {
                self.dot(x + 33.0, y + 28.0, 22.0, sun, 0.22);
                self.dot(x + 33.0, y + 28.0, 15.0, sun, 1.0);
            }
            Sky::Moon => {
                let c = [0.86, 0.90, 1.0];
                self.dot(x + 33.0, y + 28.0, 22.0, c, 0.14);
                self.dot(x + 33.0, y + 28.0, 14.0, c, 0.95);
                self.dot(x + 29.0, y + 24.0, 3.0, [0.60, 0.66, 0.82], 0.55);
                self.dot(x + 38.0, y + 32.0, 2.2, [0.60, 0.66, 0.82], 0.55);
            }
            Sky::Partly => {
                self.dot(x + 45.0, y + 18.0, 12.0, sun, 1.0);
                cloud(0.0, 2.0, 1.0);
            }
            Sky::Cloud => cloud(0.0, 0.0, 1.0),
            Sky::Fog => {
                for (i, w) in [44.0, 52.0, 36.0].into_iter().enumerate() {
                    self.fill(rc(x + 33.0 - w / 2.0, y + 16.0 + 12.0 * i as f32, w, 4.5), 2.2, [0.90, 0.93, 0.97], 0.9);
                }
            }
            Sky::Rain => {
                cloud(0.0, -4.0, 1.0);
                drops([0.46, 0.72, 1.0], 9.0);
            }
            Sky::Snow => {
                cloud(0.0, -4.0, 1.0);
                drops([1.0; 3], 3.0);
            }
            Sky::Storm => {
                cloud(0.0, -4.0, 1.0);
                self.glyph("\u{E945}", 17.0, rc(x + 20.0, y + 38.0, 24.0, 24.0), sun, 1.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Direct3D11::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Graphics::Dxgi::IDXGISurface;

    fn canvas(gfx: &Gfx, w: u32, h: u32) -> (ID3D11Texture2D, ID2D1Bitmap1, D3D11_TEXTURE2D_DESC) {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            ..Default::default()
        };
        unsafe {
            let mut tex = None;
            gfx.device().CreateTexture2D(&desc, None, Some(&mut tex)).unwrap();
            let tex: ID3D11Texture2D = tex.unwrap();
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            let bmp = gfx.d2d.CreateBitmapFromDxgiSurface(&tex.cast::<IDXGISurface>().unwrap(), Some(&props)).unwrap();
            (tex, bmp, desc)
        }
    }

    /// Todos os widgets em todos os estilos, num BMP para olhar: VITRAL_CENAS=pasta
    /// `cargo test --release -p vitral-desktop -- --ignored cards_to_a_file`.
    #[test]
    #[ignore]
    fn cards_to_a_file() {
        let dir = std::path::PathBuf::from(std::env::var("VITRAL_CENAS").expect("VITRAL_CENAS"));
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let gfx = Gfx::new().unwrap();
        let (w, h) = (1960u32, 1130u32);
        let (_, back, _) = canvas(&gfx, w, h);
        let (tex, page, desc) = canvas(&gfx, w, h);
        let s = |v: &str| v.to_string();
        let sample = |i: Item| match i {
            Item::Clock => Content::Clock(10, 9),
            Item::Date => Content::Date(4, 28, 12),
            Item::Weather => Content::Weather(crate::WeatherNow { temp: 27, sky: Sky::Partly, desc: s("Parcialmente nublado"), place: s("Curitiba"), range: Some((29, 18)) }),
            Item::World => Content::World(vec![(s("Nova York"), s("08:09")), (s("Londres"), s("13:09")), (s("Tóquio"), s("22:09 +1"))]),
            Item::Reminder => Content::Reminder(s("Ligar para o contador sobre a nota fiscal"), s("amanhã 9:30")),
            Item::Tasks => Content::Tasks(6, vec![s("Revisar o orçamento"), s("Comprar tinta para a sala da frente"), s("Mandar as fotos"), s("Regar as plantas")]),
            Item::Timer => Content::Timer(s("10:34")),
            Item::Batteries => Content::Batteries(vec![(s("Notebook"), 82, true), (s("Fones"), 46, false), (s("Mouse"), 12, false)]),
            Item::System => Content::System(18, 93),
            Item::Music => Content::Music(s("Canção de exemplo"), s("Artista de exemplo")),
            Item::Photo => Content::Empty(Item::Photo),
        };
        unsafe {
            let d = &gfx.d2d;
            // Fundo de mentira: faixas de cor, para o desfoque aparecer.
            d.SetTarget(&back);
            d.BeginDraw();
            let brush = d.CreateSolidColorBrush(&color([0.1, 0.2, 0.35], 1.0), None).unwrap();
            d.Clear(Some(&color([0.12, 0.30, 0.45], 1.0)));
            for i in 0..60 {
                let t = i as f32 / 60.0;
                brush.SetColor(&color([0.25 + 0.6 * t, 0.45 - 0.2 * t, 0.75 - 0.4 * t], 1.0));
                d.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { x: (i * 173 % 1960) as f32, y: (i * 331 % 1130) as f32 }, radiusX: 70.0, radiusY: 46.0 }, &brush);
            }
            d.EndDraw(None, None).unwrap();
            let mut cards = Vec::new();
            for (col, style) in [Style::Glass, Style::Clean, Style::Color].into_iter().enumerate() {
                let (mut x, mut y, mut tall) = (20 + 650 * col as i32, 20, 0);
                for item in Item::ALL {
                    let style = if item == Item::Clock && col == 0 { Style::Hands } else { style };
                    let k = if item == Item::Date { 0.8 } else { 1.0 };
                    let (bw, bh) = crate::place::base(item, style, 3);
                    let (bw, bh) = ((bw * k) as i32, (bh * k) as i32);
                    if x + bw > 20 + 650 * col as i32 + 640 {
                        (x, y, tall) = (20 + 650 * col as i32, y + tall + 14, 0);
                    }
                    let want = Want { item, style, rect: RECT { left: x, top: y, right: x + bw, bottom: y + bh }, k, content: sample(item), accent: [0.23, 0.51, 0.96] };
                    let (_, bmp, _) = canvas(&gfx, bw as u32, bh as u32);
                    paint(&gfx, &bmp, &want, Some((&back, (0.0, 0.0))), None);
                    cards.push((bmp, want.rect));
                    x += bw + 14;
                    tall = tall.max(bh);
                }
            }
            d.SetTarget(&page);
            d.BeginDraw();
            d.DrawBitmap(&back, None, 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
            for (b, r) in &cards {
                let r = D2D_RECT_F { left: r.left as f32, top: r.top as f32, right: r.right as f32, bottom: r.bottom as f32 };
                d.DrawBitmap(b, Some(&r), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
            }
            d.EndDraw(None, None).unwrap();
            crate::scene::save_bmp(&gfx, &tex, &desc, &dir.join("widgets.bmp"));
        }
    }
}
