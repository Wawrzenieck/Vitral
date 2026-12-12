//! Volume do dispositivo de som padrão (Core Audio), com aviso a cada mudança.

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl, IAudioMeterInformation,
};
use windows::Win32::Media::Audio::{
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows_core::{PCWSTR, implement};

use crate::{WM_APP_AUDIO_DEVICE, WM_APP_VOLUME};

/// `wparam` de [`WM_APP_AUDIO_DEVICE`] quando um aparelho ficou disponível; `lparam` = `Box<String>` com o id.
pub const DEVICE_ARRIVED: usize = 1;

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback {
    hwnd: isize,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows_core::Result<()> {
        if let Some(d) = unsafe { data.as_ref() } {
            let level = (d.fMasterVolume.clamp(0.0, 1.0) * 1000.0).round() as usize;
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    WM_APP_VOLUME,
                    WPARAM(level),
                    LPARAM(d.bMuted.as_bool() as isize),
                );
            }
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceCallback {
    hwnd: isize,
}

impl IMMNotificationClient_Impl for DeviceCallback_Impl {
    fn OnDeviceStateChanged(&self, id: &PCWSTR, state: DEVICE_STATE) -> windows_core::Result<()> {
        // Aparelho de som ficou disponível (fone conectado…): avisa com o id (o app libera a caixa).
        if state == DEVICE_STATE_ACTIVE && !id.is_null() {
            let id = unsafe { id.to_string() }.unwrap_or_default();
            let b = Box::into_raw(Box::new(id));
            unsafe {
                if PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_APP_AUDIO_DEVICE, WPARAM(DEVICE_ARRIVED), LPARAM(b as isize)).is_err() {
                    drop(Box::from_raw(b));
                }
            }
        }
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows_core::Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows_core::Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> windows_core::Result<()> {
        if flow == eRender && role == eMultimedia {
            unsafe {
                let _ = PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_APP_AUDIO_DEVICE, WPARAM(0), LPARAM(0));
            }
        }
        Ok(())
    }
    fn OnPropertyValueChanged(
        &self,
        _: &PCWSTR,
        _: &windows::Win32::Foundation::PROPERTYKEY,
    ) -> windows_core::Result<()> {
        Ok(())
    }
}

/// Acompanha o volume do dispositivo padrão. Ao soltar, cancela os avisos.
pub struct VolumeWatcher {
    hwnd: isize,
    enumerator: IMMDeviceEnumerator,
    device_cb: IMMNotificationClient,
    endpoint: Option<(IAudioEndpointVolume, IAudioEndpointVolumeCallback)>,
    /// Medidor de pico do som saindo agora (para as barrinhas que dançam).
    meter: Option<IAudioMeterInformation>,
}

impl VolumeWatcher {
    pub fn start(hwnd: HWND) -> windows_core::Result<Self> {
        let hwnd = hwnd.0 as isize;
        let enumerator: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };
        let device_cb: IMMNotificationClient = DeviceCallback { hwnd }.into();
        unsafe { enumerator.RegisterEndpointNotificationCallback(&device_cb)? };
        let mut w = Self { hwnd, enumerator, device_cb, endpoint: None, meter: None };
        w.reattach();
        Ok(w)
    }

    /// Liga no dispositivo padrão atual (chamar quando chegar [`WM_APP_AUDIO_DEVICE`]).
    pub fn reattach(&mut self) {
        self.detach();
        let r = (|| -> windows_core::Result<(IAudioEndpointVolume, IAudioEndpointVolumeCallback)> {
            unsafe {
                let dev = self.enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
                let ep: IAudioEndpointVolume = dev.Activate(CLSCTX_ALL, None)?;
                self.meter = dev.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok();
                let cb: IAudioEndpointVolumeCallback = VolumeCallback { hwnd: self.hwnd }.into();
                ep.RegisterControlChangeNotify(&cb)?;
                Ok((ep, cb))
            }
        })();
        match r {
            Ok(x) => self.endpoint = Some(x),
            Err(e) => log::info!("volume: sem dispositivo de som padrão ({e})"),
        }
    }

    fn detach(&mut self) {
        self.meter = None;
        if let Some((ep, cb)) = self.endpoint.take() {
            unsafe {
                let _ = ep.UnregisterControlChangeNotify(&cb);
            }
        }
    }

    /// Nome e bateria do dispositivo de som padrão.
    pub fn device(&self) -> Option<crate::device::DeviceInfo> {
        let dev = unsafe { self.enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()? };
        crate::device::describe(&dev)
    }

    /// Muda o volume (0..1); tira do mudo ao aumentar. O aviso chega pela mensagem de sempre.
    pub fn set(&self, level: f32) {
        if let Some((ep, _)) = &self.endpoint {
            unsafe {
                let _ = ep.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null());
                if level > 0.0 {
                    let _ = ep.SetMute(false, std::ptr::null());
                }
            }
        }
    }

    /// Liga/desliga o mudo.
    pub fn set_mute(&self, mute: bool) {
        if let Some((ep, _)) = &self.endpoint {
            unsafe {
                let _ = ep.SetMute(mute, std::ptr::null());
            }
        }
    }

    /// Pico do som que está saindo agora (0..1), já considerando o volume.
    pub fn peak(&self) -> f32 {
        self.meter.as_ref().and_then(|m| unsafe { m.GetPeakValue().ok() }).unwrap_or(0.0)
    }

    /// Volume atual (0..1) e se está mudo.
    pub fn get(&self) -> Option<(f32, bool)> {
        let (ep, _) = self.endpoint.as_ref()?;
        unsafe { Some((ep.GetMasterVolumeLevelScalar().ok()?, ep.GetMute().ok()?.as_bool())) }
    }
}

impl Drop for VolumeWatcher {
    fn drop(&mut self) {
        self.detach();
        unsafe {
            let _ = self.enumerator.UnregisterEndpointNotificationCallback(&self.device_cb);
        }
    }
}
