//! Captura do que está atrás das nossas janelas.
//!
//! Cada backend mantém um "espelho" (textura do tamanho do monitor) atualizado
//! na GPU e avisa a janela (mensagem [`crate::WM_APP_CAPTURE`]) quando mudou
//! algo dentro das regiões que nos interessam.

mod dda;
mod wgc;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Direct3D11::{ID3D11ShaderResourceView, ID3D11Texture2D};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use vitral_render::{Gpu, SendCom};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendKind {
    /// DXGI Desktop Duplication (Windows 10; sem borda amarela).
    Dda,
    /// Windows.Graphics.Capture (Windows 11 sem borda; no 10 mostra borda amarela).
    Wgc,
}

impl BackendKind {
    pub fn label(self) -> &'static str {
        match self {
            BackendKind::Dda => "Desktop Duplication",
            BackendKind::Wgc => "Graphics.Capture",
        }
    }

    /// Escolha automática pela versão do Windows.
    pub fn auto() -> Self {
        if vitral_core::winver::get().is_win11() { BackendKind::Wgc } else { BackendKind::Dda }
    }
}

/// Rotação do monitor em relação ao espelho.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Rotation {
    #[default]
    R0,
    R90,
    R180,
    R270,
}

/// Como converter coordenadas da área de trabalho em coordenadas do espelho.
#[derive(Clone, Copy, Debug, Default)]
pub struct MirrorMapping {
    /// Retângulo do monitor na área de trabalho (px físicos).
    pub monitor: RECT,
    pub mirror_w: u32,
    pub mirror_h: u32,
    pub rotation: Rotation,
}

impl MirrorMapping {
    fn desk_w(&self) -> f32 {
        (self.monitor.right - self.monitor.left) as f32
    }
    fn desk_h(&self) -> f32 {
        (self.monitor.bottom - self.monitor.top) as f32
    }

    /// Ponto da área de trabalho (relativo ao monitor) → texel do espelho.
    pub fn to_mirror(&self, x: f32, y: f32) -> (f32, f32) {
        match self.rotation {
            Rotation::R0 => (x, y),
            Rotation::R90 => (y, self.desk_w() - x),
            Rotation::R180 => (self.desk_w() - x, self.desk_h() - y),
            Rotation::R270 => (self.desk_h() - y, x),
        }
    }

    /// Transformação usada pelo shader de extração: uv do destino (0..1) → uv do espelho.
    /// `region` em coordenadas da área de trabalho.
    pub fn uv_transform(&self, region: RECT) -> ([f32; 2], [f32; 2], [f32; 2]) {
        let x0 = (region.left - self.monitor.left) as f32;
        let y0 = (region.top - self.monitor.top) as f32;
        let w = (region.right - region.left) as f32;
        let h = (region.bottom - region.top) as f32;
        let mw = self.mirror_w.max(1) as f32;
        let mh = self.mirror_h.max(1) as f32;
        let p0 = self.to_mirror(x0, y0);
        let px = self.to_mirror(x0 + w, y0);
        let py = self.to_mirror(x0, y0 + h);
        (
            [p0.0 / mw, p0.1 / mh],
            [(px.0 - p0.0) / mw, (px.1 - p0.1) / mh],
            [(py.0 - p0.0) / mw, (py.1 - p0.1) / mh],
        )
    }

