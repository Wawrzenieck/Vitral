//! Tela do instalador: fundo de luzes coloridas em movimento, Vidro Líquido por cima
//! (os mesmos shaders do Vitral) e pequenas animações (entrada em cascata, botões com
//! mola, chaves deslizantes, barra de progresso líquida e o "certo" no fim).

use std::path::{Path, PathBuf};
use std::time::Instant;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGISurface;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTOPRIMARY, MonitorFromPoint};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, ReleaseCapture, SetCapture, VK_ESCAPE, VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB};
use windows::Win32::UI::Shell::{FOS_FORCEFILESYSTEM, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName, SHCreateMemStream, SIGDN_FILESYSPATH};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_core::{HSTRING, PCWSTR, w};
use windows_numerics::{Matrix3x2, Vector2};

use vitral_core::i18n::tr;
use vitral_glass::capture::{MirrorMapping, Rotation};
use vitral_glass::{GlassParams, GlassRenderer, Quality, ShapeRect};
use vitral_render::{Gpu, Surface};
use vitral_ui::spring::Spring;

use crate::install::{self, Failure, Options, Problem, Step};

/// Tamanho do cartão (DIP) e margem para a sombra.
const CW: f32 = 640.0;
const CH: f32 = 508.0;
const M: f32 = 34.0;
const RADIUS: f32 = 28.0;

const WM_APP_STEP: u32 = WM_APP + 10;
const WM_APP_FINISHED: u32 = WM_APP + 11;
/// A janela de escolher pasta fechou (LPARAM: `Box<Option<PathBuf>>`).
const WM_APP_PICKED: u32 = WM_APP + 12;

const ICON_PNG: &[u8] = include_bytes!("../../../packaging/icone/vitral-512.png");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Install,
    Update,
    Uninstall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Welcome,
    /// "Configuração avançada": a pasta de instalação.
    Custom,
    Working,
    Done,
    Failed(Failure),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hit {
    Close,
    Primary,
    Secondary,
    Toggle(usize),
    /// "Configuração avançada" na primeira página.
    Advanced,
    Back,
    /// "Alterar…" e "Usar a pasta padrão".
    Pick,
    Standard,
}

/// Lugar de cada coisa na tela (DIP, relativo ao cartão).
#[derive(Clone, Copy, Debug, Default)]
struct R {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl R {
    fn contains(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 <= self.x + self.w && p.1 >= self.y && p.1 <= self.y + self.h
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
    fn grow(&self, d: f32) -> R {
        R { x: self.x - d, y: self.y - d, w: self.w + 2.0 * d, h: self.h + 2.0 * d }
    }
}

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { x, y }
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// Onde desenhar: a janela (swapchain) ou uma imagem fora da tela (modo foto).
struct Target<'a> {
    rtv: &'a ID3D11RenderTargetView,
    bmp: &'a ID2D1Bitmap1,
    w: u32,
    h: u32,
}

/// Textura com o fundo colorido (é o "que está atrás" do vidro).
struct Scene {
    _tex: ID3D11Texture2D,
    srv: ID3D11ShaderResourceView,
    bmp: ID2D1Bitmap1,
    w: u32,
    h: u32,
}

fn make_scene(gpu: &Gpu, w: u32, h: u32, readable: bool) -> windows_core::Result<(ID3D11Texture2D, ID2D1Bitmap1)> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: w.max(1),
        Height: h.max(1),
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        CPUAccessFlags: 0,
        MiscFlags: 0,
    };
    unsafe {
        let mut tex = None;
        gpu.device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        let tex = tex.unwrap();
        let surface: IDXGISurface = windows_core::Interface::cast(&tex)?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: if readable { D2D1_BITMAP_OPTIONS_TARGET } else { D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW },
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        let bmp = gpu.d2d.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
        Ok((tex, bmp))
    }
}

impl Scene {
    fn new(gpu: &Gpu, w: u32, h: u32) -> windows_core::Result<Self> {
        let (tex, bmp) = make_scene(gpu, w, h, true)?;
        let mut srv = None;
        unsafe { gpu.device.CreateShaderResourceView(&tex, None, Some(&mut srv))? };
        Ok(Self { _tex: tex, srv: srv.unwrap(), bmp, w, h })
    }
}

/// Pincéis e textos (dependem da escala).
struct Kit {
    solid: ID2D1SolidColorBrush,
    blobs: Vec<(ID2D1RadialGradientBrush, [f32; 6])>,
    base: ID2D1LinearGradientBrush,
    accent: ID2D1LinearGradientBrush,
    danger: ID2D1LinearGradientBrush,
    shimmer: ID2D1LinearGradientBrush,
    round: ID2D1StrokeStyle,
    title: IDWriteTextFormat,
    sub: IDWriteTextFormat,
    body: IDWriteTextFormat,
    button: IDWriteTextFormat,
    small: IDWriteTextFormat,
    small_left: IDWriteTextFormat,
    /// Caminhos: cortados no meio, sem perder o nome da última pasta.
    path: IDWriteTextFormat,
    path_small: IDWriteTextFormat,
    icon: Option<ID2D1Bitmap1>,
}

fn stops(gpu: &Gpu, list: &[(f32, D2D1_COLOR_F)]) -> windows_core::Result<ID2D1GradientStopCollection> {
    let s: Vec<D2D1_GRADIENT_STOP> = list.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: *c }).collect();
    let rt: ID2D1RenderTarget = windows_core::Interface::cast(&gpu.d2d)?;
    unsafe { rt.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) }
}

fn linear(gpu: &Gpu, list: &[(f32, D2D1_COLOR_F)]) -> windows_core::Result<ID2D1LinearGradientBrush> {
    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v2(0.0, 0.0), endPoint: v2(1.0, 0.0) };
    unsafe { gpu.d2d.CreateLinearGradientBrush(&props, None, &stops(gpu, list)?) }
}

fn font_family(gpu: &Gpu) -> &'static str {
    // A fonte nova do Windows 11 quando existe; senão a Segoe UI.
    unsafe {
        let mut coll = None;
        if gpu.dwrite.GetSystemFontCollection(&mut coll, false).is_ok() {
            if let Some(c) = coll {
                let mut idx = 0u32;
                let mut exists = windows_core::BOOL(0);
                if c.FindFamilyName(w!("Segoe UI Variable Display"), &mut idx, &mut exists).is_ok() && exists.as_bool() {
                    return "Segoe UI Variable Display";
                }
            }
        }
    }
    "Segoe UI"
}

fn text_format(gpu: &Gpu, family: &str, size: f32, weight: DWRITE_FONT_WEIGHT, align: DWRITE_TEXT_ALIGNMENT) -> windows_core::Result<IDWriteTextFormat> {
    unsafe {
        let f = gpu.dwrite.CreateTextFormat(
            &HSTRING::from(family),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            w!("pt-BR"),
        )?;
        f.SetTextAlignment(align)?;
        f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
        Ok(f)
    }
}

fn path_format(gpu: &Gpu, family: &str, size: f32, align: DWRITE_TEXT_ALIGNMENT) -> windows_core::Result<IDWriteTextFormat> {
    unsafe {
        let f = text_format(gpu, family, size, DWRITE_FONT_WEIGHT_NORMAL, align)?;
        f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let sign = gpu.dwrite.CreateEllipsisTrimmingSign(&f)?;
        f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: '\\' as u32, delimiterCount: 2 }, &sign)?;
        Ok(f)
    }
}

fn load_icon(gpu: &Gpu) -> Option<ID2D1Bitmap1> {
    unsafe {
        let stream = SHCreateMemStream(Some(ICON_PNG))?;
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let decoder = wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let conv = wic.CreateFormatConverter().ok()?;
        conv.Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            colorContext: std::mem::ManuallyDrop::new(None),
        };
        gpu.d2d.CreateBitmapFromWicBitmap(&conv, Some(&props)).ok()
    }
}

