//! Renderizador nativo do Vitral.
//!
//! - [`Gpu`]: dispositivo Direct3D 11 + Direct2D na placa de vídeo dona de um monitor.
//! - [`Surface`]: janela desenhada via DirectComposition (swapchain com transparência).

mod gpu;
mod surface;

pub use gpu::{DeviceLock, Gpu, GpuMemory, SendCom};
pub use surface::Surface;

/// Converte texto Rust em UTF-16 para as APIs do Windows.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