    /// Retângulo da área de trabalho → retângulo no espelho.
    pub fn rect_to_mirror(&self, r: RECT) -> RECT {
        let ox = self.monitor.left;
        let oy = self.monitor.top;
        let a = self.to_mirror((r.left - ox) as f32, (r.top - oy) as f32);
        let b = self.to_mirror((r.right - ox) as f32, (r.bottom - oy) as f32);
        RECT {
            left: a.0.min(b.0) as i32,
            top: a.1.min(b.1) as i32,
            right: a.0.max(b.0) as i32,
            bottom: a.1.max(b.1) as i32,
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CaptureStats {
    /// Quadros recebidos do Windows.
    pub frames: u64,
    /// Quadros que mudaram algo atrás das nossas janelas.
    pub relevant: u64,
    /// Quadros ignorados porque a mudança era só a nossa própria janela.
    pub self_skipped: u64,
}

/// Estado compartilhado entre a thread de captura e a thread da interface.
pub(crate) struct Shared {
    pub hwnd: isize,
    pub pending: AtomicBool,
    pub stop: AtomicBool,
    pub frames: AtomicU64,
    pub relevant: AtomicU64,
    pub self_skipped: AtomicU64,
    /// Regiões de interesse em coordenadas da área de trabalho.
    pub regions: Mutex<Vec<RECT>>,
    pub mirror: Mutex<Option<Mirror>>,
    /// Quando a nossa janela apresentou um quadro pela última vez (ms de [`now_ms`]).
    pub last_present_ms: AtomicU64,
    /// Há um quadro nosso cujo eco na captura ainda não chegou.
    pub self_pending: AtomicBool,
    /// Quais regiões (bit = posição na lista) mudaram desde o último aviso.
    pub touched: AtomicU64,
}

/// Tempo depois de um quadro nosso em que uma mudança só dentro da nossa
/// janela é tratada como "fomos nós" (a captura não mostra a janela, mas a
/// Desktop Duplication ainda marca a área como alterada).
pub(crate) const SELF_PRESENT_MS: u64 = 120;

/// Relógio monotônico em milissegundos.
pub(crate) fn now_ms() -> u64 {
    use std::sync::OnceLock;
    use std::time::Instant;
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1_000_000
}

pub(crate) struct Mirror {
    pub tex: SendCom<ID3D11Texture2D>,
    pub srv: SendCom<ID3D11ShaderResourceView>,
    pub mapping: MirrorMapping,
}

impl Shared {
    fn new(hwnd: HWND) -> Arc<Self> {
        Arc::new(Self {
            hwnd: hwnd.0 as isize,
            pending: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            frames: AtomicU64::new(0),
            relevant: AtomicU64::new(0),
            self_skipped: AtomicU64::new(0),
            regions: Mutex::new(Vec::new()),
            mirror: Mutex::new(None),
            last_present_ms: AtomicU64::new(0),
            self_pending: AtomicBool::new(false),
            touched: AtomicU64::new(0),
        })
    }

    /// Avisa a janela (no máximo uma mensagem pendente por vez).
    pub fn notify(&self) {
        self.relevant.fetch_add(1, Relaxed);
        if !self.pending.swap(true, Relaxed) {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    crate::WM_APP_CAPTURE,
                    WPARAM(0),
                    LPARAM(0),
                );
            }
        }
    }

    /// O retângulo `r` (coordenadas do espelho) está inteiro dentro de uma região
    /// de interesse e acabamos de apresentar um quadro? Então a mudança é nossa.
    pub fn is_self_change(&self, r: &RECT, mapping: &MirrorMapping) -> bool {
        if !self.echo_expected() {
            return false;
        }
        // O Windows junta num retângulo só o que várias janelas nossas desenharam juntas
        // (ex.: barra superior + ilha). Vale o retângulo que envolve as regiões que ele cruza.
        let regions = self.regions.lock().unwrap();
        let mut bbox: Option<RECT> = None;
        for reg in regions.iter() {
            let m = mapping.rect_to_mirror(*reg);
            if m.left < r.right && r.left < m.right && m.top < r.bottom && r.top < m.bottom {
                bbox = Some(match bbox {
                    None => m,
                    Some(b) => RECT { left: b.left.min(m.left), top: b.top.min(m.top), right: b.right.max(m.right), bottom: b.bottom.max(m.bottom) },
                });
            }
        }
        bbox.is_some_and(|m| r.left >= m.left && r.top >= m.top && r.right <= m.right && r.bottom <= m.bottom)
    }

    /// Esperamos o eco de um quadro nosso (apresentado há pouco e ainda não visto)?
    pub fn echo_expected(&self) -> bool {
        self.self_pending.load(Relaxed)
            && now_ms().saturating_sub(self.last_present_ms.load(Relaxed)) <= SELF_PRESENT_MS
    }

    /// Apresentamos um quadro há no máximo `ms` milissegundos?
    pub fn recently_presented(&self, ms: u64) -> bool {
        now_ms().saturating_sub(self.last_present_ms.load(Relaxed)) <= ms
    }


    /// Marca as regiões que o retângulo `r` cruza (todas, se não há lista).
    pub fn mark_touched(&self, r: &RECT, mapping: &MirrorMapping) {
        let regions = self.regions.lock().unwrap();
        if regions.is_empty() {
            self.touched.store(u64::MAX, Relaxed);
            return;
        }
        let mut bits = 0u64;
        for (i, reg) in regions.iter().enumerate().take(64) {
            let m = mapping.rect_to_mirror(*reg);
            if m.left < r.right && r.left < m.right && m.top < r.bottom && r.top < m.bottom {
                bits |= 1 << i;
            }
        }
        self.touched.fetch_or(bits, Relaxed);
    }

    /// Alguma região de interesse cruza o retângulo `r` (coordenadas do espelho)?
    pub fn touches(&self, r: &RECT, mapping: &MirrorMapping) -> bool {
        let regions = self.regions.lock().unwrap();
        regions.iter().any(|reg| {
            let m = mapping.rect_to_mirror(*reg);
            m.left < r.right && r.left < m.right && m.top < r.bottom && r.top < m.bottom
        })
    }
}

/// Captura ativa de um monitor.
pub struct Capture {
    kind: BackendKind,
    shared: Arc<Shared>,
    backend: Backend,
}

enum Backend {
    Dda(dda::DdaCapture),
    Wgc(wgc::WgcCapture),
}

impl Capture {
    /// Começa a capturar o monitor `hmon`, avisando a janela `hwnd`.
    pub fn start(kind: BackendKind, gpu: &Gpu, hmon: HMONITOR, hwnd: HWND) -> windows_core::Result<Self> {
        let shared = Shared::new(hwnd);
        let backend = match kind {
            BackendKind::Dda => Backend::Dda(dda::DdaCapture::start(gpu, hmon, shared.clone())?),
            BackendKind::Wgc => Backend::Wgc(wgc::WgcCapture::start(gpu, hmon, shared.clone())?),
        };
        log::info!("captura iniciada: {}", kind.label());
        Ok(Self { kind, shared, backend })
    }

