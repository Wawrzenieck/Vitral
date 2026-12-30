//! A foto na tela: posição, luz e cor calculadas pela placa de vídeo, sem mexer na foto.

use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows_core::Interface;
use windows_numerics::{Matrix3x2, Vector2};

use vitral_convert::photo::Image;
use vitral_render::Gpu;

use super::edit::{Mark, Mat, Rc, Tone, Tool};
use super::marks::{Pens, to_d2d};
use crate::draw::Ctx;

#[derive(Clone)]
pub struct Bmp {
    pub b: ID2D1Bitmap1,
    pub w: f32,
    pub h: f32,
}

pub fn upload(gpu: &Gpu, im: &Image) -> Option<Bmp> {
    crate::apps::bitmap_from_bgra_raw(gpu, im.w, im.h, &im.bgra).map(|b| Bmp { b, w: im.w as f32, h: im.h as f32 })
}

/// Os efeitos de luz e cor de uma imagem, na ordem em que são gravados no arquivo.
struct Chain {
    table: ID2D1Effect,
    matrix: ID2D1Effect,
    sharp: ID2D1Effect,
    tone: Option<Tone>,
}

fn floats(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|f| f.to_ne_bytes()).collect()
}

fn put(e: &ID2D1Effect, prop: i32, kind: D2D1_PROPERTY_TYPE, data: &[u8]) -> windows_core::Result<()> {
    unsafe { e.SetValue(prop as u32, kind, data) }
}

impl Chain {
    fn new(d2d: &ID2D1DeviceContext) -> windows_core::Result<Self> {
        unsafe {
            let c = Self { table: d2d.CreateEffect(&CLSID_D2D1TableTransfer)?, matrix: d2d.CreateEffect(&CLSID_D2D1ColorMatrix)?, sharp: d2d.CreateEffect(&CLSID_D2D1ConvolveMatrix)?, tone: None };
            put(&c.table, D2D1_TABLETRANSFER_PROP_ALPHA_DISABLE.0, D2D1_PROPERTY_TYPE_BOOL, &1u32.to_ne_bytes())?;
            c.matrix.SetInput(0, &c.table.GetOutput()?, true);
            put(&c.matrix, D2D1_COLORMATRIX_PROP_CLAMP_OUTPUT.0, D2D1_PROPERTY_TYPE_BOOL, &1u32.to_ne_bytes())?;
            c.sharp.SetInput(0, &c.matrix.GetOutput()?, true);
            put(&c.sharp, D2D1_CONVOLVEMATRIX_PROP_PRESERVE_ALPHA.0, D2D1_PROPERTY_TYPE_BOOL, &1u32.to_ne_bytes())?;
            put(&c.sharp, D2D1_CONVOLVEMATRIX_PROP_BORDER_MODE.0, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_BORDER_MODE_HARD.0 as u32).to_ne_bytes())?;
            put(&c.sharp, D2D1_CONVOLVEMATRIX_PROP_CLAMP_OUTPUT.0, D2D1_PROPERTY_TYPE_BOOL, &1u32.to_ne_bytes())?;
            Ok(c)
        }
    }

    fn set(&mut self, t: &Tone) -> windows_core::Result<()> {
        if self.tone == Some(*t) {
            return Ok(());
        }
        let c = t.curves();
        for (i, p) in [D2D1_TABLETRANSFER_PROP_RED_TABLE, D2D1_TABLETRANSFER_PROP_GREEN_TABLE, D2D1_TABLETRANSFER_PROP_BLUE_TABLE].iter().enumerate() {
            put(&self.table, p.0, D2D1_PROPERTY_TYPE_BLOB, &floats(&c[i]))?;
        }
        // Aqui cada linha é a cor que entra.
        let m = t.matrix();
        let mut v = [0f32; 20];
        for i in 0..3 {
            for o in 0..3 {
                v[i * 4 + o] = m[o][i];
            }
        }
        v[15] = 1.0;
        put(&self.matrix, D2D1_COLORMATRIX_PROP_COLOR_MATRIX.0, D2D1_PROPERTY_TYPE_MATRIX_5X4, &floats(&v))?;
        let k = t.sharp_gain();
        let kernel = [1.0, 2.0, 1.0, 2.0, 4.0, 2.0, 1.0, 2.0, 1.0f32].map(|b| -k * b / 16.0);
        let kernel: [f32; 9] = std::array::from_fn(|i| if i == 4 { 1.0 + k + kernel[4] } else { kernel[i] });
        put(&self.sharp, D2D1_CONVOLVEMATRIX_PROP_KERNEL_MATRIX.0, D2D1_PROPERTY_TYPE_BLOB, &floats(&kernel))?;
        self.tone = Some(*t);
        Ok(())
    }

    fn output(&mut self, b: &Bmp, t: &Tone) -> windows_core::Result<ID2D1Image> {
        self.set(t)?;
        unsafe {
            self.table.SetInput(0, &b.b, true);
            if t.sharp > 0.0 { self.sharp.GetOutput() } else { self.matrix.GetOutput() }
        }
    }
}

