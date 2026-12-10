//! GET por HTTPS com o WinHTTP do Windows (sem bibliotecas de rede extras).

use windows::Win32::Networking::WinHttp::*;
use windows_core::{HSTRING, PCWSTR, w};

struct H(*mut core::ffi::c_void);

impl Drop for H {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn check(h: *mut core::ffi::c_void) -> windows_core::Result<H> {
    if h.is_null() { Err(windows_core::Error::from_thread()) } else { Ok(H(h)) }
}

/// Faz o GET e devolve (código HTTP, corpo). Limite de 1 MB.
pub fn get(host: &str, path: &str, user_agent: &str) -> windows_core::Result<(u32, Vec<u8>)> {
    get_max(host, path, user_agent, 1024 * 1024)
}

/// Separa um endereço `https://host/caminho` (ou `webcal://`) em (host, caminho).
pub fn split_url(url: &str) -> Option<(String, String)> {
    let u = url.trim();
    let rest = u
        .strip_prefix("https://")
        .or_else(|| u.strip_prefix("webcal://"))
        .or_else(|| u.strip_prefix("webcals://"))?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    (!host.is_empty() && !host.contains(char::is_whitespace)).then(|| (host.to_string(), path.to_string()))
}

/// Faz o GET e devolve (código HTTP, corpo), lendo no máximo `max` bytes.
pub fn get_max(host: &str, path: &str, user_agent: &str, max: usize) -> windows_core::Result<(u32, Vec<u8>)> {
    get_with(host, path, user_agent, &[], max)
}

/// GET com cabeçalhos extras (`("Nome", "valor")`).
pub fn get_with(host: &str, path: &str, user_agent: &str, headers: &[(&str, &str)], max: usize) -> windows_core::Result<(u32, Vec<u8>)> {
    unsafe {
        let session = check(WinHttpOpen(
            &HSTRING::from(user_agent),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 5000, 5000, 5000, 10000)?;
        let conn = check(WinHttpConnect(session.0, &HSTRING::from(host), INTERNET_DEFAULT_HTTPS_PORT, 0))?;
        let req = check(WinHttpOpenRequest(
            conn.0,
            w!("GET"),
            &HSTRING::from(path),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let extra: String = headers.iter().map(|(k, v)| format!("{k}: {v}\r\n")).collect();
        let wide: Vec<u16> = extra.encode_utf16().collect();
        WinHttpSendRequest(req.0, if wide.is_empty() { None } else { Some(&wide) }, None, 0, 0, 0)?;
        WinHttpReceiveResponse(req.0, std::ptr::null_mut())?;
        let mut status = 0u32;
        let mut len = 4u32;
        WinHttpQueryHeaders(
            req.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut _),
            &mut len,
            std::ptr::null_mut(),
        )?;
        let mut body = Vec::new();
        loop {
            let mut avail = 0u32;
            WinHttpQueryDataAvailable(req.0, &mut avail)?;
            if avail == 0 {
                break;
            }
            let start = body.len();
            body.resize(start + avail as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(req.0, body[start..].as_mut_ptr() as *mut _, avail, &mut read)?;
            body.truncate(start + read as usize);
            if read == 0 || body.len() > max {
                break;
            }
        }
        Ok((status, body))
    }
}

/// Codifica um texto para ir no endereço (percent-encoding UTF-8).
pub fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn splits() {
        assert_eq!(super::split_url("webcal://ex.com/a/b.ics?x=1"), Some(("ex.com".into(), "/a/b.ics?x=1".into())));
        assert_eq!(super::split_url(" https://ex.com "), Some(("ex.com".into(), "/".into())));
        assert_eq!(super::split_url("http://ex.com/a"), None);
    }

    #[test]
    fn encodes() {
        assert_eq!(super::encode("Ação & Já"), "A%C3%A7%C3%A3o%20%26%20J%C3%A1");
    }
}