impl Kit {
    fn new(gpu: &Gpu) -> windows_core::Result<Self> {
        unsafe {
            let solid = gpu.d2d.CreateSolidColorBrush(&color(1.0, 1.0, 1.0, 1.0), None)?;
            // Luzes do fundo: cor, centro (fração do cartão), amplitude e velocidade.
            let defs: [([f32; 3], [f32; 6]); 5] = [
                ([0.22, 0.52, 1.00], [0.22, 0.20, 0.10, 0.08, 0.21, 0.0]),
                ([0.62, 0.34, 1.00], [0.80, 0.28, 0.09, 0.10, 0.17, 1.7]),
                ([0.06, 0.82, 0.78], [0.30, 0.86, 0.12, 0.07, 0.15, 3.1]),
                ([1.00, 0.42, 0.66], [0.84, 0.84, 0.08, 0.09, 0.19, 4.4]),
                ([0.98, 0.72, 0.30], [0.55, 0.55, 0.16, 0.12, 0.11, 2.2]),
            ];
            let mut blobs = Vec::new();
            for (c, motion) in defs {
                let s = stops(gpu, &[(0.0, color(c[0], c[1], c[2], 0.95)), (0.45, color(c[0], c[1], c[2], 0.45)), (1.0, color(c[0], c[1], c[2], 0.0))])?;
                let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: v2(0.0, 0.0),
                    gradientOriginOffset: v2(0.0, 0.0),
                    radiusX: 1.0,
                    radiusY: 1.0,
                };
                blobs.push((gpu.d2d.CreateRadialGradientBrush(&props, None, &s)?, motion));
            }
            let base = {
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v2(0.0, 0.0), endPoint: v2(0.0, 1.0) };
                gpu.d2d.CreateLinearGradientBrush(&props, None, &stops(gpu, &[(0.0, color(0.07, 0.09, 0.17, 1.0)), (1.0, color(0.03, 0.04, 0.08, 1.0))])?)?
            };
            let accent = linear(gpu, &[(0.0, color(0.25, 0.56, 1.0, 1.0)), (1.0, color(0.62, 0.38, 1.0, 1.0))])?;
            let danger = linear(gpu, &[(0.0, color(1.0, 0.36, 0.42, 1.0)), (1.0, color(0.95, 0.30, 0.70, 1.0))])?;
            let shimmer = linear(gpu, &[(0.0, color(1.0, 1.0, 1.0, 0.0)), (0.5, color(1.0, 1.0, 1.0, 0.55)), (1.0, color(1.0, 1.0, 1.0, 0.0))])?;
            let round = gpu.d2d_factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES1 {
                    transformType: D2D1_STROKE_TRANSFORM_TYPE_NORMAL,
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 1.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                },
                None,
            )?;
            let fam = font_family(gpu);
            Ok(Self {
                solid,
                blobs,
                base,
                accent,
                danger,
                shimmer,
                round: windows_core::Interface::cast(&round)?,
                title: text_format(gpu, fam, 34.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER)?,
                sub: {
                    let f = text_format(gpu, fam, 15.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER)?;
                    f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR)?;
                    f
                },
                body: text_format(gpu, fam, 14.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING)?,
                button: text_format(gpu, fam, 15.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER)?,
                small: text_format(gpu, fam, 12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER)?,
                small_left: text_format(gpu, fam, 12.5, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_LEADING)?,
                path: path_format(gpu, fam, 14.5, DWRITE_TEXT_ALIGNMENT_LEADING)?,
                path_small: path_format(gpu, fam, 12.5, DWRITE_TEXT_ALIGNMENT_CENTER)?,
                icon: load_icon(gpu),
            })
        }
    }
}

/// Tamanho arredondado para a tela ("17 MB", "110 GB").
fn size_label(bytes: u64) -> String {
    let mb = bytes.div_ceil(1 << 20);
    if mb < 1024 { format!("{mb} MB") } else { format!("{} GB", bytes >> 30) }
}

/// Texto traduzido com os `{}` preenchidos na ordem.
fn trf(s: &str, values: &[&str]) -> String {
    values.iter().fold(tr(s).into_owned(), |t, v| t.replacen("{}", v, 1))
}

/// Todo o estado da tela.
pub struct Ui {
    pub mode: Mode,
    pub page: Page,
    pub dir: PathBuf,
    pub opts: Options,
    step: Step,
    /// Relógio da animação (s): `t` geral e `page_t` desde a troca de página.
    t: f32,
    page_t: f32,
    progress: Spring,
    hover: [Spring; 8],
    press: Option<Hit>,
    /// Escolhido pelo teclado (Tab); some no primeiro clique.
    focus: Option<Hit>,
    /// Onde o Vitral já está instalado e quanto cabe no disco da pasta escolhida.
    was: Option<PathBuf>,
    free: Option<u64>,
    /// A última pasta escolhida não serviu (a anterior continua valendo).
    refused: Option<Problem>,
    /// Quando a pasta mudou (para o caminho novo entrar com movimento).
    changed: f32,
    toggles: [Spring; 2],
    cursor: Option<(f32, f32)>,
    glass: GlassParams,
}

impl Ui {
    pub fn new(mode: Mode, dir: PathBuf, opts: Options) -> Self {
        let mut glass = GlassParams::default();
        glass.tint = [1.0, 1.0, 1.0, 0.07];
        glass.refraction = 26.0;
        glass.edge_width = 20.0;
        glass.chroma = 0.22;
        glass.cursor_radius = 120.0;
        glass.cursor_intensity = 0.16;
        glass.shadow_opacity = 0.22;
        glass.shadow_radius = 18.0;
        glass.shadow_offset_y = 6.0;
        glass.rim_intensity = 0.55;
        let on = |b: bool| if b { 1.0 } else { 0.0 };
        let toggles = match mode {
            Mode::Uninstall => [Spring::new(on(opts.wipe_settings), 0.28, 0.82), Spring::new(0.0, 0.28, 0.82)],
            _ => [Spring::new(on(opts.autostart), 0.28, 0.82), Spring::new(on(opts.desktop), 0.28, 0.82)],
        };
        let spring = |_| Spring::new(0.0, 0.22, 0.7);
        Self {
            mode,
            page: Page::Welcome,
            dir,
            opts,
            step: Step::Closing,
            t: 0.0,
            page_t: 0.0,
            progress: Spring::new(0.0, 0.45, 0.95),
            hover: std::array::from_fn(spring),
            press: None,
            focus: None,
            was: install::installed_dir(),
            free: None,
            refused: None,
            changed: -10.0,
            toggles,
            cursor: None,
            glass,
        }
    }

    fn set_page(&mut self, p: Page) {
        self.page = p;
        self.page_t = 0.0;
        self.press = None;
        self.focus = None;
        if p == Page::Custom {
            match install::check_dir(&self.dir) {
                Ok(free) => self.free = Some(free),
                Err(e) => self.refused = Some(e),
            }
        } else {
            self.refused = None;
        }
        if p == Page::Working {
            self.progress.snap(0.0);
        }
    }

    fn toggle_count(&self) -> usize {
        if self.mode == Mode::Uninstall { 1 } else { 2 }
    }

    fn toggle_value(&self, i: usize) -> bool {
        match (self.mode, i) {
            (Mode::Uninstall, _) => self.opts.wipe_settings,
            (_, 0) => self.opts.autostart,
            _ => self.opts.desktop,
        }
    }

    fn flip(&mut self, i: usize) {
        match (self.mode, i) {
            (Mode::Uninstall, _) => self.opts.wipe_settings = !self.opts.wipe_settings,
            (_, 0) => self.opts.autostart = !self.opts.autostart,
            _ => self.opts.desktop = !self.opts.desktop,
        }
        self.toggles[i].target = if self.toggle_value(i) { 1.0 } else { 0.0 };
    }

    fn standard(&self) -> bool {
        self.dir == install::default_dir()
    }

    /// Guarda a pasta escolhida, se ela servir.
    fn choose(&mut self, picked: &Path) {
        let dir = install::own_folder(picked);
        match install::check_dir(&dir) {
            Ok(free) => {
                log::info!("pasta escolhida: {}", dir.display());
                (self.dir, self.free, self.refused) = (dir, Some(free), None);
                self.changed = self.t;
            }
            Err(p) => {
                log::warn!("pasta recusada: {} ({p:?})", dir.display());
                self.refused = Some(p);
                self.changed = self.t;
            }
        }
    }

    // ---------- layout ----------

    fn back_rect(&self) -> R {
        R { x: 14.0, y: 14.0, w: 32.0, h: 32.0 }
    }
    fn advanced_rect(&self) -> R {
        R { x: CW / 2.0 - 120.0, y: 444.0, w: 240.0, h: 28.0 }
    }
    fn folder_rect(&self) -> R {
        R { x: CW / 2.0 - 260.0, y: 196.0, w: 520.0, h: 84.0 }
    }
    fn pick_rect(&self) -> R {
        let f = self.folder_rect();
        R { x: f.x + f.w - 138.0, y: f.y + 22.0, w: 120.0, h: 40.0 }
    }
    fn standard_rect(&self) -> R {
        R { x: CW / 2.0 - 120.0, y: 334.0, w: 240.0, h: 28.0 }
    }