pub struct Painter {
    pub pens: Pens,
    /// Uma para a foto reduzida e outra para o pedaço ampliado, de cada lado da comparação.
    chains: [Option<Chain>; 4],
    checker: Option<ID2D1BitmapBrush1>,
    vignette: Option<(f32, ID2D1RadialGradientBrush)>,
    shrink: Option<(ID2D1Effect, ID2D1Effect)>,
}

/// O que desenhar de uma foto.
pub struct Shot<'a> {
    pub proxy: &'a Bmp,
    pub patch: Option<(Rc, &'a Bmp)>,
    /// Tamanho da foto.
    pub size: (f32, f32),
    /// Da foto para o quadro e do quadro para a tela.
    pub to_frame: Mat,
    pub to_screen: Mat,
    /// O que aparece, em pixels do quadro.
    pub view: Rc,
    /// Onde a vinheta e o fundo quadriculado valem (o corte).
    pub inner: Rc,
    pub tone: Tone,
    pub marks: &'a [Mark],
    pub alpha: bool,
    /// Pixels quadrados e nítidos (zoom grande).
    pub crisp: bool,
    pub opacity: f32,
    pub canvas: D2D_RECT_F,
    pub side: usize,
}

pub fn on_screen(m: &Mat, r: &Rc) -> D2D_RECT_F {
    let (a, b) = (m.at((r.x, r.y)), m.at((r.x + r.w, r.y + r.h)));
    D2D_RECT_F { left: a.0, top: a.1, right: b.0, bottom: b.1 }
}

pub fn overlap(a: &D2D_RECT_F, b: &D2D_RECT_F) -> Option<D2D_RECT_F> {
    let r = D2D_RECT_F { left: a.left.max(b.left), top: a.top.max(b.top), right: a.right.min(b.right), bottom: a.bottom.min(b.bottom) };
    (r.right > r.left && r.bottom > r.top).then_some(r)
}

impl Painter {
    pub fn new(gpu: &Gpu) -> windows_core::Result<Self> {
        Ok(Self { pens: Pens::new(&gpu.d2d_factory, &gpu.dwrite)?, chains: [None, None, None, None], checker: None, vignette: None, shrink: None })
    }

