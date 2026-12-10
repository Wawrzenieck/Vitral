use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct2D::{
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1CreateFactory,
    ID2D1Device, ID2D1DeviceContext, ID2D1Factory1,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL, D3D_FEATURE_LEVEL_10_1,
    D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_CREATE_DEVICE_FLAG, D3D11_SDK_VERSION,
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread,
};
use windows::Win32::Graphics::DirectWrite::{DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_NOT_FOUND, IDXGIAdapter, IDXGIAdapter1, IDXGIDevice, IDXGIFactory2, IDXGIOutput,
};
use windows::Win32::Graphics::Gdi::HMONITOR;
use windows_core::Interface;

/// Embrulho para objetos COM usados por mais de uma thread.
/// Só é seguro porque o dispositivo D3D11 tem a proteção multithread ligada
/// (`ID3D11Multithread::SetMultithreadProtected`).
pub struct SendCom<T>(pub T);
unsafe impl<T> Send for SendCom<T> {}
unsafe impl<T> Sync for SendCom<T> {}

/// Trava do dispositivo D3D11 (a mesma que a proteção multithread usa em cada chamada).
///
/// Quem usa a captura de tela (DXGI Desktop Duplication / WGC) numa thread separada
/// precisa segurar esta trava **antes** de chamar a captura: por dentro, a captura pega
/// primeiro a trava do DXGI e depois a do D3D, enquanto o desenho (Present) pega na ordem
/// contrária. Com as duas ordens ao mesmo tempo o programa trava para sempre.
pub struct DeviceLock(Option<ID3D11Multithread>);

impl DeviceLock {
    pub fn new(device: &ID3D11Device) -> Self {
        let mt = device.cast::<ID3D11Multithread>().ok();
        if let Some(m) = &mt {
            unsafe { m.Enter() };
        }
        Self(mt)
    }
}

impl Drop for DeviceLock {
    fn drop(&mut self) {
        if let Some(m) = &self.0 {
            unsafe { m.Leave() };
        }
    }
}

/// Contabilidade das texturas que nós criamos (para o monitor de consumo).
#[derive(Default)]
pub struct GpuMemory {
    bytes: AtomicI64,
}

impl GpuMemory {
    pub fn add(&self, b: i64) {
        self.bytes.fetch_add(b, Relaxed);
    }
    pub fn get(&self) -> i64 {
        self.bytes.load(Relaxed)
    }
}

/// Dispositivo gráfico ligado a uma placa de vídeo específica.
pub struct Gpu {
    pub device: ID3D11Device,
    pub context: ID3D11DeviceContext,
    pub dxgi_device: IDXGIDevice,
    pub dxgi_factory: IDXGIFactory2,
    /// Placa escolhida (None = padrão do sistema).
    pub adapter: Option<IDXGIAdapter1>,
    /// Saída (monitor) correspondente na placa, se encontrada.
    pub output: Option<IDXGIOutput>,
    pub adapter_name: String,
    pub d2d_factory: ID2D1Factory1,
    pub d2d_device: ID2D1Device,
    pub d2d: ID2D1DeviceContext,
    pub dwrite: IDWriteFactory,
    pub mem: Arc<GpuMemory>,
}

impl Gpu {
    /// Pede ao driver de vídeo que devolva a memória das janelas que já fecharam (painéis
    /// grandes como o Alt+Tab e a busca). Sem isso o driver guarda essas sobras "para depois".
    /// Os desenhos definem todo o estado a cada quadro, então limpar o estado é seguro.
    pub fn trim(&self) {
        unsafe {
            self.d2d_device.ClearResources(0);
            self.context.ClearState();
            self.context.Flush();
            if let Ok(d3) = self.dxgi_device.cast::<windows::Win32::Graphics::Dxgi::IDXGIDevice3>() {
                d3.Trim();
            }
        }
    }
}

/// Procura a placa de vídeo e a saída DXGI que mostram o monitor `hmon`.
pub fn find_output(factory: &IDXGIFactory2, hmon: HMONITOR) -> Option<(IDXGIAdapter1, IDXGIOutput)> {
    unsafe {
        let mut i = 0;
        loop {
            let adapter = match factory.EnumAdapters1(i) {
                Ok(a) => a,
                Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => return None,
                Err(_) => return None,
            };
            let mut j = 0;
            loop {
                match adapter.EnumOutputs(j) {
                    Ok(out) => {
                        if let Ok(desc) = out.GetDesc() {
                            if desc.Monitor == hmon {
                                return Some((adapter, out));
                            }
                        }
                    }
                    Err(_) => break,
                }
                j += 1;
            }
            i += 1;
        }
    }
}

impl Gpu {
    /// Cria o dispositivo na placa dona do monitor `hmon` (necessário para a
    /// Desktop Duplication em notebooks com duas placas de vídeo).
    pub fn for_monitor(hmon: HMONITOR) -> windows_core::Result<Self> {
        unsafe {
            let dxgi_factory: IDXGIFactory2 = CreateDXGIFactory1()?;
            let found = find_output(&dxgi_factory, hmon);
            let (adapter, output) = match found {
                Some((a, o)) => (Some(a), Some(o)),
                None => {
                    log::warn!("monitor {hmon:?} não encontrado em nenhuma placa; usando a placa padrão");
                    (None, None)
                }
            };

            let levels: [D3D_FEATURE_LEVEL; 3] =
                [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1];
            let mut flags: D3D11_CREATE_DEVICE_FLAG = D3D11_CREATE_DEVICE_BGRA_SUPPORT;
            if cfg!(debug_assertions) && std::env::var_os("VITRAL_D3D_DEBUG").is_some() {
                flags |= windows::Win32::Graphics::Direct3D11::D3D11_CREATE_DEVICE_DEBUG;
            }
            let mut device = None;
            let mut context = None;
            let driver = if adapter.is_some() { D3D_DRIVER_TYPE_UNKNOWN } else { D3D_DRIVER_TYPE_HARDWARE };
            let base_adapter: Option<IDXGIAdapter> = adapter.as_ref().map(|a| a.cast()).transpose()?;
            D3D11CreateDevice(
                base_adapter.as_ref(),
                driver,
                HMODULE::default(),
                flags,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?;
            let device: ID3D11Device = device.unwrap();
            let context: ID3D11DeviceContext = context.unwrap();

            // A captura roda em outra thread e usa o mesmo contexto.
            if let Ok(mt) = device.cast::<ID3D11Multithread>() {
                let _ = mt.SetMultithreadProtected(true);
            }

            let dxgi_device: IDXGIDevice = device.cast()?;
            let adapter_name = match &adapter {
                Some(a) => {
                    let d = a.GetDesc1()?;
                    let end = d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len());
                    String::from_utf16_lossy(&d.Description[..end])
                }
                None => "padrão".into(),
            };

            let d2d_factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
            let d2d = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            log::info!("GPU criada na placa \"{adapter_name}\" (saída encontrada: {})", output.is_some());

            Ok(Self {
                device,
                context,
                dxgi_device,
                dxgi_factory,
                adapter,
                output,
                adapter_name,
                d2d_factory,
                d2d_device,
                d2d,
                dwrite,
                mem: Arc::new(GpuMemory::default()),
            })
        }
    }
}