    fn close_rect(&self) -> R {
        R { x: CW - 46.0, y: 14.0, w: 32.0, h: 32.0 }
    }
    fn options_rect(&self) -> R {
        let rows = self.toggle_count() as f32;
        R { x: CW / 2.0 - 210.0, y: 268.0 + (2.0 - rows) * 19.0, w: 420.0, h: 20.0 + 40.0 * rows }
    }
    fn toggle_rect(&self, i: usize) -> R {
        let o = self.options_rect();
        R { x: o.x + 10.0, y: o.y + 10.0 + 40.0 * i as f32, w: o.w - 20.0, h: 40.0 }
    }
    fn buttons(&self) -> Vec<(Hit, R)> {
        let y = 390.0;
        let (w, h) = (220.0, 48.0);
        match self.page {
            Page::Welcome | Page::Custom => vec![(Hit::Primary, R { x: CW / 2.0 - w / 2.0, y, w, h })],
            Page::Working => vec![],
            Page::Done if self.mode == Mode::Uninstall => vec![(Hit::Secondary, R { x: CW / 2.0 - w / 2.0, y, w, h })],
            Page::Done | Page::Failed(_) => vec![
                (Hit::Primary, R { x: CW / 2.0 - w - 8.0, y, w, h }),
                (Hit::Secondary, R { x: CW / 2.0 + 8.0, y, w, h }),
            ],
        }
    }
    fn hits(&self) -> Vec<(Hit, R)> {
        let mut v = self.buttons();
        if self.page != Page::Working {
            v.push((Hit::Close, self.close_rect()));
        }
        if self.page == Page::Welcome {
            for i in 0..self.toggle_count() {
                v.push((Hit::Toggle(i), self.toggle_rect(i)));
            }
            if self.mode != Mode::Uninstall {
                v.push((Hit::Advanced, self.advanced_rect()));
            }
        }
        if self.page == Page::Custom {
            v.push((Hit::Back, self.back_rect()));
            v.push((Hit::Pick, self.pick_rect()));
            if !self.standard() {
                v.push((Hit::Standard, self.standard_rect()));
            }
        }
        v
    }
    /// Tab: o próximo controle, de cima para baixo.
    fn focus_next(&mut self, back: bool) {
        let mut v = self.hits();
        v.sort_by(|a, b| a.1.y.total_cmp(&b.1.y).then(a.1.x.total_cmp(&b.1.x)));
        let n = v.len();
        if n == 0 {
            return;
        }
        let at = self.focus.and_then(|f| v.iter().position(|(h, _)| *h == f));
        let next = match (at, back) {
            (Some(i), false) => (i + 1) % n,
            (Some(i), true) => (i + n - 1) % n,
            (None, false) => 0,
            (None, true) => n - 1,
        };
        self.focus = Some(v[next].0);
    }
    fn hit_at(&self, p: (f32, f32)) -> Option<Hit> {
        self.hits().into_iter().find(|(_, r)| r.contains(p)).map(|(h, _)| h)
    }

    fn button_label(&self, h: Hit) -> String {
        let s = match (self.page, h, self.mode) {
            (Page::Welcome | Page::Custom, _, Mode::Install) => "Instalar",
            (Page::Welcome | Page::Custom, _, Mode::Update) => "Atualizar o Vitral",
            (Page::Welcome | Page::Custom, _, Mode::Uninstall) => "Desinstalar",
            (Page::Done, Hit::Primary, _) => "Abrir o Vitral",
            (Page::Failed(Failure::Folder(_)), Hit::Primary, _) => "Escolher outra pasta",
            (Page::Failed(_), Hit::Primary, _) => "Tentar de novo",
            _ => "Fechar",
        };
        tr(s).into_owned()
    }

    fn hover_index(h: Hit) -> usize {
        match h {
            Hit::Primary => 0,
            Hit::Secondary => 1,
            Hit::Close => 2,
            Hit::Toggle(_) => 3,
            Hit::Advanced => 4,
            Hit::Back => 5,
            Hit::Pick => 6,
            Hit::Standard => 7,
        }
    }

    /// Avança as animações `dt` segundos.
    pub fn tick(&mut self, dt: f32) {
        self.t += dt;
        self.page_t += dt;
        let over = self.cursor.and_then(|c| self.hit_at(c));
        for (i, s) in self.hover.iter_mut().enumerate() {
            s.target = if over.is_some_and(|h| Self::hover_index(h) == i) { 1.0 } else { 0.0 };
            s.step(dt);
        }
        for s in &mut self.toggles {
            s.step(dt);
        }
        self.progress.target = match self.page {
            Page::Working => self.step.progress(),
            Page::Done => 1.0,
            _ => self.progress.target,
        };
        self.progress.step(dt);
    }

    /// Entrada em cascata: o item `i` aparece um pouco depois do anterior.
    fn appear(&self, i: usize) -> (f32, f32) {
        let a = ease_out((self.page_t - 0.05 - i as f32 * 0.06) / 0.45);
        (a, (1.0 - a) * 16.0)
    }

    // ---------- desenho ----------