    pub fn shot(&mut self, c: &Ctx, s: &Shot) -> windows_core::Result<()> {
        let d = c.d2d;
        let seen = on_screen(&s.to_screen, &s.view);
        let Some(clip) = overlap(&seen, &s.canvas) else { return Ok(()) };
        unsafe {
            d.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let r = self.inside(c, s, &clip);
        unsafe {
            d.SetTransform(&Matrix3x2::identity());
            d.PopAxisAlignedClip();
        }
        r?;
        // Os desenhos vêm depois: o Windows não deixa copiar o que já está na tela com um recorte
        // valendo, e é assim que se faz o quadriculado.
        for m in s.marks.iter().filter(|m| m.tool == Tool::Mosaic) {
            self.mosaic(d, m, &s.to_screen, &clip)?;
        }
        if s.marks.iter().any(|m| m.tool != Tool::Mosaic) {
            unsafe {
                d.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                d.SetTransform(&to_d2d(&s.to_screen));
            }
            let r = d.cast().and_then(|rt: ID2D1RenderTarget| s.marks.iter().try_for_each(|m| self.pens.draw(&rt, c.brush, m)));
            unsafe {
                d.SetTransform(&Matrix3x2::identity());
                d.PopAxisAlignedClip();
            }
            r?;
        }
        Ok(())
    }

    fn inside(&mut self, c: &Ctx, s: &Shot, clip: &D2D_RECT_F) -> windows_core::Result<()> {
        let d = c.d2d;
        unsafe {
            if s.alpha {
                let b = self.checker(d)?;
                b.SetOpacity(s.opacity);
                d.FillRectangle(clip, &b);
            }
            let whole = s.to_frame.then(&s.to_screen);
            let recolor = s.tone.recolors() || s.tone.sharp > 0.0;
            let mode = if s.crisp { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
            let all = Rc { x: 0.0, y: 0.0, w: s.size.0, h: s.size.1 };
            // Com transparência, o pedaço nítido por cima somaria com a foto de baixo.
            let covered = s.patch.as_ref().is_some_and(|(a, _)| holds(a, &whole, clip, s.size));
            let parts = [Some((all, s.proxy)).filter(|_| !covered), s.patch.as_ref().map(|(a, b)| (*a, *b)).filter(|_| covered || !s.alpha)];
            for (i, part) in parts.iter().enumerate() {
                let Some((area, b)) = part else { continue };
                let m = Mat { a: area.w / b.w, b: 0.0, c: 0.0, d: area.h / b.h, e: area.x, f: area.y }.then(&whole);
                d.SetTransform(&to_d2d(&m));
                if recolor {
                    let k = s.side * 2 + i;
                    if self.chains[k].is_none() {
                        self.chains[k] = Some(Chain::new(d)?);
                    }
                    let Some(chain) = &mut self.chains[k] else { continue };
                    let out = chain.output(b, &s.tone)?;
                    if s.opacity < 1.0 {
                        d.PushLayer(&layer(s.opacity), None);
                    }
                    d.DrawImage(&out, None, None, mode, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                    if s.opacity < 1.0 {
                        d.PopLayer();
                    }
                } else {
                    d.DrawBitmap(&b.b, None, s.opacity, mode, None, None);
                }
            }
            d.SetTransform(&Matrix3x2::identity());
            if s.tone.vignette > 0.0 {
                let r = on_screen(&s.to_screen, &s.inner);
                let b = self.vignette(d, &s.tone)?;
                b.SetCenter(Vector2 { x: (r.left + r.right) / 2.0, y: (r.top + r.bottom) / 2.0 });
                b.SetRadiusX((r.right - r.left) / 2.0 * std::f32::consts::SQRT_2);
                b.SetRadiusY((r.bottom - r.top) / 2.0 * std::f32::consts::SQRT_2);
                b.SetOpacity(s.opacity);
                if let Some(r) = overlap(&r, clip) {
                    d.FillRectangle(&r, &b);
                }
            }
        }
        Ok(())
    }

    /// Quadradinhos por cima do que já foi desenhado, alinhados com os do arquivo salvo.
    fn mosaic(&mut self, d: &ID2D1DeviceContext, m: &Mark, to: &Mat, clip: &D2D_RECT_F) -> windows_core::Result<()> {
        let r = on_screen(to, &m.bounds());
        let cell = (m.cell() * to.a).max(2.0);
        let Some(seen) = overlap(&r, clip) else { return Ok(()) };
        // Começa sempre no começo de um quadradinho.
        let start = |edge: f32, from: f32| edge + ((from - edge) / cell).floor() * cell;
        let (x, y) = (start(r.left, seen.left).max(0.0), start(r.top, seen.top).max(0.0));
        let src = D2D_RECT_U { left: x as u32, top: y as u32, right: seen.right.ceil() as u32, bottom: seen.bottom.ceil() as u32 };
        if src.right <= src.left + 1 || src.bottom <= src.top + 1 {
            return Ok(());
        }
        let size = D2D_SIZE_U { width: src.right - src.left, height: src.bottom - src.top };
        let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        unsafe {
            let copy = d.CreateBitmap(size, None, 0, &props)?;
            let rt: ID2D1RenderTarget = d.cast()?;
            copy.CopyFromRenderTarget(None, &rt, Some(&src))?;
            if self.shrink.is_none() {
                let (a, b) = (d.CreateEffect(&CLSID_D2D1Scale)?, d.CreateEffect(&CLSID_D2D1Scale)?);
                put(&a, D2D1_SCALE_PROP_INTERPOLATION_MODE.0, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_SCALE_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC.0 as u32).to_ne_bytes())?;
                put(&a, D2D1_SCALE_PROP_BORDER_MODE.0, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_BORDER_MODE_HARD.0 as u32).to_ne_bytes())?;
                put(&b, D2D1_SCALE_PROP_INTERPOLATION_MODE.0, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_SCALE_INTERPOLATION_MODE_NEAREST_NEIGHBOR.0 as u32).to_ne_bytes())?;
                put(&b, D2D1_SCALE_PROP_BORDER_MODE.0, D2D1_PROPERTY_TYPE_ENUM, &(D2D1_BORDER_MODE_HARD.0 as u32).to_ne_bytes())?;
                self.shrink = Some((a, b));
            }
            let Some((a, b)) = &self.shrink else { return Ok(()) };
            put(a, D2D1_SCALE_PROP_SCALE.0, D2D1_PROPERTY_TYPE_VECTOR2, &floats(&[1.0 / cell; 2]))?;
            put(b, D2D1_SCALE_PROP_SCALE.0, D2D1_PROPERTY_TYPE_VECTOR2, &floats(&[cell; 2]))?;
            a.SetInput(0, &copy, true);
            b.SetInput(0, &a.GetOutput()?, true);
            d.PushAxisAlignedClip(&seen, D2D1_ANTIALIAS_MODE_ALIASED);
            d.DrawImage(&b.GetOutput()?, Some(&Vector2 { x: src.left as f32, y: src.top as f32 }), None, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
            d.PopAxisAlignedClip();
        }
        Ok(())
    }

    fn vignette(&mut self, d: &ID2D1DeviceContext, t: &Tone) -> windows_core::Result<ID2D1RadialGradientBrush> {
        if let Some((v, b)) = &self.vignette {
            if *v == t.vignette {
                return Ok(b.clone());
            }
        }
        let stops: Vec<D2D1_GRADIENT_STOP> = (0..=14)
            .map(|i| {
                let p = 0.3 + 0.7 * i as f32 / 14.0;
                D2D1_GRADIENT_STOP { position: p, color: D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: t.shade(p) } }
            })
            .collect();
        unsafe {
            let rt: ID2D1RenderTarget = d.cast()?;
            let g = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let b = rt.CreateRadialGradientBrush(&D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { radiusX: 1.0, radiusY: 1.0, ..Default::default() }, None, &g)?;
            self.vignette = Some((t.vignette, b.clone()));
            Ok(b)
        }
    }

