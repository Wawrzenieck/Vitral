//! Os desenhos por cima da foto: caneta, marca-texto, setas, formas, texto e números.
//!
//! O mesmo código desenha na tela e no arquivo salvo, então o que se vê é o que se salva.

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows_core::{Interface, w};
use windows_numerics::{Matrix3x2, Vector2};

use vitral_convert::photo::Image;

use super::edit::{Mark, Mat, Pt, Tool};

pub struct Pens {
    pub factory: ID2D1Factory1,
    pub dwrite: IDWriteFactory,
    round: ID2D1StrokeStyle,
}

pub fn to_d2d(m: &Mat) -> Matrix3x2 {
    Matrix3x2 { m11: m.a, m12: m.b, m21: m.c, m22: m.d, m31: m.e, m32: m.f }
}

fn v(p: Pt) -> Vector2 {
    Vector2 { x: p.0, y: p.1 }
}

impl Pens {
    pub fn new(factory: &ID2D1Factory1, dwrite: &IDWriteFactory) -> windows_core::Result<Self> {
        let p = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, dashStyle: D2D1_DASH_STYLE_SOLID, dashOffset: 0.0 };
        let base: ID2D1Factory = factory.cast()?;
        let round = unsafe { base.CreateStrokeStyle(&p, None)? };
        Ok(Self { factory: factory.clone(), dwrite: dwrite.clone(), round })
    }

    /// Texto do tamanho pedido (pixels do quadro).
    pub fn text(&self, text: &str, size: f32) -> windows_core::Result<IDWriteTextLayout> {
        unsafe {
            let f = self.dwrite.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size.max(1.0), w!(""))?;
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let wide: Vec<u16> = text.encode_utf16().collect();
            self.dwrite.CreateTextLayout(&wide, &f, 100_000.0, 100_000.0)
        }
    }

    /// Linha que passa por todos os pontos, arredondada.
    fn line(&self, pts: &[Pt]) -> windows_core::Result<ID2D1PathGeometry1> {
        unsafe {
            let g = self.factory.CreatePathGeometry()?;
            let s = g.Open()?;
            s.BeginFigure(v(pts[0]), D2D1_FIGURE_BEGIN_HOLLOW);
            if pts.len() < 3 {
                s.AddLine(v(*pts.last().unwrap_or(&pts[0])));
            } else {
                // Cada ponto puxa a curva; ela passa pelo meio entre um e outro.
                for w in pts[1..].windows(2) {
                    let mid = ((w[0].0 + w[1].0) / 2.0, (w[0].1 + w[1].1) / 2.0);
                    s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: v(w[0]), point2: v(mid) });
                }
                s.AddLine(v(pts[pts.len() - 1]));
            }
            s.EndFigure(D2D1_FIGURE_END_OPEN);
            s.Close()?;
            Ok(g)
        }
    }

    /// Desenha uma marca. A transformação do quadro para o alvo já está valendo.
    pub fn draw(&self, rt: &ID2D1RenderTarget, brush: &ID2D1SolidColorBrush, m: &Mark) -> windows_core::Result<()> {
        if m.pts.is_empty() || m.tool == Tool::Mosaic {
            return Ok(());
        }
        let ink = |c: [f32; 3], a: f32| unsafe { brush.SetColor(&D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a }) };
        let b = m.bounds();
        let rect = D2D_RECT_F { left: b.x, top: b.y, right: b.x + b.w, bottom: b.y + b.h };
        let last = m.pts[m.pts.len() - 1];
        ink(m.color, 1.0);
        unsafe {
            match m.tool {
                Tool::Pen => rt.DrawGeometry(&self.line(&m.pts)?, brush, m.size, &self.round),
                Tool::Marker => {
                    ink(m.color, 0.42);
                    rt.DrawGeometry(&self.line(&m.pts)?, brush, m.size * 3.0, &self.round);
                }
                Tool::Line => rt.DrawLine(v(m.pts[0]), v(last), brush, m.size, &self.round),
                Tool::Arrow => {
                    let (a, z) = (m.pts[0], last);
                    let len = (z.0 - a.0).hypot(z.1 - a.1).max(0.01);
                    let d = ((z.0 - a.0) / len, (z.1 - a.1) / len);
                    let head = (m.size * 4.5).min(len);
                    let base = (z.0 - d.0 * head, z.1 - d.1 * head);
                    let half = head * 0.46;
                    rt.DrawLine(v(a), v((z.0 - d.0 * head * 0.7, z.1 - d.1 * head * 0.7)), brush, m.size, &self.round);
                    let g = self.factory.CreatePathGeometry()?;
                    let s = g.Open()?;
                    s.BeginFigure(v(z), D2D1_FIGURE_BEGIN_FILLED);
                    s.AddLine(v((base.0 - d.1 * half, base.1 + d.0 * half)));
                    s.AddLine(v((base.0 + d.1 * half, base.1 - d.0 * half)));
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                    s.Close()?;
                    rt.FillGeometry(&g, brush, None);
                }
                Tool::Box if m.fill => rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: m.size, radiusY: m.size }, brush),
                Tool::Box => rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: m.size, radiusY: m.size }, brush, m.size, None),
                Tool::Oval => {
                    let e = D2D1_ELLIPSE { point: v(b.center()), radiusX: b.w / 2.0, radiusY: b.h / 2.0 };
                    if m.fill { rt.FillEllipse(&e, brush) } else { rt.DrawEllipse(&e, brush, m.size, None) }
                }
                Tool::Cover => rt.FillRectangle(&rect, brush),
                Tool::Text => {
                    let l = self.text(&m.text, m.size)?;
                    if m.fill {
                        // Fundo atrás das letras: sempre dá para ler.
                        let mut t = DWRITE_TEXT_METRICS::default();
                        l.GetMetrics(&mut t)?;
                        let p = m.size * 0.28;
                        let r = D2D_RECT_F { left: b.x - p, top: b.y - p * 0.5, right: b.x + t.width + p, bottom: b.y + t.height + p * 0.5 };
                        rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: p, radiusY: p }, brush);
                        ink(over(m.color), 1.0);
                    }
                    rt.DrawTextLayout(v(m.pts[0]), &l, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
                Tool::Number => {
                    let r = m.number_radius();
                    rt.FillEllipse(&D2D1_ELLIPSE { point: v(m.pts[0]), radiusX: r, radiusY: r }, brush);
                    ink(over(m.color), 1.0);
                    let l = self.text(&m.text, r * 1.15)?;
                    let mut t = DWRITE_TEXT_METRICS::default();
                    l.GetMetrics(&mut t)?;
                    rt.DrawTextLayout(v((m.pts[0].0 - t.width / 2.0, m.pts[0].1 - t.height / 2.0)), &l, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                }
                Tool::Mosaic => {}
            }
        }
        Ok(())
    }
}

