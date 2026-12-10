//! Vidro Líquido do Vitral.
//!
//! - [`capture`]: captura da tela atrás das nossas janelas (Desktop Duplication
//!   no Windows 10, Windows.Graphics.Capture no Windows 11).
//! - [`GlassRenderer`]: reduz, desfoca e compõe o vidro com shaders próprios.

pub mod capture;
mod params;
mod renderer;

pub use params::{GlassParams, Light, Quality};
pub use renderer::{GlassRenderer, ShapeRect};

/// Mensagem enviada à janela quando chega um quadro novo relevante da captura.
pub const WM_APP_CAPTURE: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 1;