    pub fn kind(&self) -> BackendKind {
        self.kind
    }

    /// Informa quais regiões (área de trabalho) nos interessam.
    pub fn set_regions(&self, regions: &[RECT]) {
        *self.shared.regions.lock().unwrap() = regions.to_vec();
    }

    /// A janela acabou de apresentar um quadro (evita que a captura reaja a nós mesmos).
    pub fn note_present(&self) {
        self.shared.last_present_ms.store(now_ms(), Relaxed);
        self.shared.self_pending.store(true, Relaxed);
    }

    /// Chamado pela janela ao tratar [`crate::WM_APP_CAPTURE`].
    pub fn acknowledge(&self) {
        self.shared.pending.store(false, Relaxed);
    }

    /// Quais regiões (bit = posição na lista de [`Capture::set_regions`]) mudaram desde a
    /// última chamada. Todas, se a captura não sabe dizer.
    pub fn take_touched(&self) -> u64 {
        match self.shared.touched.swap(0, Relaxed) {
            0 => u64::MAX,
            b => b,
        }
    }

    /// Espelho atual (None até chegar o primeiro quadro).
    pub fn mirror(&self) -> Option<(ID3D11ShaderResourceView, MirrorMapping)> {
        let m = self.shared.mirror.lock().unwrap();
        m.as_ref().map(|m| (m.srv.0.clone(), m.mapping))
    }

    pub fn stats(&self) -> CaptureStats {
        CaptureStats {
            frames: self.shared.frames.load(Relaxed),
            relevant: self.shared.relevant.load(Relaxed),
            self_skipped: self.shared.self_skipped.load(Relaxed),
        }
    }

    /// Bytes de GPU do espelho.
    pub fn mirror_bytes(&self) -> i64 {
        let m = self.shared.mirror.lock().unwrap();
        m.as_ref().map(|m| m.mapping.mirror_w as i64 * m.mapping.mirror_h as i64 * 4).unwrap_or(0)
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        match &mut self.backend {
            Backend::Dda(d) => d.stop(),
            Backend::Wgc(w) => w.stop(),
        }
        // Tira o espelho da trava antes de soltá-lo: soltar textura pega a trava do D3D,
        // e a ordem tem de ser sempre D3D → espelho (nunca o contrário).
        let old = self.shared.mirror.lock().unwrap().take();
        drop(old);
        log::info!("captura parada: {}", self.kind.label());
    }
}

/// Cria a textura espelho com o mesmo formato do quadro capturado.
pub(crate) fn create_mirror(
    gpu_device: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
    like: &ID3D11Texture2D,
    mapping: MirrorMapping,
) -> windows_core::Result<Mirror> {
    use windows::Win32::Graphics::Direct3D11::*;
    unsafe {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        like.GetDesc(&mut desc);
        desc.Usage = D3D11_USAGE_DEFAULT;
        desc.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
        desc.CPUAccessFlags = 0;
        desc.MiscFlags = 0;
        desc.MipLevels = 1;
        desc.ArraySize = 1;
        let mut tex = None;
        gpu_device.CreateTexture2D(&desc, None, Some(&mut tex))?;
        let tex = tex.unwrap();
        let mut srv = None;
        gpu_device.CreateShaderResourceView(&tex, None, Some(&mut srv))?;
        let mapping = MirrorMapping { mirror_w: desc.Width, mirror_h: desc.Height, ..mapping };
        Ok(Mirror { tex: SendCom(tex), srv: SendCom(srv.unwrap()), mapping })
    }
}
