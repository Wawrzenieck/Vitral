//! Prévia rápida: mostra a imagem, o PDF ou o vídeo selecionado no Explorer numa janela de
//! vidro, sem abrir programa nenhum. Abre pelo atalho (Ctrl+Alt+P).
//!
//! Imagens: a imagem inteira (WIC). PDF e vídeo: a miniatura grande que o próprio Windows faz
//! (primeira página, um quadro do vídeo). Nada é injetado no Explorer; fechada, não gasta nada.
//! Teclado: setas trocam de arquivo, Enter abre no programa padrão, Esc ou Espaço fecham.

use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Instant;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::{D2D1_ROUNDED_RECT, ID2D1Bitmap1};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Matrix3x2;

use vitral_glass::capture::Capture;
use vitral_glass::{Quality, ShapeRect};
use vitral_render::Gpu;

use crate::draw::{Ctx, rect};
use crate::glasswin::{GlassWin, panel_params};
use crate::text;

const TIMER: usize = 1;
/// Margem em volta da imagem e altura da faixa do nome (pixels lógicos).
const PAD: f32 = 14.0;
const INFO_H: f32 = 40.0;
/// Tamanho mínimo da janela (arquivos sem prévia mostram o ícone).
const MIN_W: f32 = 360.0;
const MIN_H: f32 = 220.0;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Image,
    Video,
    Pdf,
    Other,
}

fn kind_of(p: &std::path::Path) -> Kind {
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "bmp" | "gif" | "tif" | "tiff" | "ico" | "webp" | "heic" | "jxr" | "dds" => Kind::Image,
        "mp4" | "mkv" | "mov" | "avi" | "wmv" | "webm" | "m4v" | "mpg" | "mpeg" | "3gp" => Kind::Video,
        "pdf" => Kind::Pdf,
        _ => Kind::Other,
    }
}

struct Look {
    win: GlassWin,
    gpu_scale: f32,
    files: Vec<PathBuf>,
    index: usize,
    bmp: Option<ID2D1Bitmap1>,
    /// Tamanho da imagem (pixels) e tamanho do arquivo (texto).
    img: (f32, f32),
    info: String,
    kind: Kind,
    opened: Instant,
    dirty: bool,
    owner: HWND,
    prints: bool,
}

thread_local! {
    static OPEN: RefCell<Option<Look>> = const { RefCell::new(None) };
}

fn size_text(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1073741824.0 {
        format!("{:.1} GB", b / 1073741824.0)
    } else if b >= 1048576.0 {
        format!("{:.1} MB", b / 1048576.0)
    } else {
        format!("{:.0} KB", (b / 1024.0).max(1.0))
    }
}

/// Carrega a prévia do arquivo (lado maior até `max_px`).
fn load(gpu: &Gpu, path: &std::path::Path, max_px: u32) -> (Option<ID2D1Bitmap1>, Kind) {
    let kind = kind_of(path);
    let s = path.to_string_lossy();
    let bmp = match kind {
        Kind::Image => crate::apps::load_image_fit(gpu, path, max_px).or_else(|| crate::apps::load_shell_preview(gpu, &s, 1024)),
        Kind::Video | Kind::Pdf => crate::apps::load_shell_preview(gpu, &s, 1024),
        Kind::Other => crate::apps::load_shell_preview(gpu, &s, 1024),
    };
    let bmp = bmp.or_else(|| crate::apps::load_custom_icon(gpu, &s, 256));
    (bmp, kind)
}