    fn draw_background(&self, gpu: &Gpu, kit: &Kit, scene: &Scene, scale: f32) {
        let d = &gpu.d2d;
        unsafe {
            d.SetTarget(&scene.bmp);
            d.BeginDraw();
            d.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));
            d.SetTransform(&Matrix3x2 { m11: scale, m12: 0.0, m21: 0.0, m22: scale, m31: M * scale, m32: M * scale });
            let card = R { x: 0.0, y: 0.0, w: CW, h: CH };
            d.FillRectangle(&card.d2d(), &kit.base);
            for (brush, m) in &kit.blobs {
                let cx = (m[0] + m[2] * (self.t * m[4] + m[5]).sin()) * CW;
                let cy = (m[1] + m[3] * (self.t * m[4] * 1.3 + m[5] * 0.7).cos()) * CH;
                let r = 250.0 + 40.0 * (self.t * 0.35 + m[5]).sin();
                brush.SetCenter(v2(cx, cy));
                brush.SetRadiusX(r);
                brush.SetRadiusY(r * 0.85);
                d.FillRectangle(&card.d2d(), brush);
            }
            let _ = d.EndDraw(None, None);
            d.SetTarget(None);
        }
    }

    /// Formas de vidro desta página (DIP do cartão).
    fn glass_shapes(&self) -> Vec<(R, f32)> {
        let mut v = Vec::new();
        let (a, dy) = self.appear(0);
        if a > 0.01 && !matches!(self.page, Page::Failed(_) | Page::Custom) {
            let bob = (self.t * 1.6).sin() * 4.0;
            v.push((R { x: CW / 2.0 - 58.0, y: 52.0 + dy + bob, w: 116.0, h: 116.0 }, 32.0));
        }
        match self.page {
            Page::Welcome => {
                let (a, dy) = self.appear(3);
                if a > 0.01 {
                    let mut o = self.options_rect();
                    o.y += dy;
                    v.push((o, 20.0));
                }
            }
            Page::Custom => {
                let (a, dy) = self.appear(2);
                if a > 0.01 {
                    let mut f = self.folder_rect();
                    f.y += dy;
                    v.push((f, 20.0));
                }
                let k = self.hover[Self::hover_index(Hit::Back)].value;
                v.push((self.back_rect().grow(k * 2.0 - 4.0), 14.0 + k * 2.0));
            }
            Page::Working => {
                let (_, dy) = self.appear(2);
                v.push((R { x: CW / 2.0 - 210.0, y: 300.0 + dy, w: 420.0, h: 18.0 }, 9.0));
            }
            _ => {}
        }
        let (a, dy) = self.appear(4);
        if a > 0.01 {
            for (h, r) in self.buttons() {
                let k = self.hover[Self::hover_index(h)].value;
                let pressed = if self.press == Some(h) { 2.0 } else { 0.0 };
                let mut g = r.grow(k * 3.0 - pressed);
                g.y += dy;
                v.push((g, g.h / 2.0));
            }
        }
        if self.page != Page::Working {
            let k = self.hover[2].value;
            v.push((self.close_rect().grow(k * 2.0 - 4.0), 14.0 + k * 2.0));
        }
        v
    }

    fn draw(&self, gpu: &Gpu, glass: &mut GlassRenderer, kit: &Kit, scene: &Scene, target: &Target, scale: f32) -> windows_core::Result<()> {
        self.draw_background(gpu, kit, scene, scale);
        let mapping = MirrorMapping {
            monitor: RECT { left: 0, top: 0, right: scene.w as i32, bottom: scene.h as i32 },
            mirror_w: scene.w,
            mirror_h: scene.h,
            rotation: Rotation::R0,
        };
        let card_px = RECT {
            left: (M * scale) as i32,
            top: (M * scale) as i32,
            right: ((M + CW) * scale) as i32,
            bottom: ((M + CH) * scale) as i32,
        };
        glass.update_background(gpu, &scene.srv, &mapping, card_px, Quality::Alto)?;

        let d = &gpu.d2d;
        let to_card = Matrix3x2 { m11: scale, m12: 0.0, m21: 0.0, m22: scale, m31: M * scale, m32: M * scale };
        let card = R { x: 0.0, y: 0.0, w: CW, h: CH };
        let card_rr = D2D1_ROUNDED_RECT { rect: card.d2d(), radiusX: RADIUS, radiusY: RADIUS };
        unsafe {
            // 1) Sombra suave + o fundo colorido recortado no formato do cartão.
            d.SetTarget(target.bmp);
            d.BeginDraw();
            d.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));
            d.SetTransform(&to_card);
            for i in 0..14 {
                let g = (14 - i) as f32 * 1.6;
                let r = R { x: -g, y: -g + 10.0, w: CW + 2.0 * g, h: CH + 2.0 * g };
                kit.solid.SetColor(&color(0.0, 0.0, 0.0, 0.022));
                d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: RADIUS + g, radiusY: RADIUS + g }, &kit.solid);
            }
            if let Ok(bb) = d.CreateBitmapBrush(&scene.bmp, None, None) {
                // O pincel trabalha em px da textura; o cartão está em DIP.
                bb.SetTransform(&Matrix3x2 { m11: 1.0 / scale, m12: 0.0, m21: 0.0, m22: 1.0 / scale, m31: -M, m32: -M });
                d.FillRoundedRectangle(&card_rr, &bb);
            }
            d.EndDraw(None, None)?;
        }

        // 2) Vidro.
        let cursor_px = self.cursor.map(|c| ((c.0 + M) * scale, (c.1 + M) * scale));
        for (r, radius) in self.glass_shapes() {
            let mut p = self.glass;
            p.corner_radius = radius;
            let shape = ShapeRect { x: (r.x + M) * scale, y: (r.y + M) * scale, w: r.w * scale, h: r.h * scale };
            glass.composite_over(gpu, target.rtv, target.w, target.h, (0, 0), shape, cursor_px, &p, scale);
        }

        // 3) Textos, ícone e detalhes.
        unsafe {
            d.BeginDraw();
            d.SetTransform(&to_card);
            // Borda de luz do cartão.
            kit.solid.SetColor(&color(1.0, 1.0, 1.0, 0.16));
            d.DrawRoundedRectangle(&card_rr, &kit.solid, 1.0, None);
            self.draw_content(gpu, kit);
            d.SetTransform(&Matrix3x2::identity());
            d.EndDraw(None, None)?;
            d.SetTarget(None);
        }
        Ok(())
    }

    fn text(&self, gpu: &Gpu, kit: &Kit, s: &str, fmt: &IDWriteTextFormat, r: R, c: D2D1_COLOR_F) {
        unsafe {
            kit.solid.SetColor(&c);
            gpu.d2d.DrawText(&wide(s), fmt, &r.d2d(), &kit.solid, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        }
    }

    /// Largura do texto em uma linha só.
    fn width(&self, gpu: &Gpu, s: &str, fmt: &IDWriteTextFormat) -> f32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            if let Ok(l) = gpu.dwrite.CreateTextLayout(&wide(s), fmt, CW, 40.0) {
                let _ = l.GetMetrics(&mut m);
            }
        }
        m.width
    }

    fn draw_content(&self, gpu: &Gpu, kit: &Kit) {
        let d = &gpu.d2d;
        let white = |a: f32| color(1.0, 1.0, 1.0, a);
        // Fechar (×).
        if self.page != Page::Working {
            let c = self.close_rect();
            let (cx, cy) = (c.x + c.w / 2.0, c.y + c.h / 2.0);
            let k = 4.5 + self.hover[2].value * 0.5;
            unsafe {
                kit.solid.SetColor(&white(0.75 + 0.25 * self.hover[2].value));
                d.DrawLine(v2(cx - k, cy - k), v2(cx + k, cy + k), &kit.solid, 1.6, &kit.round);
                d.DrawLine(v2(cx + k, cy - k), v2(cx - k, cy + k), &kit.solid, 1.6, &kit.round);
            }
        }
        // Marca no canto (ou a seta de voltar).
        if self.page == Page::Custom {
            let b = self.back_rect();
            let (cx, cy) = (b.x + b.w / 2.0 - 1.0, b.y + b.h / 2.0);
            let k = 4.5 + self.hover[Self::hover_index(Hit::Back)].value * 0.5;
            unsafe {
                kit.solid.SetColor(&white(0.75 + 0.25 * self.hover[Self::hover_index(Hit::Back)].value));
                d.DrawLine(v2(cx + k * 0.5, cy - k), v2(cx - k * 0.5, cy), &kit.solid, 1.6, &kit.round);
                d.DrawLine(v2(cx - k * 0.5, cy), v2(cx + k * 0.5, cy + k), &kit.solid, 1.6, &kit.round);
            }
        }
        let mark_x = if self.page == Page::Custom { 56.0 } else { 24.0 };
        self.text(gpu, kit, &tr("Instalador do Vitral"), &kit.small_left, R { x: mark_x, y: 16.0, w: 260.0, h: 28.0 }, white(0.5));

        // Ícone (balança devagar) ou o "certo"/erro.
        let (a0, dy0) = self.appear(0);
        let bob = (self.t * 1.6).sin() * 4.0;
        let failed = matches!(self.page, Page::Failed(_));
        if self.page == Page::Custom {
            // Esta página é só a pasta: sem o ícone grande.
        } else if !failed {
            if let Some(icon) = &kit.icon {
                let s = 84.0;
                let r = R { x: CW / 2.0 - s / 2.0, y: 52.0 + 58.0 - s / 2.0 + dy0 + bob, w: s, h: s };
                unsafe {
                    d.DrawBitmap(icon, Some(&r.d2d()), a0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
                }
            }
        } else {
            self.draw_badge(gpu, kit, CW / 2.0, 110.0 + dy0, 30.0, false, a0);
        }
        if self.page == Page::Done {
            let pop = ease_out((self.page_t - 0.15) / 0.35);
            let over = 1.0 + 0.25 * (1.0 - ease_out((self.page_t - 0.3) / 0.4)) * (self.page_t > 0.3) as i32 as f32;
            self.draw_badge(gpu, kit, CW / 2.0 + 44.0, 148.0 + bob, 17.0 * pop * over, true, pop);
        }

        // Título e subtítulo.
        let (title, sub) = match (self.page, self.mode) {
            (Page::Welcome, Mode::Uninstall) => (tr("Desinstalar o Vitral").into_owned(), tr("O Vitral sai deste computador. A barra do Windows volta ao normal.").into_owned()),
            (Page::Welcome, Mode::Update) => ("Vitral".to_string(), tr("Uma versão já está instalada. Suas configurações ficam.").into_owned()),
            (Page::Welcome, Mode::Install) => ("Vitral".to_string(), tr("Dock, barra superior e ilha dinâmica com Vidro Líquido.").into_owned()),
            (Page::Custom, _) => (tr("Configuração avançada").into_owned(), tr("Escolha onde o Vitral fica guardado.").into_owned()),
            (Page::Working, Mode::Uninstall) => (tr("Desinstalando…").into_owned(), tr(self.step.label()).into_owned()),
            (Page::Working, _) => (tr("Instalando…").into_owned(), tr(self.step.label()).into_owned()),
            (Page::Done, Mode::Uninstall) => (tr("Tudo pronto!").into_owned(), tr("O Vitral foi removido.").into_owned()),
            (Page::Done, _) => (tr("Tudo pronto!").into_owned(), tr("O Vitral está instalado.").into_owned()),
            (Page::Failed(f), _) => (tr("Não deu certo").into_owned(), tr(f.label()).into_owned()),
        };
        // Sem o ícone, o texto sobe.
        let up = if self.page == Page::Custom { 92.0 } else { 0.0 };
        let (a, dy) = self.appear(1);
        self.text(gpu, kit, &title, &kit.title, R { x: 40.0, y: 176.0 - up + dy, w: CW - 80.0, h: 48.0 }, white(0.97 * a));
        let (a, dy) = self.appear(2);
        self.text(gpu, kit, &sub, &kit.sub, R { x: 60.0, y: 228.0 - up + dy, w: CW - 120.0, h: 60.0 }, white(0.66 * a));

        match self.page {
            Page::Welcome => self.draw_options(gpu, kit),
            Page::Custom => self.draw_folder(gpu, kit),
            Page::Working => self.draw_progress(gpu, kit),
            _ => {}
        }

        // Botões.
        let (a, dy) = self.appear(4);
        for (h, r) in self.buttons() {
            let k = self.hover[Self::hover_index(h)].value;
            let pressed = if self.press == Some(h) { 2.0 } else { 0.0 };
            let mut g = r.grow(k * 3.0 - pressed);
            g.y += dy;
            let rr = D2D1_ROUNDED_RECT { rect: g.d2d(), radiusX: g.h / 2.0, radiusY: g.h / 2.0 };
            if h == Hit::Primary {
                let brush = if self.mode == Mode::Uninstall && self.page == Page::Welcome { &kit.danger } else { &kit.accent };
                unsafe {
                    brush.SetStartPoint(v2(g.x, g.y));
                    brush.SetEndPoint(v2(g.x + g.w, g.y + g.h));
                    let base = if std::ptr::eq(brush, &kit.danger) { 0.78 } else { 0.62 };
                    brush.SetOpacity((base + 0.18 * k) * a);
                    d.FillRoundedRectangle(&rr, brush);
                }
            }
            self.text(gpu, kit, &self.button_label(h), &kit.button, g, white(0.98 * a));
        }

        // Rodapé: a opção avançada, discreta, e onde o Vitral vai ficar.
        if self.page == Page::Welcome && self.mode != Mode::Uninstall {
            let (a, _) = self.appear(5);
            self.draw_link(gpu, kit, Hit::Advanced, self.advanced_rect(), "Configuração avançada", a);
        }
        if matches!(self.page, Page::Welcome | Page::Custom) && self.mode != Mode::Uninstall {
            let (a, _) = self.appear(5);
            let r = R { x: 40.0, y: 474.0, w: CW - 80.0, h: 22.0 };
            if self.page == Page::Welcome && !self.standard() {
                self.text(gpu, kit, &trf("Fica em {}", &[&self.dir.display().to_string()]), &kit.path_small, r, white(0.5 * a));
            } else {
                self.text(gpu, kit, &tr("Instala só para você, sem administrador."), &kit.small, r, white(0.42 * a));
            }
        }
        // Contorno de quem está usando o teclado.
        if let Some((_, r)) = self.focus.and_then(|f| self.hits().into_iter().find(|(h, _)| *h == f)) {
            let g = r.grow(4.0);
            let rad = (g.h / 2.0).min(26.0);
            unsafe {
                kit.solid.SetColor(&white(0.85));
                d.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: g.d2d(), radiusX: rad, radiusY: rad }, &kit.solid, 1.8, None);
            }
        }
    }

    /// Botão discreto: só o texto, com um fundo leve quando o mouse passa.
    fn draw_link(&self, gpu: &Gpu, kit: &Kit, h: Hit, r: R, label: &str, a: f32) {
        let k = self.hover[Self::hover_index(h)].value.clamp(0.0, 1.0);
        let g = if self.press == Some(h) { r.grow(-1.5) } else { r };
        unsafe {
            kit.solid.SetColor(&color(1.0, 1.0, 1.0, 0.10 * k * a));
            gpu.d2d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: g.d2d(), radiusX: g.h / 2.0, radiusY: g.h / 2.0 }, &kit.solid);
        }
        self.text(gpu, kit, &tr(label), &kit.small, g, color(1.0, 1.0, 1.0, (0.72 + 0.26 * k) * a));
    }

    /// O cartão com a pasta, o espaço em disco e o aviso quando a pasta não serve.
    fn draw_folder(&self, gpu: &Gpu, kit: &Kit) {
        let d = &gpu.d2d;
        let (a, dy) = self.appear(2);
        let f = self.folder_rect();
        let y = f.y + dy;
        // Pasta desenhada (traço, no estilo dos outros ícones).
        let (x0, y0) = (f.x + 22.0, y + 31.0);
        unsafe {
            kit.solid.SetColor(&color(1.0, 1.0, 1.0, 0.85 * a));
            let pts = [(0.0, 3.0), (0.0, 22.0), (28.0, 22.0), (28.0, 4.5), (14.0, 4.5), (11.0, 0.0), (0.0, 0.0), (0.0, 3.0)];
            for p in pts.windows(2) {
                d.DrawLine(v2(x0 + p[0].0, y0 + p[0].1), v2(x0 + p[1].0, y0 + p[1].1), &kit.solid, 1.7, &kit.round);
            }
        }
        let tw = self.pick_rect().x - f.x - 66.0 - 14.0;
        self.text(gpu, kit, &tr("Pasta de instalação"), &kit.small_left, R { x: f.x + 66.0, y: y + 18.0, w: tw, h: 22.0 }, color(1.0, 1.0, 1.0, 0.55 * a));
        let settled = ease_out((self.t - self.changed) / 0.35);
        let slide = if self.refused.is_none() { (1.0 - settled) * 10.0 } else { 0.0 };
        let shown = if self.refused.is_none() { settled } else { 1.0 };
        self.text(gpu, kit, &self.dir.display().to_string(), &kit.path, R { x: f.x + 66.0 + slide, y: y + 40.0, w: tw, h: 26.0 }, color(1.0, 1.0, 1.0, 0.95 * a * shown));

        // "Alterar…": o único destaque do cartão.
        let k = self.hover[Self::hover_index(Hit::Pick)].value;
        let mut p = self.pick_rect().grow(k * 2.0 - if self.press == Some(Hit::Pick) { 2.0 } else { 0.0 });
        p.y += dy;
        let rr = D2D1_ROUNDED_RECT { rect: p.d2d(), radiusX: p.h / 2.0, radiusY: p.h / 2.0 };
        unsafe {
            kit.solid.SetColor(&color(1.0, 1.0, 1.0, (0.16 + 0.10 * k) * a));
            d.FillRoundedRectangle(&rr, &kit.solid);
            kit.solid.SetColor(&color(1.0, 1.0, 1.0, 0.22 * a));
            d.DrawRoundedRectangle(&rr, &kit.solid, 1.0, None);
        }
        self.text(gpu, kit, &tr("Alterar…"), &kit.button, p, color(1.0, 1.0, 1.0, 0.98 * a));

        // Situação: espaço, mudança de pasta ou por que não serviu.
        let (a, dy) = self.appear(3);
        let line = R { x: 40.0, y: f.y + f.h + 12.0 + dy, w: CW - 80.0, h: 24.0 };
        if let Some(p) = self.refused {
            // Um "não" curto com a cabeça, que para logo.
            let since = self.t - self.changed;
            let shake = (since * 38.0).sin() * 6.0 * (1.0 - since / 0.4).clamp(0.0, 1.0);
            let label = tr(p.label());
            let w = self.width(gpu, &label, &kit.small) + 36.0;
            let pill = R { x: CW / 2.0 - w / 2.0 + shake, y: line.y - 2.0, w, h: 28.0 };
            unsafe {
                kit.solid.SetColor(&color(0.16, 0.02, 0.05, 0.62 * a));
                d.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: pill.d2d(), radiusX: 14.0, radiusY: 14.0 }, &kit.solid);
            }
            self.text(gpu, kit, &label, &kit.small, pill, color(1.0, 0.84, 0.82, a));
        } else if self.was.as_ref().is_some_and(|w| *w != self.dir) {
            self.text(gpu, kit, &tr("O Vitral sai da pasta antiga e vem para esta."), &kit.small, line, color(1.0, 1.0, 1.0, 0.86 * a));
        } else if let Some(free) = self.free {
            let disk: String = self.dir.display().to_string().chars().take(2).collect();
            let s = trf("Ocupa {} · {} livres em {}", &[&size_label(install::needed()), &size_label(free), &disk]);
            self.text(gpu, kit, &s, &kit.small, line, color(1.0, 1.0, 1.0, 0.78 * a));
        }
        if !self.standard() {
            self.draw_link(gpu, kit, Hit::Standard, self.standard_rect(), "Usar a pasta padrão", a);
        }
    }

    fn draw_options(&self, gpu: &Gpu, kit: &Kit) {
        let d = &gpu.d2d;
        let (a, dy) = self.appear(3);
        let labels: Vec<&str> = match self.mode {
            Mode::Uninstall => vec!["Apagar também minhas configurações"],
            _ => vec!["Abrir com o Windows", "Atalho na área de trabalho"],
        };
        for (i, label) in labels.iter().enumerate() {
            let mut r = self.toggle_rect(i);
            r.y += dy;
            if i > 0 {
                unsafe {
                    kit.solid.SetColor(&color(1.0, 1.0, 1.0, 0.09 * a));
                    d.DrawLine(v2(r.x + 12.0, r.y), v2(r.x + r.w - 12.0, r.y), &kit.solid, 1.0, None);
                }
            }
            self.text(gpu, kit, &tr(label), &kit.body, R { x: r.x + 14.0, y: r.y, w: r.w - 90.0, h: r.h }, color(1.0, 1.0, 1.0, 0.9 * a));
            // Chave deslizante.
            let v = self.toggles[i].value.clamp(-0.1, 1.1);
            let track = R { x: r.x + r.w - 60.0, y: r.y + r.h / 2.0 - 12.0, w: 44.0, h: 24.0 };
            let rr = D2D1_ROUNDED_RECT { rect: track.d2d(), radiusX: 12.0, radiusY: 12.0 };
            unsafe {
                kit.solid.SetColor(&color(1.0, 1.0, 1.0, 0.16 * a));
                d.FillRoundedRectangle(&rr, &kit.solid);
                kit.accent.SetStartPoint(v2(track.x, track.y));
                kit.accent.SetEndPoint(v2(track.x + track.w, track.y + track.h));
                kit.accent.SetOpacity(0.95 * a * v.clamp(0.0, 1.0));
                d.FillRoundedRectangle(&rr, &kit.accent);
                let hov = if self.cursor.is_some_and(|c| r.contains(c)) { 1.0 } else { 0.0 };
                let kx = track.x + 12.0 + v * 20.0;
                let stretch = 1.0 + 0.18 * (self.toggles[i].velocity.abs() / 8.0).min(1.0);
                kit.solid.SetColor(&color(0.0, 0.0, 0.0, 0.18 * a));
                d.FillEllipse(&D2D1_ELLIPSE { point: v2(kx, track.y + 13.5), radiusX: 9.5 * stretch, radiusY: 9.5 }, &kit.solid);
                kit.solid.SetColor(&color(1.0, 1.0, 1.0, a));
                d.FillEllipse(&D2D1_ELLIPSE { point: v2(kx, track.y + 12.0), radiusX: (9.0 + hov) * stretch, radiusY: 9.0 + hov }, &kit.solid);
            }
        }
    }

    fn draw_progress(&self, gpu: &Gpu, kit: &Kit) {
        let d = &gpu.d2d;
        let (a, dy) = self.appear(2);
        let track = R { x: CW / 2.0 - 210.0 + 4.0, y: 300.0 + dy + 4.0, w: 412.0, h: 10.0 };
        let p = self.progress.value.clamp(0.0, 1.0);
        let fill = R { w: (track.w * p).max(track.h), ..track };
        let rr = D2D1_ROUNDED_RECT { rect: fill.d2d(), radiusX: 5.0, radiusY: 5.0 };
        unsafe {
            kit.accent.SetStartPoint(v2(track.x, 0.0));
            kit.accent.SetEndPoint(v2(track.x + track.w, 0.0));
            kit.accent.SetOpacity(a);
            d.FillRoundedRectangle(&rr, &kit.accent);
            // Brilho que corre pela parte cheia.
            let sx = fill.x + ((self.t * 0.8).fract() * 1.6 - 0.3) * fill.w.max(80.0);
            kit.shimmer.SetStartPoint(v2(sx - 50.0, 0.0));
            kit.shimmer.SetEndPoint(v2(sx + 50.0, 0.0));
            kit.shimmer.SetOpacity(a);
            d.FillRoundedRectangle(&rr, &kit.shimmer);
        }
        let pct = format!("{}%", (p * 100.0).round() as i32);
        self.text(gpu, kit, &pct, &kit.small, R { x: CW / 2.0 - 60.0, y: 324.0 + dy, w: 120.0, h: 24.0 }, color(1.0, 1.0, 1.0, 0.55 * a));
    }

    /// Selo redondo: verde com "certo" (desenhado aos poucos) ou vermelho com "!".
    fn draw_badge(&self, gpu: &Gpu, kit: &Kit, cx: f32, cy: f32, r: f32, ok: bool, a: f32) {
        if r <= 0.5 || a <= 0.01 {
            return;
        }
        let d = &gpu.d2d;
        unsafe {
            let c = if ok { color(0.20, 0.78, 0.48, a) } else { color(1.0, 0.36, 0.42, a) };
            kit.solid.SetColor(&color(0.0, 0.0, 0.0, 0.22 * a));
            d.FillEllipse(&D2D1_ELLIPSE { point: v2(cx, cy + 2.5), radiusX: r + 1.0, radiusY: r + 1.0 }, &kit.solid);
            kit.solid.SetColor(&c);
            d.FillEllipse(&D2D1_ELLIPSE { point: v2(cx, cy), radiusX: r, radiusY: r }, &kit.solid);
            kit.solid.SetColor(&color(1.0, 1.0, 1.0, 0.35 * a));
            d.DrawEllipse(&D2D1_ELLIPSE { point: v2(cx, cy), radiusX: r - 0.5, radiusY: r - 0.5 }, &kit.solid, 1.0, None);
            kit.solid.SetColor(&color(1.0, 1.0, 1.0, a));
            let sw = (r * 0.16).max(2.0);
            if ok {
                let p0 = v2(cx - r * 0.42, cy + r * 0.02);
                let p1 = v2(cx - r * 0.12, cy + r * 0.32);
                let p2 = v2(cx + r * 0.45, cy - r * 0.30);
                let k = ((self.page_t - 0.35) / 0.35).clamp(0.0, 1.0);
                let k1 = (k / 0.4).min(1.0);
                let k2 = ((k - 0.4) / 0.6).clamp(0.0, 1.0);
                let lerp = |a: Vector2, b: Vector2, t: f32| v2(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
                if k1 > 0.0 {
                    d.DrawLine(p0, lerp(p0, p1, k1), &kit.solid, sw, &kit.round);
                }
                if k2 > 0.0 {
                    d.DrawLine(p1, lerp(p1, p2, k2), &kit.solid, sw, &kit.round);
                }
            } else {
                d.DrawLine(v2(cx, cy - r * 0.42), v2(cx, cy + r * 0.1), &kit.solid, sw, &kit.round);
                d.FillEllipse(&D2D1_ELLIPSE { point: v2(cx, cy + r * 0.38), radiusX: sw * 0.6, radiusY: sw * 0.6 }, &kit.solid);
            }
        }
    }
}