/// Branco ou quase preto: o que se lê melhor em cima desta cor.
pub fn over(c: [f32; 3]) -> [f32; 3] {
    if 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2] > 0.6 { [0.07, 0.08, 0.1] } else { [1.0; 3] }
}

/// Lado dos pedaços ao gravar (uma foto enorme não cabe num alvo só).
const TILE: u32 = 2048;

/// Desenha as marcas na foto pronta (BGRA sem multiplicar). `m`: do quadro para ela. Só mexe nos
/// pixels que têm desenho.
pub fn burn(im: &mut Image, marks: &[Mark], m: &Mat) -> windows_core::Result<()> {
    if !marks.iter().any(|k| k.tool != Tool::Mosaic) {
        return Ok(());
    }
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let pens = Pens::new(&factory, &dwrite)?;
        let mut px = Vec::new();
        for ty in (0..im.h).step_by(TILE as usize) {
            for tx in (0..im.w).step_by(TILE as usize) {
                let (w, h) = (TILE.min(im.w - tx), TILE.min(im.h - ty));
                let bmp = wic.CreateBitmap(w, h, &GUID_WICPixelFormat32bppPBGRA, WICBitmapCacheOnLoad)?;
                let props = D2D1_RENDER_TARGET_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
                let base: ID2D1Factory = factory.cast()?;
                let rt = base.CreateWicBitmapRenderTarget(&bmp, &props)?;
                let brush = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 1.0 }, None)?;
                rt.BeginDraw();
                rt.Clear(None);
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                rt.SetTransform(&to_d2d(&m.then(&Mat::moved(-(tx as f32), -(ty as f32)))));
                for k in marks {
                    pens.draw(&rt, &brush, k)?;
                }
                rt.EndDraw(None, None)?;
                drop((brush, rt));
                px.resize(w as usize * h as usize * 4, 0);
                bmp.CopyPixels(std::ptr::null(), w * 4, &mut px)?;
                for (y, row) in px.chunks_exact(w as usize * 4).enumerate() {
                    let at = ((ty as usize + y) * im.w as usize + tx as usize) * 4;
                    for (s, d) in row.chunks_exact(4).zip(im.bgra[at..at + w as usize * 4].chunks_exact_mut(4)) {
                        if s[3] == 0 {
                            continue;
                        }
                        // O desenho por cima, contando com a transparência dos dois.
                        let (sa, da) = (s[3] as u32, d[3] as u32);
                        let rest = da * (255 - sa) / 255;
                        let a = sa + rest;
                        for c in 0..3 {
                            d[c] = ((s[c] as u32 * 255 + d[c] as u32 * rest + a / 2) / a).min(255) as u8;
                        }
                        d[3] = a as u8;
                    }
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark(tool: Tool, pts: &[Pt]) -> Mark {
        Mark { tool, pts: pts.to_vec(), color: [1.0, 0.0, 0.0], size: 6.0, fill: false, text: "7".into() }
    }

    fn com() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
    }

    #[test]
    fn every_tool_leaves_ink_only_where_it_should() {
        com();
        for t in [Tool::Pen, Tool::Marker, Tool::Line, Tool::Arrow, Tool::Box, Tool::Oval, Tool::Text, Tool::Number, Tool::Cover] {
            let mut im = Image { w: 200, h: 120, bgra: [40, 50, 60, 255].repeat(200 * 120) };
            burn(&mut im, &[mark(t, &[(40.0, 40.0), (100.0, 80.0)])], &Mat::ID).unwrap();
            let changed = im.bgra.chunks_exact(4).filter(|p| *p != [40, 50, 60, 255]).count();
            // Uma letra de 6 pixels é mesmo pequena.
            let least = if t == Tool::Text { 5 } else { 20 };
            assert!(changed > least, "{t:?} {changed}");
            assert!(im.bgra.chunks_exact(4).all(|p| p[3] == 255), "{t:?}");
            // Longe do desenho nada muda.
            assert_eq!(im.bgra[(115 * 200 + 190) * 4..][..4], [40, 50, 60, 255], "{t:?}");
        }
    }

    #[test]
    fn covering_works_across_pieces_and_on_see_through() {
        com();
        let w = TILE + 60;
        let mut im = Image { w, h: 40, bgra: vec![0; w as usize * 40 * 4] };
        burn(&mut im, &[mark(Tool::Cover, &[(TILE as f32 - 20.0, 10.0), (TILE as f32 + 20.0, 30.0)])], &Mat::ID).unwrap();
        let at = |x: u32| im.bgra[((20 * w + x) * 4) as usize..][..4].to_vec();
        assert_eq!((at(TILE - 10), at(TILE + 10), at(TILE + 40)), (vec![0, 0, 255, 255], vec![0, 0, 255, 255], vec![0, 0, 0, 0]));
    }

    #[test]
    fn letters_stay_readable() {
        assert_eq!(over([1.0, 0.9, 0.2]), [0.07, 0.08, 0.1]);
        assert_eq!(over([0.1, 0.1, 0.8]), [1.0; 3]);
    }
}