/// Abre a prévia dos arquivos (o primeiro aparece; as setas passam para os outros).
pub fn open(gpu: &Gpu, owner: HWND, prints: bool, files: Vec<PathBuf>) -> windows_core::Result<()> {
    close();
    let files: Vec<PathBuf> = files.into_iter().filter(|f| f.is_file()).collect();
    if files.is_empty() {
        return Ok(());
    }
    let mut c = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut c);
    }
    let hmon = unsafe { MonitorFromPoint(c, MONITOR_DEFAULTTONEAREST) };
    let s = crate::sys::monitor_scale(hmon);
    let mut params = panel_params(22.0);
    params.tint = [0.03, 0.035, 0.05, 0.62];
    let win = GlassWin::new(gpu, RECT { left: c.x, top: c.y, right: c.x + 10, bottom: c.y + 10 }, s, true, prints, params)?;
    let mut look = Look {
        win,
        gpu_scale: s,
        files,
        index: 0,
        bmp: None,
        img: (0.0, 0.0),
        info: String::new(),
        kind: Kind::Other,
        opened: Instant::now(),
        dirty: true,
        owner,
        prints,
    };
    look.show_file(gpu, hmon)?;
    look.win.show(true);
    unsafe {
        let _ = SetForegroundWindow(look.win.hwnd);
        let _ = SetFocus(Some(look.win.hwnd));
        SetTimer(Some(look.win.hwnd), TIMER, 16, None);
    }
    log::info!("prévia rápida: {} arquivo(s)", look.files.len());
    OPEN.with(|o| *o.borrow_mut() = Some(look));
    Ok(())
}

impl Look {
    /// Carrega o arquivo atual e ajusta a janela ao tamanho da imagem.
    fn show_file(&mut self, gpu: &Gpu, hmon: windows::Win32::Graphics::Gdi::HMONITOR) -> windows_core::Result<()> {
        let path = self.files[self.index].clone();
        let work = crate::sys::monitor_info(hmon).rcWork;
        let s = self.gpu_scale;
        let (aw, ah) = ((work.right - work.left) as f32, (work.bottom - work.top) as f32);
        let max_w = aw * 0.78 - 2.0 * PAD * s;
        let max_h = ah * 0.80 - (2.0 * PAD + INFO_H) * s;
        let (bmp, kind) = load(gpu, &path, max_w.max(max_h) as u32);
        let (iw, ih) = bmp.as_ref().map(|b| unsafe { b.GetPixelSize() }).map(|z| (z.width as f32, z.height as f32)).unwrap_or((0.0, 0.0));
        // Cabe na tela sem passar do tamanho real (imagem pequena fica pequena).
        let k = if iw > 0.0 { (max_w / iw).min(max_h / ih).min(if kind == Kind::Image { 1.0 } else { 2.0 }) } else { 1.0 };
        let (dw, dh) = (iw * k, ih * k);
        let w = (dw + 2.0 * PAD * s).max(MIN_W * s);
        let h = (dh + (2.0 * PAD + INFO_H) * s).max(MIN_H * s);
        let left = work.left + ((aw - w) / 2.0) as i32;
        let top = work.top + ((ah - h) / 2.0) as i32;
        self.win.move_to(gpu, RECT { left, top, right: left + w as i32, bottom: top + h as i32 })?;
        self.win.bg_dirty = true;
        let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        let mut info = size_text(bytes);
        if kind == Kind::Image && iw > 0.0 {
            // Tamanho real da imagem (a prévia pode estar reduzida).
            if let Some((rw, rh)) = image_size(&path) {
                info = format!("{rw} × {rh}  ·  {info}");
            }
        }
        if self.files.len() > 1 {
            info = format!("{} / {}  ·  {info}", self.index + 1, self.files.len());
        }
        self.bmp = bmp;
        self.img = (dw, dh);
        self.kind = kind;
        self.info = info;
        self.opened = Instant::now();
        self.dirty = true;
        Ok(())
    }

