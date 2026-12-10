//! Servidores de desenvolvimento abertos neste PC (Vite, Next, Django, …): porta e programa.
//! Lê a tabela de portas em escuta do Windows (sem admin, sem rede).

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, QueryFullProcessImageNameW, TerminateProcess};
use windows_core::PWSTR;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevServer {
    pub port: u16,
    pub pid: u32,
    /// Nome do programa sem ".exe" (ex.: "node").
    pub program: String,
}

/// Programas que costumam ser servidores de desenvolvimento.
const DEV_PROGRAMS: &[&str] = &[
    "node", "bun", "deno", "python", "pythonw", "py", "php", "ruby", "java", "dotnet", "go", "air", "cargo", "trunk", "hugo",
    "uvicorn", "gunicorn", "flask", "ng", "vite", "esbuild", "http-server", "caddy", "rails", "puma", "ollama", "streamlit",
];

/// Portas que costumam ser de desenvolvimento, mesmo com outro programa.
fn dev_port(p: u16) -> bool {
    matches!(p, 1420 | 3000..=3010 | 4000 | 4200 | 4321 | 5000..=5010 | 5173..=5180 | 5500 | 6006 | 8000..=8010 | 8080..=8090 | 8501 | 8888 | 9000 | 11434)
}

fn program_of(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let r = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len);
        let _ = CloseHandle(h);
        r.ok()?;
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        let file = path.rsplit(['\\', '/']).next()?.to_string();
        Some(file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(&file).to_string())
    }
}

fn table(af: u32) -> Vec<u8> {
    unsafe {
        let mut size = 0u32;
        let _ = GetExtendedTcpTable(None, &mut size, false, af, TCP_TABLE_OWNER_PID_LISTENER, 0);
        for _ in 0..3 {
            let mut buf = vec![0u8; size as usize + 512];
            size = buf.len() as u32;
            if GetExtendedTcpTable(Some(buf.as_mut_ptr() as *mut _), &mut size, false, af, TCP_TABLE_OWNER_PID_LISTENER, 0) == 0 {
                return buf;
            }
        }
        Vec::new()
    }
}

fn rows<T: Copy>(buf: &[u8]) -> Vec<T> {
    if buf.len() < 4 {
        return Vec::new();
    }
    let n = u32::from_ne_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    let start = std::mem::align_of::<T>().max(4);
    let sz = std::mem::size_of::<T>();
    (0..n)
        .filter_map(|i| {
            let off = start + i * sz;
            (off + sz <= buf.len()).then(|| unsafe { std::ptr::read_unaligned(buf.as_ptr().add(off) as *const T) })
        })
        .collect()
}

/// Lista os servidores abertos (portas IPv4 e IPv6), sem repetir porta.
pub fn list() -> Vec<DevServer> {
    let mut found: Vec<(u16, u32)> = Vec::new();
    for r in rows::<MIB_TCPROW_OWNER_PID>(&table(2)) {
        found.push((u16::from_be(r.dwLocalPort as u16), r.dwOwningPid));
    }
    for r in rows::<MIB_TCP6ROW_OWNER_PID>(&table(23)) {
        found.push((u16::from_be(r.dwLocalPort as u16), r.dwOwningPid));
    }
    found.sort();
    found.dedup_by_key(|x| x.0);
    let mut out = Vec::new();
    for (port, pid) in found {
        // Portas temporárias (49152+) são de conexões internas dos programas, não servidores.
        if pid <= 4 || port < 1024 || port >= 49152 {
            continue;
        }
        let Some(program) = program_of(pid) else { continue };
        let known = DEV_PROGRAMS.iter().any(|p| program.eq_ignore_ascii_case(p));
        if known || (dev_port(port) && !program.eq_ignore_ascii_case("svchost")) {
            out.push(DevServer { port, pid, program });
        }
    }
    // Portas típicas de desenvolvimento primeiro.
    out.sort_by_key(|d| (!dev_port(d.port), d.port));
    out.truncate(8);
    out
}

/// Fecha o programa do servidor (o usuário pediu, no painel).
pub fn stop(pid: u32) -> bool {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) else { return false };
        let ok = TerminateProcess(h, 1).is_ok();
        let _ = CloseHandle(HANDLE(h.0));
        ok
    }
}
