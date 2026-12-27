//! Sinais do sistema que a ilha mostra.

pub mod audio;
pub mod btdevices;
pub mod devports;
pub mod brightness;
pub mod device;
pub mod fps;
pub mod gpu;
pub mod mic;
pub mod network;
pub mod privacy;
pub mod radios;
pub mod stats;
pub mod volume;
pub mod wlan;

use windows::Win32::UI::WindowsAndMessaging::WM_APP;

/// Volume mudou: `wparam` = volume × 1000, `lparam` = 1 se mudo.
pub const WM_APP_VOLUME: u32 = WM_APP + 3;
/// O dispositivo de som padrão mudou (reconectar o volume).
pub const WM_APP_AUDIO_DEVICE: u32 = WM_APP + 4;
/// Câmera/microfone: chame [`privacy::PrivacyWatcher::state`].
pub const WM_APP_PRIVACY: u32 = WM_APP + 5;
/// A rede mudou: chame [`network::NetworkWatcher::state`].
pub const WM_APP_NETWORK: u32 = WM_APP + 7;