// ---------------- janela ----------------

struct App {
    ui: Ui,
    hwnd: HWND,
    scale: f32,
    gpu: Gpu,
    surface: Surface,
    glass: GlassRenderer,
    kit: Kit,
    scene: Scene,
    last: Instant,
    worker_busy: bool,
    close_after: bool,
    /// A janela de escolher pasta está aberta.
    picking: bool,
}

static mut APP: Option<*mut App> = None;

fn app<'a>() -> Option<&'a mut App> {
    unsafe { APP.map(|p| &mut *p) }
}

fn window_px(scale: f32) -> (i32, i32) {
    (((CW + 2.0 * M) * scale).round() as i32, ((CH + 2.0 * M) * scale).round() as i32)
}

impl App {
    fn card_point(&self, client: (i32, i32)) -> (f32, f32) {
        (client.0 as f32 / self.scale - M, client.1 as f32 / self.scale - M)
    }

    fn resize_graphics(&mut self) -> windows_core::Result<()> {
        let (w, h) = window_px(self.scale);
        self.surface.resize(&self.gpu, w as u32, h as u32)?;
        self.scene = Scene::new(&self.gpu, w as u32, h as u32)?;
        Ok(())
    }

    fn frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().min(0.05);
        self.last = now;
        unsafe {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut p);
            let c = self.card_point((p.x, p.y));
            let inside = c.0 > -M && c.1 > -M && c.0 < CW + M && c.1 < CH + M;
            self.ui.cursor = inside.then_some(c);
        }
        self.ui.tick(dt);
        let target = Target { rtv: self.surface.rtv(), bmp: self.surface.d2d_target(), w: self.surface.width, h: self.surface.height };
        if let Err(e) = self.ui.draw(&self.gpu, &mut self.glass, &self.kit, &self.scene, &target, self.scale) {
            log::warn!("desenho: {e}");
        }
        if let Err(e) = self.surface.present() {
            log::warn!("present: {e}");
        }
    }

    fn activate(&mut self, h: Hit) {
        match (h, self.ui.page) {
            (Hit::Close, _) => unsafe {
                let _ = DestroyWindow(self.hwnd);
            },
            (Hit::Toggle(i), Page::Welcome) => self.ui.flip(i),
            (Hit::Advanced, Page::Welcome) => self.ui.set_page(Page::Custom),
            (Hit::Back, Page::Custom) => self.ui.set_page(Page::Welcome),
            (Hit::Pick, Page::Custom) => self.pick(),
            (Hit::Standard, Page::Custom) => self.ui.choose(&install::default_dir()),
            (Hit::Primary, Page::Failed(Failure::Folder(_))) => self.ui.set_page(Page::Custom),
            (Hit::Primary, Page::Welcome | Page::Custom | Page::Failed(_)) => self.start_work(),
            (Hit::Primary, Page::Done) => {
                install::launch(&self.ui.dir);
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
            }
            (Hit::Secondary, _) => unsafe {
                let _ = DestroyWindow(self.hwnd);
            },
            _ => {}
        }
    }

    /// Abre a janela do Windows de escolher pasta em outra thread (a nossa continua animando).
    fn pick(&mut self) {
        if self.picking {
            return;
        }
        self.picking = true;
        let hwnd = self.hwnd.0 as isize;
        let start = self.ui.dir.clone();
        std::thread::spawn(move || unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            let owner = HWND(hwnd as *mut _);
            let picked = pick_folder(owner, &start);
            let lp = Box::into_raw(Box::new(picked)) as isize;
            if PostMessageW(Some(owner), WM_APP_PICKED, WPARAM(0), LPARAM(lp)).is_err() {
                drop(Box::from_raw(lp as *mut Option<PathBuf>));
            }
        });
    }

    fn start_work(&mut self) {
        if self.worker_busy || self.picking {
            return;
        }
        self.worker_busy = true;
        self.ui.step = Step::Closing;
        self.ui.set_page(Page::Working);
        let hwnd = self.hwnd.0 as isize;
        let (dir, opts, uninstall) = (self.ui.dir.clone(), self.ui.opts, self.ui.mode == Mode::Uninstall);
        std::thread::spawn(move || {
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            }
            let post = |msg: u32, wp: usize| unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(wp), LPARAM(0));
            };
            let started = Instant::now();
            let mut step = |s: Step| {
                post(WM_APP_STEP, s as usize);
                // Cada etapa fica um instante na tela (o trabalho em si é rápido).
                std::thread::sleep(std::time::Duration::from_millis(380));
            };
            let r = if uninstall { install::uninstall(&dir, opts, &mut step) } else { install::install(&dir, opts, &mut step) };
            let min = std::time::Duration::from_millis(1400);
            if let Some(left) = min.checked_sub(started.elapsed()) {
                std::thread::sleep(left);
            }
            post(WM_APP_FINISHED, match r {
                Ok(()) => 0,
                Err(Failure::StillRunning) => 1,
                Err(Failure::Write) => 2,
                Err(Failure::Folder(p)) => 3 + p as usize,
            });
        });
    }
}

