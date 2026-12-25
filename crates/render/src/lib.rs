//! Renderizador nativo do Vitral.
//!
//! - [`Gpu`]: dispositivo Direct3D 11 + Direct2D na placa de vídeo dona de um monitor.
//! - [`Backdrop`]: fundo desfocado pelo próprio Windows, atrás do nosso desenho.
//! - [`Surface`]: janela desenhada via DirectComposition (swapchain com transparência).

mod backdrop;
mod gpu;
mod surface;

pub use backdrop::{Backdrop, backdrop_release, transparency_on};
pub use gpu::{DeviceLock, Gpu, GpuMemory, SendCom};
pub use surface::Surface;

/// Converte texto Rust em UTF-16 para as APIs do Windows.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