    fn frame(&mut self, gpu: &Gpu, capture: Option<&Capture>, quality: Quality) -> windows_core::Result<()> {
        let s = self.win.scale;
        let (wp, hp) = self.win.size_px();
        let shape = ShapeRect { x: 0.0, y: 0.0, w: wp, h: hp };
        let t = (self.opened.elapsed().as_secs_f32() / 0.20).min(1.0);
        let k = if crate::appearance::reduced_motion() { 1.0 } else { 1.0 - (1.0 - t).powi(3) };
        self.dirty = k < 1.0;
        let (dw, dh) = self.img;
        let bmp = self.bmp.clone();
        let name = self.files[self.index].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let info = self.info.clone();
        let kind = self.kind;
        self.win.draw(gpu, capture, quality, shape, None, |c0: &Ctx| {
            let c = Ctx { d2d: c0.d2d, brush: c0.brush, fonts: c0.fonts, scale: c0.scale, alpha: k };
            let c = &c;
            let area_h = hp - (PAD + INFO_H) * s;
            // A imagem entra crescendo de leve (96% → 100%).
            let grow = 0.96 + 0.04 * k;
            let (iw, ih) = (dw * grow, dh * grow);
            let (x, y) = ((wp - iw) / 2.0, PAD * s + (area_h - PAD * s - ih) / 2.0);
            if let Some(b) = &bmp {
                unsafe {
                    if let Ok(brush) = c.d2d.CreateBitmapBrush(b, None, None) {
                        let sz = b.GetPixelSize();
                        let (sx, sy) = (iw / sz.width.max(1) as f32, ih / sz.height.max(1) as f32);
                        brush.SetTransform(&Matrix3x2 { m11: sx, m12: 0.0, m21: 0.0, m22: sy, m31: x, m32: y });
                        brush.SetOpacity(k);
                        let r = D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: x, top: y, right: x + iw, bottom: y + ih }, radiusX: 12.0 * s, radiusY: 12.0 * s };
                        c.d2d.FillRoundedRectangle(&r, &brush);
                    }
                }
                // Vídeo: um botão de play no meio (Enter abre o vídeo).
                if kind == Kind::Video {
                    let (cx, cy, r) = (x + iw / 2.0, y + ih / 2.0, 30.0 * s);
                    c.color(0.0, 0.0, 0.02, 0.45);
                    unsafe {
                        c.d2d.FillEllipse(
                            &windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE { point: windows_numerics::Vector2 { x: cx, y: cy }, radiusX: r, radiusY: r },
                            c.brush,
                        );
                    }
                    c.color(1.0, 1.0, 1.0, 0.95);
                    text::draw(c.d2d, &c.fonts.icon_big, c.brush, "\u{E768}", rect(cx - r, cy - r, 2.0 * r, 2.0 * r));
                }
            } else {
                c.white(0.6);
                text::draw(c.d2d, &c.fonts.body_center, c.brush, "Sem prévia para este arquivo.", rect(0.0, 0.0, wp, area_h));
            }
            let row = rect(PAD * s, hp - INFO_H * s, wp - 2.0 * PAD * s, INFO_H * s - 6.0 * s);
            c.white(0.95);
            text::draw(c.d2d, &c.fonts.title, c.brush, &name, D2D_RECT_F { right: row.right - 230.0 * s, ..row });
            c.white(0.6);
            text::draw(c.d2d, &c.fonts.body_right, c.brush, &info, D2D_RECT_F { left: row.right - 226.0 * s, ..row });
        })
    }

    /// (resposta, fechar)
    fn handle(&mut self, msg: u32, wp: WPARAM, gpu: Option<&Gpu>) -> (Option<LRESULT>, bool) {
        match msg {
            WM_MOUSEACTIVATE => (Some(LRESULT(MA_ACTIVATE as isize)), false),
            WM_ACTIVATE => {
                let inactive = (wp.0 & 0xffff) as u32 == WA_INACTIVE;
                (None, inactive && self.opened.elapsed().as_millis() > 250)
            }
            WM_TIMER if wp.0 == TIMER => {
                if self.dirty {
                    unsafe {
                        let _ = PostMessageW(Some(self.owner), WM_NULL, WPARAM(0), LPARAM(0));
                    }
                }
                (Some(LRESULT(0)), false)
            }
            WM_KEYDOWN => {
                let n = self.files.len();
                match wp.0 as u16 {
                    0x1B | 0x20 => (Some(LRESULT(0)), true),
                    0x0D => {
                        crate::apps::launch(&self.files[self.index].to_string_lossy());
                        (Some(LRESULT(0)), true)
                    }
                    0x25 | 0x27 | 0x26 | 0x28 if n > 1 => {
                        let back = matches!(wp.0 as u16, 0x25 | 0x26);
                        self.index = if back { (self.index + n - 1) % n } else { (self.index + 1) % n };
                        if let Some(g) = gpu {
                            let hmon = unsafe { windows::Win32::Graphics::Gdi::MonitorFromWindow(self.win.hwnd, MONITOR_DEFAULTTONEAREST) };
                            if let Err(e) = self.show_file(g, hmon) {
                                log::warn!("prévia rápida: não deu para trocar de arquivo ({e})");
                            }
                        }
                        (Some(LRESULT(0)), false)
                    }
                    _ => (Some(LRESULT(0)), false),
                }
            }
            WM_LBUTTONDBLCLK | WM_MBUTTONUP => {
                crate::apps::launch(&self.files[self.index].to_string_lossy());
                (Some(LRESULT(0)), true)
            }
            _ => (None, false),
        }
    }
}

