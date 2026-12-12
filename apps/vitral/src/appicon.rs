//! Ícones mais bonitos para o dock.
//!
//! - Apps da Microsoft Store: o Windows entrega o logo pequeno num quadrado da cor de destaque
//!   (o "bloco"). O próprio pacote traz a versão sem fundo (`altform-unplated`), feita para
//!   barras de tarefas; usamos ela, no maior tamanho que houver.
//! - Ícones quadrados e opacos (que encostam nas quatro bordas) ganham cantos arredondados,
//!   para combinar com os outros no dock.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
use windows::Win32::Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily};
use windows_core::{HSTRING, PWSTR};

/// Pasta onde o pacote (app da loja) está instalado.
fn package_dir(family: &str) -> Option<PathBuf> {
    let fam = HSTRING::from(family);
    unsafe {
        let (mut count, mut len) = (0u32, 0u32);
        let r = GetPackagesByPackageFamily(&fam, &mut count, None, &mut len, None);
        if r != ERROR_INSUFFICIENT_BUFFER || count == 0 {
            return None;
        }
        let mut names = vec![PWSTR::null(); count as usize];
        let mut buf = vec![0u16; len as usize];
        if GetPackagesByPackageFamily(&fam, &mut count, Some(names.as_mut_ptr()), &mut len, Some(PWSTR(buf.as_mut_ptr()))) != ERROR_SUCCESS {
            return None;
        }
        let full = names.first()?.to_string().ok()?;
        let full = HSTRING::from(full);
        let mut plen = 0u32;
        let _ = GetPackagePathByFullName(&full, &mut plen, None);
        let mut path = vec![0u16; plen.max(1) as usize];
        if GetPackagePathByFullName(&full, &mut plen, Some(PWSTR(path.as_mut_ptr()))) != ERROR_SUCCESS {
            return None;
        }
        let n = path.iter().position(|c| *c == 0).unwrap_or(path.len());
        Some(PathBuf::from(String::from_utf16_lossy(&path[..n])))
    }
}

/// Caminho do logo (sem as variações de tamanho) declarado no manifesto para este app.
fn manifest_logo(dir: &Path, app_id: &str) -> Option<String> {
    let text = std::fs::read_to_string(dir.join("AppxManifest.xml")).ok()?;
    let start = text.find(&format!("Id=\"{app_id}\"")).unwrap_or(0);
    let rest = &text[start..];
    let key = "Square44x44Logo=\"";
    let i = rest.find(key)? + key.len();
    let j = rest[i..].find('"')?;
    Some(rest[i..i + j].to_string())
}

/// Melhor arquivo para o dock: sem fundo e no maior tamanho.
/// `Assets\Square44x44Logo.png` → `Assets\Square44x44Logo.targetsize-256_altform-unplated.png`.
fn best_variant(dir: &Path, logo: &str) -> Option<PathBuf> {
    let logo_path = dir.join(logo);
    let folder = logo_path.parent()?;
    let stem = logo_path.file_stem()?.to_string_lossy().to_lowercase();
    let ext = logo_path.extension()?.to_string_lossy().to_lowercase();
    let mut best: Option<(u32, PathBuf)> = None;
    for e in std::fs::read_dir(folder).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().to_lowercase();
        let Some(quals) = name.strip_prefix(&format!("{stem}.")).and_then(|s| s.strip_suffix(&format!(".{ext}"))) else { continue };
        if let Some(size) = unplated_size(quals) {
            if best.as_ref().is_none_or(|(s, _)| size > *s) {
                best = Some((size, e.path()));
            }
        }
    }
    best.map(|(_, p)| p)
}

/// "targetsize-256_altform-unplated" → Some(256). Só a versão sem fundo para tema escuro.
fn unplated_size(quals: &str) -> Option<u32> {
    let parts: Vec<&str> = quals.split('_').collect();
    if !parts.contains(&"altform-unplated") || parts.iter().any(|p| p.starts_with("contrast-")) {
        return None;
    }
    parts.iter().find_map(|p| p.strip_prefix("targetsize-")).and_then(|s| s.parse().ok())
}

/// Logo sem fundo de um app da loja ("Familia_xxx!App"), se o pacote tiver.
pub fn store_logo(aumid: &str) -> Option<PathBuf> {
    let (family, app) = aumid.split_once('!')?;
    let dir = package_dir(family)?;
    let logo = manifest_logo(&dir, app)?;
    best_variant(&dir, &logo)
}

/// Arredonda os cantos de um ícone quadrado e opaco (pixels BGRA pré-multiplicados).
pub fn round_if_square(w: u32, h: u32, px: &mut [u8]) {
    if w != h || w < 16 {
        return;
    }
    let a = |x: u32, y: u32| px[((y * w + x) * 4 + 3) as usize];
    let m = w / 16;
    let corners = [(m, m), (w - 1 - m, m), (m, h - 1 - m), (w - 1 - m, h - 1 - m)];
    if !corners.iter().all(|&(x, y)| a(x, y) >= 250) {
        return;
    }
    let r = w as f32 * 0.22;
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let cx = if fx < r { r } else if fx > w as f32 - r { w as f32 - r } else { continue };
            let cy = if fy < r { r } else if fy > h as f32 - r { h as f32 - r } else { continue };
            let d = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt();
            let cover = (r - d + 0.5).clamp(0.0, 1.0);
            if cover < 1.0 {
                let i = ((y * w + x) * 4) as usize;
                for c in &mut px[i..i + 4] {
                    *c = (*c as f32 * cover).round() as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_unplated_sizes() {
        assert_eq!(unplated_size("targetsize-256_altform-unplated"), Some(256));
        assert_eq!(unplated_size("targetsize-48_altform-lightunplated"), None);
        assert_eq!(unplated_size("targetsize-48"), None);
        assert_eq!(unplated_size("scale-200"), None);
        assert_eq!(unplated_size("targetsize-32_altform-unplated_contrast-black"), None);
    }

    #[test]
    fn rounds_only_opaque_squares() {
        let mut sq = vec![255u8; 64 * 64 * 4];
        round_if_square(64, 64, &mut sq);
        assert_eq!(sq[3], 0); // canto virou transparente
        assert_eq!(sq[((32 * 64 + 32) * 4 + 3) as usize], 255); // meio intacto
        let mut round = vec![0u8; 64 * 64 * 4];
        round_if_square(64, 64, &mut round);
        assert!(round.iter().all(|&c| c == 0));
    }

    /// Com apps da loja instalados: `cargo test -p vitral --release -- --ignored store_logos --nocapture`.
    #[test]
    #[ignore]
    fn store_logos() {
        for id in ["Claude_pzs8sxrjxfjjc!Claude", "OpenAI.Codex_2p2nqsd0c76g0!App"] {
            println!("{id} -> {:?}", store_logo(id));
        }
    }
}