fn pick_folder(owner: HWND, start: &Path) -> Option<PathBuf> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST).ok()?;
        let _ = dlg.SetTitle(&HSTRING::from(tr("Escolha onde o Vitral fica guardado.").as_ref()));
        // Começa na pasta de hoje, ou na de cima se ela ainda não existe.
        if let Some(d) = start.ancestors().skip(1).find(|d| d.is_dir()) {
            if let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(d.as_os_str()), None) {
                let _ = dlg.SetFolder(&item);
            }
        }
        dlg.Show(Some(owner)).ok()?;
        let name = dlg.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

fn step_from(n: usize) -> Step {
    [Step::Closing, Step::Copying, Step::Shortcuts, Step::Registering, Step::Removing, Step::Done][n.min(5)]
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let Some(a) = app() else { return unsafe { DefWindowProcW(hwnd, msg, wp, lp) } };
    let client = || {
        let mut p = POINT { x: (lp.0 & 0xffff) as i16 as i32, y: ((lp.0 >> 16) & 0xffff) as i16 as i32 };
        if msg == WM_NCHITTEST {
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut p);
            }
        }
        (p.x, p.y)
    };
    match msg {
        WM_NCHITTEST => {
            let c = a.card_point(client());
            if a.ui.hit_at(c).is_some() {
                return LRESULT(HTCLIENT as isize);
            }
            let in_card = c.0 >= 0.0 && c.1 >= 0.0 && c.0 <= CW && c.1 <= CH;
            LRESULT(if in_card { HTCAPTION as isize } else { HTTRANSPARENT as isize })
        }
        WM_SETCURSOR => {
            unsafe {
                let c = a.ui.cursor.and_then(|c| a.ui.hit_at(c));
                let id = if c.is_some() { IDC_HAND } else { IDC_ARROW };
                SetCursor(LoadCursorW(None, id).ok());
            }
            LRESULT(1)
        }
        WM_LBUTTONDOWN => {
            let c = a.card_point(client());
            a.ui.focus = None;
            a.ui.press = a.ui.hit_at(c);
            unsafe {
                SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            unsafe {
                let _ = ReleaseCapture();
            }
            let c = a.card_point(client());
            let pressed = a.ui.press.take();
            if let Some(h) = pressed.filter(|h| a.ui.hit_at(c) == Some(*h)) {
                a.activate(h);
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wp.0 as u16;
            if a.ui.page == Page::Working || a.picking {
                return LRESULT(0);
            }
            // Segurar a tecla não repete a ação.
            let held = lp.0 & (1 << 30) != 0;
            if vk == VK_TAB.0 {
                a.ui.focus_next(unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0);
            } else if vk == VK_RETURN.0 && !held {
                let main = if a.ui.buttons().iter().any(|(h, _)| *h == Hit::Primary) { Hit::Primary } else { Hit::Secondary };
                a.activate(a.ui.focus.unwrap_or(main));
            } else if vk == VK_SPACE.0 && !held {
                if let Some(h) = a.ui.focus {
                    a.activate(h);
                }
            } else if vk == VK_ESCAPE.0 && a.ui.page == Page::Custom {
                a.ui.set_page(Page::Welcome);
            } else if vk == VK_ESCAPE.0 {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_APP_STEP => {
            a.ui.step = step_from(wp.0);
            LRESULT(0)
        }
        WM_APP_FINISHED => {
            a.worker_busy = false;
            a.ui.set_page(match wp.0 {
                0 => Page::Done,
                1 => Page::Failed(Failure::StillRunning),
                n if n >= 3 => Page::Failed(Failure::Folder(Problem::ALL[(n - 3).min(3)])),
                _ => Page::Failed(Failure::Write),
            });
            LRESULT(0)
        }
        WM_APP_PICKED => {
            let picked = unsafe { Box::from_raw(lp.0 as *mut Option<PathBuf>) };
            a.picking = false;
            if let Some(p) = *picked {
                a.ui.choose(&p);
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let dpi = (wp.0 & 0xffff) as f32;
            a.scale = dpi / 96.0;
            let r = unsafe { &*(lp.0 as *const RECT) };
            let (w, h) = window_px(a.scale);
            unsafe {
                let _ = SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            if let Err(e) = a.resize_graphics() {
                log::warn!("mudança de DPI: {e}");
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            if a.ui.page == Page::Working {
                a.close_after = true;
                return LRESULT(0);
            }
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wp, lp) },
    }
}

/// Abre a janela e roda até fechar. Devolve o código de saída.
pub fn run(mode: Mode, dir: PathBuf, opts: Options) -> i32 {
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let icon = LoadIconW(Some(hinst.into()), PCWSTR(1 as _)).ok();
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst.into(),
            hIcon: icon.unwrap_or_default(),
            hIconSm: icon.unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("VitralSetup"),
            ..Default::default()
        };
        RegisterClassExW(&wc);

        // Centraliza no monitor principal (onde o mouse estiver).
        let mut cur = POINT::default();
        let _ = GetCursorPos(&mut cur);
        let hmon = MonitorFromPoint(cur, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = windows::Win32::Graphics::Gdi::MONITORINFO { cbSize: std::mem::size_of::<windows::Win32::Graphics::Gdi::MONITORINFO>() as u32, ..Default::default() };
        let _ = windows::Win32::Graphics::Gdi::GetMonitorInfoW(hmon, &mut mi);
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(hmon, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let scale = dpi_x as f32 / 96.0;
        let (w, h) = window_px(scale);
        let work = mi.rcWork;
        let selftest = std::env::var_os("VITRAL_SETUP_TESTE").is_some();
        let mut x = work.left + ((work.right - work.left) - w) / 2;
        let mut y = work.top + ((work.bottom - work.top) - h) / 2;
        if selftest {
            // Teste automático: fora da tela, sem botão na barra, fecha sozinho.
            (x, y) = (-20000, -20000);
        }

        let title = match mode {
            Mode::Uninstall => tr("Desinstalar o Vitral").into_owned(),
            _ => tr("Instalar o Vitral").into_owned(),
        };
        let hwnd = match CreateWindowExW(
            if selftest { WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE } else { WS_EX_NOREDIRECTIONBITMAP | WS_EX_APPWINDOW },
            w!("VitralSetup"),
            &HSTRING::from(title),
            WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(hinst.into()),
            None,
        ) {
            Ok(h) => h,
            Err(e) => {
                log::error!("janela: {e}");
                return 1;
            }
        };
        // Sem os cantos arredondados do Windows 11 (o cartão já tem os nossos).
        let pref: u32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const _, 4);
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;

        let gfx = (|| -> windows_core::Result<(Gpu, Surface, GlassRenderer, Kit, Scene)> {
            let gpu = Gpu::for_monitor(hmon)?;
            let (w, h) = window_px(scale);
            let surface = Surface::new(&gpu, hwnd, w as u32, h as u32)?;
            let glass = GlassRenderer::new(&gpu)?;
            let kit = Kit::new(&gpu)?;
            let scene = Scene::new(&gpu, w as u32, h as u32)?;
            Ok((gpu, surface, glass, kit, scene))
        })();
        let (gpu, surface, glass, kit, scene) = match gfx {
            Ok(g) => g,
            Err(e) => {
                log::error!("vídeo: {e}");
                let _ = DestroyWindow(hwnd);
                return 1;
            }
        };
        let mut a = Box::new(App {
            ui: Ui::new(mode, dir, opts),
            hwnd,
            scale,
            gpu,
            surface,
            glass,
            kit,
            scene,
            last: Instant::now(),
            worker_busy: false,
            close_after: false,
            picking: false,
        });
        APP = Some(&mut *a as *mut App);
        a.frame();
        if selftest {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
        let started = Instant::now();
        let mut frames = 0u32;

        let mut msg = MSG::default();
        'outer: loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    break 'outer;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if IsIconic(hwnd).as_bool() {
                let _ = WaitMessage();
                a.last = Instant::now();
                continue;
            }
            let waitable = a.surface.waitable();
            let _ = windows::Win32::System::Threading::WaitForSingleObjectEx(waitable, 100, true);
            a.frame();
            frames += 1;
            if selftest && started.elapsed().as_secs_f32() > 2.0 {
                log::info!("teste da janela: {frames} quadros em {:.1} s", started.elapsed().as_secs_f32());
                let _ = DestroyWindow(hwnd);
            }
            if a.close_after && !a.worker_busy {
                let _ = DestroyWindow(hwnd);
            }
        }
        APP = None;
        0
    }
}

// ---------------- modo foto (para revisar o visual sem abrir janela) ----------------

/// Desenha cada tela num PNG em `dir` (escala 1,5; animações já paradas).
pub fn photos(out: &std::path::Path, dir: PathBuf) -> windows_core::Result<()> {
    let _ = std::fs::create_dir_all(out);
    let scale = 1.5f32;
    let gpu = Gpu::for_monitor(unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) })?;
    let mut glass = GlassRenderer::new(&gpu)?;
    let kit = Kit::new(&gpu)?;
    let (w, h) = window_px(scale);
    let (w, h) = (w as u32, h as u32);
    let scene = Scene::new(&gpu, w, h)?;
    let (tex, bmp) = make_scene(&gpu, w, h, false)?;
    let mut rtv = None;
    unsafe { gpu.device.CreateRenderTargetView(&tex, None, Some(&mut rtv))? };
    let rtv = rtv.unwrap();
    let target = Target { rtv: &rtv, bmp: &bmp, w, h };
    let opts = Options { autostart: true, desktop: false, wipe_settings: false };
    let shots: [(&str, Mode, Page, Step, Option<(f32, f32)>); 13] = [
        ("1-instalar", Mode::Install, Page::Welcome, Step::Closing, Some((CW / 2.0 + 60.0, 380.0))),
        ("2-atualizar", Mode::Update, Page::Welcome, Step::Closing, None),
        ("3-instalando", Mode::Install, Page::Working, Step::Copying, None),
        ("4-pronto", Mode::Install, Page::Done, Step::Done, Some((CW / 2.0 - 120.0, 385.0))),
        ("5-erro", Mode::Install, Page::Failed(Failure::StillRunning), Step::Closing, None),
        ("6-desinstalar", Mode::Uninstall, Page::Welcome, Step::Closing, None),
        ("7-removido", Mode::Uninstall, Page::Done, Step::Done, None),
        ("8-avancada", Mode::Install, Page::Custom, Step::Closing, None),
        ("9-outra-pasta", Mode::Install, Page::Custom, Step::Closing, Some((CW / 2.0 + 180.0, 240.0))),
        ("10-recusada", Mode::Install, Page::Custom, Step::Closing, None),
        ("11-mudar", Mode::Update, Page::Custom, Step::Closing, None),
        ("12-outra-pasta-inicio", Mode::Install, Page::Welcome, Step::Closing, Some((CW / 2.0, 456.0))),
        ("13-erro-pasta", Mode::Install, Page::Failed(Failure::Folder(Problem::Space)), Step::Closing, None),
    ];
    for (name, mode, page, step, cursor) in shots {
        let mut ui = Ui::new(mode, dir.clone(), opts);
        ui.was = None;
        ui.set_page(page);
        if page == Page::Custom {
            (ui.free, ui.refused) = (Some(110 << 30), None);
        }
        let n: u32 = name.split('-').next().and_then(|n| n.parse().ok()).unwrap_or(0);
        if matches!(n, 9 | 11 | 12) {
            ui.dir = PathBuf::from("D:\\Programas e ferramentas\\Coisas do dia a dia\\Utilitários\\Vitral");
        }
        if n == 10 {
            ui.refused = Some(Problem::Denied);
            ui.focus = Some(Hit::Pick);
        }
        if n == 11 {
            ui.was = Some(install::default_dir());
        }
        ui.step = step;
        ui.cursor = cursor;
        for _ in 0..180 {
            ui.tick(1.0 / 60.0);
        }
        ui.draw(&gpu, &mut glass, &kit, &scene, &target, scale)?;
        save_png(&gpu, &tex, w, h, &out.join(format!("{name}.png")))?;
    }
    Ok(())
}

fn save_png(gpu: &Gpu, tex: &ID3D11Texture2D, w: u32, h: u32, path: &std::path::Path) -> windows_core::Result<()> {
    unsafe {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: w,
            Height: h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };
        let mut staging = None;
        gpu.device.CreateTexture2D(&desc, None, Some(&mut staging))?;
        let staging = staging.unwrap();
        gpu.context.CopyResource(&staging, tex);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        gpu.context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        for y in 0..h as usize {
            let src = std::slice::from_raw_parts((map.pData as *const u8).add(y * map.RowPitch as usize), (w * 4) as usize);
            pixels[y * (w * 4) as usize..(y + 1) * (w * 4) as usize].copy_from_slice(src);
        }
        gpu.context.Unmap(&staging, 0);

        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = wic.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppPBGRA, w * 4, &pixels)?;
        let stream = wic.CreateStream()?;
        stream.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)?;
        let enc = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        enc.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        enc.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.unwrap();
        frame.Initialize(None)?;
        frame.SetSize(w, h)?;
        let mut fmt = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut fmt)?;
        let conv = wic.CreateFormatConverter()?;
        conv.Initialize(&bitmap, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        frame.WriteSource(&conv, std::ptr::null())?;
        frame.Commit()?;
        enc.Commit()?;
    }
    Ok(())
}
