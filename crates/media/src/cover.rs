//! Capa do álbum pela internet, para os players que não mandam uma (ou mandam só o ícone deles).
//!
//! Procura a música no MusicBrainz e baixa a capa pequena do Cover Art Archive: serviços abertos
//! e gratuitos, sem conta. Só vai à internet se a pessoa ligar a opção. O resultado fica em
//! `%APPDATA%\\Vitral\\cache\\capas`, inclusive quando não acha, para não perguntar de novo.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use vitral_core::http;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::Artwork;

/// A busca terminou: `wparam` = número do pedido ([`Request::id`]).
pub const WM_APP_COVER: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 78;

const USER_AGENT: &str = concat!("Vitral/", env!("CARGO_PKG_VERSION"), " (capa na ilha)");
/// Capas guardadas no máximo (uns 20 KB cada).
const KEEP: usize = 300;

/// Pedido em andamento; o resultado chega por [`WM_APP_COVER`].
pub struct Request {
    pub id: usize,
    result: Arc<Mutex<Option<Artwork>>>,
}

impl Request {
    pub fn take(&self) -> Option<Artwork> {
        self.result.lock().unwrap().take()
    }
}

pub fn fetch(title: &str, artist: &str, id: usize, hwnd: HWND) -> Request {
    let result = Arc::new(Mutex::new(None));
    let (r, title, artist, hwnd) = (result.clone(), title.to_string(), artist.to_string(), hwnd.0 as isize);
    let _ = std::thread::Builder::new().name("vitral-capa".into()).stack_size(512 * 1024).spawn(move || {
        // Muitos players mandam a capa um instante depois do nome: se ela chegou, o pedido já
        // foi largado e a internet nem é consultada.
        std::thread::sleep(Duration::from_millis(1200));
        if Arc::strong_count(&r) == 1 {
            return;
        }
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let art = lookup(&title, &artist, &|| Arc::strong_count(&r) > 1);
        *r.lock().unwrap() = art;
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_APP_COVER, WPARAM(id), LPARAM(0));
            if com {
                CoUninitialize();
            }
        }
    });
    Request { id, result }
}

/// `wanted` diz se alguém ainda espera a capa (a música pode ter mudado).
fn lookup(title: &str, artist: &str, wanted: &dyn Fn() -> bool) -> Option<Artwork> {
    let title = clean(title);
    // Sem artista quase sempre é vídeo ou podcast, não música: nem pergunta.
    if title.is_empty() || artist.trim().is_empty() {
        return None;
    }
    let file = cache_file(title, artist);
    let bytes = match std::fs::read(&file) {
        Ok(b) => b,
        Err(_) => match download(title, artist, wanted) {
            Ok(b) => {
                log::info!("capa: {}", if b.is_empty() { "nenhuma na internet para esta música" } else { "encontrada na internet" });
                if let Some(dir) = file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                    prune(dir);
                }
                let _ = std::fs::write(&file, &b);
                b
            }
            Err(e) => {
                log::info!("capa: a busca na internet falhou ({e})");
                return None;
            }
        },
    };
    if bytes.is_empty() {
        return None;
    }
    crate::art::from_bytes(&bytes).inspect_err(|e| log::info!("capa: imagem ilegível ({e})")).ok()
}

/// Tira o que vem depois do nome: "(Remastered 2011)", "[Official Video]", "- Ao vivo".
fn clean(title: &str) -> &str {
    let end = [" (", " [", " - "].iter().filter_map(|m| title.find(m)).filter(|i| *i > 0).min().unwrap_or(title.len());
    title[..end].trim()
}

fn cache_file(title: &str, artist: &str) -> PathBuf {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in format!("{}\u{1f}{}", artist.to_lowercase(), title.to_lowercase()).bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    vitral_core::paths::data_dir().join("cache").join("capas").join(format!("{h:016x}.img"))
}

/// Passou do limite: apaga as mais antigas.
fn prune(dir: &std::path::Path) {
    let Ok(list) = std::fs::read_dir(dir) else { return };
    let mut v: Vec<_> = list.flatten().filter(|e| e.path().extension().is_some_and(|x| x == "img")).filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    if v.len() < KEEP {
        return;
    }
    v.sort();
    for (_, p) in &v[..v.len() - KEEP + 1] {
        let _ = std::fs::remove_file(p);
    }
}

fn error(status: u32) -> windows_core::Error {
    windows_core::Error::new(windows_core::HRESULT(0x80004005u32 as i32), format!("HTTP {status}"))
}

/// Bytes da imagem; vazio = não há capa.
fn download(title: &str, artist: &str, wanted: &dyn Fn() -> bool) -> windows_core::Result<Vec<u8>> {
    let phrase = |s: &str| s.replace(['"', '\\'], " ");
    let query = format!("recording:\"{}\" AND artist:\"{}\"", phrase(title), phrase(artist));
    let path = format!("/ws/2/recording/?fmt=json&limit=5&query={}", http::encode(&query));
    // O servidor é comunitário e às vezes está cheio (503) ou demora: insiste com calma.
    let mut answer = http::get("musicbrainz.org", &path, USER_AGENT);
    for wait in [1500, 4000, 8000] {
        if !matches!(&answer, Ok((503, _)) | Err(_)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(wait));
        if !wanted() {
            return Err(error(0));
        }
        answer = http::get("musicbrainz.org", &path, USER_AGENT);
    }
    let answer = answer?;
    if answer.0 != 200 {
        return Err(error(answer.0));
    }
    for id in release_groups(&String::from_utf8_lossy(&answer.1)).iter().take(3) {
        let (status, body) = http::get("coverartarchive.org", &format!("/release-group/{id}/front-250"), USER_AGENT)?;
        match status {
            200 if !body.is_empty() => return Ok(body),
            200 | 404 => {}
            other => return Err(error(other)),
        }
    }
    Ok(Vec::new())
}

/// Os álbuns da resposta do MusicBrainz, na ordem dela, sem repetir.
fn release_groups(json: &str) -> Vec<&str> {
    let mut out: Vec<&str> = Vec::new();
    for part in json.split("\"release-group\":{").skip(1) {
        let id = part.split_once("\"id\":\"").and_then(|(_, r)| r.split_once('"')).map(|(id, _)| id);
        if let Some(id) = id.filter(|i| i.len() == 36 && i.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') && !out.contains(i)) {
            out.push(id);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_lose_the_extras() {
        assert_eq!(clean("Hey Jude (Remastered 2015)"), "Hey Jude");
        assert_eq!(clean("Song [Official Video]"), "Song");
        assert_eq!(clean("Yesterday - 2009 Mix"), "Yesterday");
        assert_eq!(clean("(I Can't Get No) Satisfaction"), "(I Can't Get No) Satisfaction");
    }

    #[test]
    fn reads_the_albums() {
        let a = "2f364ebe-52d2-3801-998f-02d635646d0f";
        let json = format!(r#"{{"releases":[{{"id":"x","release-group":{{"id":"{a}","title":"A"}}}},{{"release-group":{{"id":"{a}"}}}},{{"release-group":{{"id":"../../etc"}}}}]}}"#);
        assert_eq!(release_groups(&json), [a]);
    }

    /// Vai à internet: `cargo test -p vitral-media -- --ignored cover`.
    #[test]
    #[ignore]
    fn cover_online() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let b = download("Garota de Ipanema", "Tom Jobim", &|| true).unwrap();
        let art = crate::art::from_bytes(&b).unwrap();
        println!("{} bytes, {}x{}", b.len(), art.width, art.height);
        assert!(art.width >= 100 && !art.looks_like_icon());
    }
}
