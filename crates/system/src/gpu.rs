//! Uso da placa de vídeo (%), como o Gerenciador de Tarefas: soma o motor 3D de todos os
//! programas em cada placa e fica com a placa mais ocupada. Lido pelos contadores do
//! Windows (PDH), sem precisar de permissão especial.

use windows::Win32::System::Performance::*;
use windows_core::w;

pub struct GpuMeter {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

impl GpuMeter {
    pub fn new() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        let mut counter = PDH_HCOUNTER::default();
        unsafe {
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            if PdhAddEnglishCounterW(query, w!("\\GPU Engine(*engtype_3D)\\Utilization Percentage"), 0, &mut counter) != 0 {
                let _ = PdhCloseQuery(query);
                return None;
            }
            let _ = PdhCollectQueryData(query);
        }
        Some(Self { query, counter })
    }

    /// % de uso desde a última leitura (a primeira pode vir vazia).
    pub fn sample(&mut self) -> Option<f32> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0u32, 0u32);
            let r = PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            if r != PDH_MORE_DATA || size == 0 {
                return None;
            }
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            if PdhGetFormattedCounterArrayW(self.counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
                return None;
            }
            // Soma por placa ("luid_0x..._0x...") e pega a maior.
            let mut per: Vec<(String, f64)> = Vec::new();
            for i in 0..count as usize {
                let it = &*items.add(i);
                if it.FmtValue.CStatus != 0 {
                    continue;
                }
                let name = it.szName.to_string().unwrap_or_default();
                let luid = name.split("_phys").next().and_then(|s| s.split("luid_").nth(1)).unwrap_or("").to_string();
                let v = it.FmtValue.Anonymous.doubleValue;
                match per.iter_mut().find(|(l, _)| *l == luid) {
                    Some((_, sum)) => *sum += v,
                    None => per.push((luid, v)),
                }
            }
            per.iter().map(|(_, v)| *v).fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v)))).map(|v| v.min(100.0) as f32)
        }
    }
}

impl Drop for GpuMeter {
    fn drop(&mut self) {
        unsafe {
            let _ = PdhCloseQuery(self.query);
        }
    }
}

/// Temperatura da placa de vídeo (°C), lida do driver pelo próprio Windows (WDDM 2.4+,
/// a mesma que o Gerenciador de Tarefas mostra). Sem administrador. Fica com a placa mais
/// quente; placas que não informam (ou desligadas) são ignoradas.
pub struct GpuTemp {
    luids: Vec<windows::Win32::Foundation::LUID>,
}

#[repr(C)]
struct OpenFromLuid {
    luid: windows::Win32::Foundation::LUID,
    adapter: u32,
}

#[repr(C)]
struct QueryInfo {
    adapter: u32,
    kind: i32,
    data: *mut core::ffi::c_void,
    size: u32,
}

#[repr(C)]
#[derive(Default)]
struct PerfData {
    physical_index: u32,
    memory_frequency: u64,
    max_memory_frequency: u64,
    max_memory_frequency_oc: u64,
    memory_bandwidth: u64,
    pcie_bandwidth: u64,
    fan_rpm: u32,
    power: u32,
    /// Décimos de grau Celsius.
    temperature: u32,
    power_state_override: u8,
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn D3DKMTOpenAdapterFromLuid(p: *mut OpenFromLuid) -> i32;
    fn D3DKMTQueryAdapterInfo(p: *mut QueryInfo) -> i32;
    fn D3DKMTCloseAdapter(p: *mut u32) -> i32;
}

const KMTQAITYPE_ADAPTERPERFDATA: i32 = 62;

impl GpuTemp {
    pub fn new() -> Option<Self> {
        use windows::Win32::Graphics::Dxgi::*;
        let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1().ok()? };
        let mut luids = Vec::new();
        for i in 0.. {
            let Ok(a) = (unsafe { factory.EnumAdapters1(i) }) else { break };
            let Ok(d) = (unsafe { a.GetDesc1() }) else { continue };
            if d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            luids.push(d.AdapterLuid);
        }
        (!luids.is_empty()).then_some(Self { luids })
    }

    /// Maior temperatura entre as placas (None se nenhuma informar).
    pub fn sample(&self) -> Option<f32> {
        let mut best: Option<f32> = None;
        for luid in &self.luids {
            let mut open = OpenFromLuid { luid: *luid, adapter: 0 };
            if unsafe { D3DKMTOpenAdapterFromLuid(&mut open) } != 0 {
                continue;
            }
            let mut perf = PerfData::default();
            let mut q = QueryInfo {
                adapter: open.adapter,
                kind: KMTQAITYPE_ADAPTERPERFDATA,
                data: &mut perf as *mut _ as *mut _,
                size: std::mem::size_of::<PerfData>() as u32,
            };
            let ok = unsafe { D3DKMTQueryAdapterInfo(&mut q) } == 0;
            unsafe {
                D3DKMTCloseAdapter(&mut open.adapter);
            }
            let t = perf.temperature as f32 / 10.0;
            if ok && (1.0..150.0).contains(&t) {
                best = Some(best.map_or(t, |b| b.max(t)));
            }
        }
        best
    }
}

#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "depende da placa de vídeo"]
    fn temperatura_da_placa() {
        let t = super::GpuTemp::new().and_then(|g| g.sample());
        println!("temperatura da placa de vídeo: {t:?}");
    }
}
