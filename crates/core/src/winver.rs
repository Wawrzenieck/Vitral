//! Versão real do Windows (sem depender do manifesto de compatibilidade).

use std::sync::OnceLock;

use windows::Wdk::System::SystemServices::RtlGetVersion;
use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

#[derive(Clone, Copy, Debug)]
pub struct WinVersion {
    pub major: u32,
    pub minor: u32,
    pub build: u32,
}

impl WinVersion {
    /// Windows 11 começa no build 22000.
    pub fn is_win11(&self) -> bool {
        self.build >= 22000
    }

    pub fn label(&self) -> &'static str {
        if self.is_win11() { "Windows 11" } else { "Windows 10" }
    }
}

pub fn get() -> WinVersion {
    static V: OnceLock<WinVersion> = OnceLock::new();
    *V.get_or_init(|| {
        let mut info = OSVERSIONINFOW {
            dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        let _ = unsafe { RtlGetVersion(&mut info) };
        WinVersion {
            major: info.dwMajorVersion,
            minor: info.dwMinorVersion,
            build: info.dwBuildNumber,
        }
    })
}