    /// Fundo quadriculado atrás do que é transparente.
    fn checker(&mut self, d: &ID2D1DeviceContext) -> windows_core::Result<ID2D1BitmapBrush1> {
        if let Some(b) = &self.checker {
            return Ok(b.clone());
        }
        let px: Vec<u8> = (0..24 * 24).flat_map(|i| if (i % 24 < 12) == (i / 24 < 12) { [214u8, 214, 214, 255] } else { [242, 242, 242, 255] }).collect();
        let props = D2D1_BITMAP_PROPERTIES1 { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        unsafe {
            let b = d.CreateBitmap(D2D_SIZE_U { width: 24, height: 24 }, Some(px.as_ptr() as *const _), 24 * 4, &props)?;
            let p = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_WRAP, extendModeY: D2D1_EXTEND_MODE_WRAP, interpolationMode: D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR };
            let b = d.CreateBitmapBrush(&b, Some(&p), None)?;
            self.checker = Some(b.clone());
            Ok(b)
        }
    }
}

fn layer(a: f32) -> D2D1_LAYER_PARAMETERS1 {
    D2D1_LAYER_PARAMETERS1 { contentBounds: D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 }, maskTransform: Matrix3x2::identity(), opacity: a, ..Default::default() }
}

/// O pedaço ampliado cobre tudo o que aparece da foto?
fn holds(a: &Rc, to_screen: &Mat, clip: &D2D_RECT_F, size: (f32, f32)) -> bool {
    let n = seen_area(to_screen, clip, size);
    a.x <= n.x + 0.5 && a.y <= n.y + 0.5 && a.x + a.w >= n.x + n.w - 0.5 && a.y + a.h >= n.y + n.h - 0.5
}

