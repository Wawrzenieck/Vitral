//! Uso de CPU e memória do PC inteiro (barata: duas chamadas do Windows).

use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

fn ft(t: FILETIME) -> u64 {
    ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
}

#[derive(Default)]
pub struct CpuMeter {
    last: Option<(u64, u64)>,
}

impl CpuMeter {
    /// % de CPU desde a última chamada (None na primeira).
    pub fn sample(&mut self) -> Option<f32> {
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()? };
        let busy_total = (ft(kernel) + ft(user), ft(idle));
        let prev = self.last.replace(busy_total);
        let (t0, i0) = prev?;
        let total = busy_total.0.saturating_sub(t0);
        let idle = busy_total.1.saturating_sub(i0);
        (total > 0).then(|| (100.0 * (total.saturating_sub(idle)) as f32 / total as f32).clamp(0.0, 100.0))
    }
}

/// % da memória em uso.
pub fn memory_percent() -> Option<u32> {
    let mut m = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m).ok()? };
    Some(m.dwMemoryLoad)
}
