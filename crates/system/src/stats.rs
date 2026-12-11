//! Uso de CPU, memória e rede do PC inteiro (barato: poucas chamadas do Windows).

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

/// Velocidade da rede (soma das placas físicas ligadas).
#[derive(Default)]
pub struct NetMeter {
    last: Option<(u64, u64, std::time::Instant)>,
}

impl NetMeter {
    /// Bytes por segundo (descida, subida) desde a última chamada (None na primeira).
    pub fn sample(&mut self) -> Option<(f64, f64)> {
        let (rx, tx) = net_totals()?;
        let now = std::time::Instant::now();
        let (r0, t0, i0) = self.last.replace((rx, tx, now))?;
        let dt = now.duration_since(i0).as_secs_f64();
        (dt > 0.1).then(|| (rx.saturating_sub(r0) as f64 / dt, tx.saturating_sub(t0) as f64 / dt))
    }
}

/// Total de bytes recebidos e enviados pelas placas de rede físicas ligadas.
fn net_totals() -> Option<(u64, u64)> {
    use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
    use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
    unsafe {
        let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut t).is_err() || t.is_null() {
            return None;
        }
        let tab = &*t;
        let rows = std::slice::from_raw_parts(tab.Table.as_ptr(), tab.NumEntries as usize);
        let (mut rx, mut tx) = (0u64, 0u64);
        for r in rows {
            // Bit 0: placa de verdade; bit 1: filtro (cópia da mesma placa, contaria duas vezes).
            let f = r.InterfaceAndOperStatusFlags._bitfield;
            if r.Type == 24 /* loopback */ || r.OperStatus != IfOperStatusUp || f & 1 == 0 || f & 2 != 0 {
                continue;
            }
            rx += r.InOctets;
            tx += r.OutOctets;
        }
        FreeMibTable(t as *const _);
        Some((rx, tx))
    }
}

/// "1,2 MB/s", "340 KB/s".
pub fn format_speed(bytes_per_s: f64) -> String {
    let kb = bytes_per_s / 1024.0;
    if kb < 1000.0 {
        format!("{:.0} KB/s", kb)
    } else {
        format!("{:.1} MB/s", kb / 1024.0).replace('.', ",")
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn speeds_read_well() {
        assert_eq!(super::format_speed(0.0), "0 KB/s");
        assert_eq!(super::format_speed(340.0 * 1024.0), "340 KB/s");
        assert_eq!(super::format_speed(1.25 * 1024.0 * 1024.0), "1,2 MB/s");
    }
}