/// A parte da foto (pixels dela) que aparece neste retângulo da tela.
pub fn seen_area(to_screen: &Mat, r: &D2D_RECT_F, size: (f32, f32)) -> Rc {
    let b = to_screen.back();
    let p = [b.at((r.left, r.top)), b.at((r.right, r.top)), b.at((r.left, r.bottom)), b.at((r.right, r.bottom))];
    let min = |f: fn(&(f32, f32)) -> f32| p.iter().map(f).fold(f32::MAX, f32::min);
    let max = |f: fn(&(f32, f32)) -> f32| p.iter().map(f).fold(f32::MIN, f32::max);
    let (x0, y0) = (min(|p| p.0).clamp(0.0, size.0), min(|p| p.1).clamp(0.0, size.1));
    let (x1, y1) = (max(|p| p.0).clamp(0.0, size.0), max(|p| p.1).clamp(0.0, size.1));
    Rc { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}

#[cfg(test)]
mod tests {
    use super::super::edit::{Edit, Filter, mosaic, paint_tone};
    use super::*;

    #[test]
    fn finds_the_part_on_screen() {
        // Foto de 1000 × 800 no dobro do tamanho, com o ponto (200, 100) no canto da tela.
        let m = Mat::moved(-200.0, -100.0).then(&Mat::scaled(2.0));
        let r = D2D_RECT_F { left: 0.0, top: 0.0, right: 400.0, bottom: 300.0 };
        assert_eq!(seen_area(&m, &r, (1000.0, 800.0)), Rc { x: 200.0, y: 100.0, w: 200.0, h: 150.0 });
        assert!(holds(&Rc { x: 190.0, y: 90.0, w: 220.0, h: 170.0 }, &m, &r, (1000.0, 800.0)));
        assert!(!holds(&Rc { x: 210.0, y: 90.0, w: 220.0, h: 170.0 }, &m, &r, (1000.0, 800.0)));
        // Girada: o pedaço certo da foto deitada.
        let mut e = Edit::default();
        e.turn_right(1000.0, 800.0);
        let a = seen_area(&e.matrix(1000.0, 800.0), &D2D_RECT_F { left: 0.0, top: 0.0, right: 100.0, bottom: 50.0 }, (1000.0, 800.0));
        assert_eq!(a, Rc { x: 0.0, y: 700.0, w: 50.0, h: 100.0 });
    }

    /// O que a placa de vídeo mostra é o que vai para o arquivo.
    #[test]
    fn the_screen_and_the_file_agree() {
        use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let Ok(gpu) = Gpu::for_monitor(unsafe { MonitorFromPoint(Default::default(), MONITOR_DEFAULTTOPRIMARY) }) else { return };
        let (w, h) = (64u32, 48u32);
        let photo = Image { w, h, bgra: (0..w * h).flat_map(|i| [(i % w * 4) as u8, (i / w * 5) as u8, ((i % w + i / w) * 2) as u8, 255]).collect() };
        let bmp = upload(&gpu, &photo).unwrap();
        let mut painter = Painter::new(&gpu).unwrap();
        let d = &gpu.d2d;
        let format = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
        let size = D2D_SIZE_U { width: w, height: h };
        let make = |o| unsafe { d.CreateBitmap(size, None, 0, &D2D1_BITMAP_PROPERTIES1 { pixelFormat: format, dpiX: 96.0, dpiY: 96.0, bitmapOptions: o, ..Default::default() }).unwrap() };
        let (target, read) = (make(D2D1_BITMAP_OPTIONS_TARGET), make(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW));
        let brush = unsafe { d.CreateSolidColorBrush(&D2D1_COLOR_F::default(), None).unwrap() };
        let fonts = crate::text::Fonts::new(&gpu.dwrite, 1.0).unwrap();
        let area = Rc { x: 0.0, y: 0.0, w: w as f32, h: h as f32 };
        let mark = |tool, a: (f32, f32), b: (f32, f32)| Mark { tool, pts: vec![a, b], color: [0.2, 0.9, 0.4], size: 2.0, fill: false, text: String::new() };
        let marks = [mark(Tool::Mosaic, (6.0, 6.0), (24.0, 24.0)), mark(Tool::Cover, (30.0, 20.0), (50.0, 40.0)), mark(Tool::Line, (4.0, 30.0), (24.0, 44.0))];
        for tone in [
            Tone::default(),
            Tone { light: 0.4, contrast: 0.5, shadows: 0.3, warmth: -0.4, saturation: 0.6, ..Default::default() },
            Tone { sharp: 0.8, vignette: 0.7, filter: Filter::Vivid, ..Default::default() },
            Tone { filter: Filter::Sepia, blacks: 0.4, whites: -0.3, ..Default::default() },
        ] {
            unsafe {
                d.SetTarget(&target);
                d.BeginDraw();
                d.Clear(None);
                let c = Ctx { d2d: d, brush: &brush, fonts: &fonts, scale: 1.0, alpha: 1.0 };
                let s = Shot { proxy: &bmp, patch: None, size: (w as f32, h as f32), to_frame: Mat::ID, to_screen: Mat::ID, view: area, inner: area, tone, marks: &marks, alpha: false, crisp: true, opacity: 1.0, canvas: on_screen(&Mat::ID, &area), side: 0 };
                painter.shot(&c, &s).unwrap();
                d.EndDraw(None, None).unwrap();
                d.SetTarget(None);
                read.CopyFromBitmap(None, &target, None).unwrap();
                let map = read.Map(D2D1_MAP_OPTIONS_READ).unwrap();
                let mut want = Image { w, h, bgra: photo.bgra.clone() };
                paint_tone(&mut want, &tone);
                mosaic(&mut want, marks[0].bounds(), marks[0].cell());
                super::super::marks::burn(&mut want, &marks, &Mat::ID).unwrap();
                let (mut worst, mut at) = (0, (0, 0));
                for y in 1..h - 1 {
                    let row = std::slice::from_raw_parts(map.bits.add((y * map.pitch) as usize), w as usize * 4);
                    for x in 1..w - 1 {
                        // A placa suaviza a beira dos traços do jeito dela: neles vale o meio.
                        if (3..26).contains(&x) && (28..46).contains(&y) && (x, y) != (14, 37) {
                            continue;
                        }
                        for k in 0..3 {
                            let (a, b) = (row[(x * 4 + k) as usize], want.bgra[((y * w + x) * 4 + k) as usize]);
                            if a.abs_diff(b) > worst {
                                (worst, at) = (a.abs_diff(b), (x, y));
                            }
                        }
                    }
                }
                let _ = read.Unmap();
                assert!(worst <= 5, "{tone:?}: diferença de {worst} em {at:?}");
            }
        }
    }
}