/// Largura e altura reais da imagem (sem decodificar os pixels).
pub(crate) fn image_size(path: &std::path::Path) -> Option<(u32, u32)> {
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = wic.CreateDecoderFromFilename(&windows_core::HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        dec.GetFrame(0).ok()?.GetSize(&mut w, &mut h).ok()?;
        Some((w, h))
    }
}

pub fn close() {
    let l = OPEN.with(|o| o.try_borrow_mut().ok().and_then(|mut g| g.take()));
    if let Some(l) = &l {
        unsafe {
            let _ = KillTimer(Some(l.win.hwnd), TIMER);
        }
    }
    if let Some(l) = l {
        crate::fadeout::push(l.win, 0.5, 0.5);
    }
}

pub fn is_open() -> bool {
    OPEN.with(|o| o.try_borrow().map(|g| g.is_some()).unwrap_or(true))
}

pub fn hwnd() -> Option<HWND> {
    OPEN.with(|o| o.try_borrow().ok().and_then(|g| g.as_ref().map(|l| l.win.hwnd)))
}

pub fn dirty() -> bool {
    OPEN.with(|o| o.try_borrow().ok().is_some_and(|g| g.as_ref().is_some_and(|l| l.dirty)))
}

fn with(f: impl FnOnce(&mut Look)) {
    OPEN.with(|o| {
        if let Ok(mut g) = o.try_borrow_mut() {
            if let Some(l) = g.as_mut() {
                f(l);
            }
        }
    });
}

pub fn invalidate() {
    with(|l| l.dirty = true);
}

pub fn frame(gpu: &Gpu, capture: Option<&Capture>, quality: Quality) {
    let failed = OPEN.with(|o| {
        let Ok(mut g) = o.try_borrow_mut() else { return false };
        let Some(l) = g.as_mut() else { return false };
        if !l.dirty {
            return false;
        }
        let _ = l.prints;
        match l.frame(gpu, capture, quality) {
            Ok(()) => false,
            Err(e) => {
                log::warn!("prévia rápida: erro ao desenhar ({e})");
                true
            }
        }
    });
    if failed {
        close();
    }
}

/// Mensagens da janela. `None`: o Windows trata. `gpu` serve para trocar de arquivo pelas setas.
pub fn handle(msg: u32, wp: WPARAM, gpu: Option<&Gpu>) -> Option<LRESULT> {
    let mut want_close = false;
    let r = OPEN.with(|o| {
        let Ok(mut g) = o.try_borrow_mut() else { return None };
        let l = g.as_mut()?;
        let (r, c) = l.handle(msg, wp, gpu);
        want_close = c;
        r
    });
    if want_close {
        close();
        return Some(LRESULT(0));
    }
    r
}
