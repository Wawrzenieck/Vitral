//! Arquivos para a busca rápida: os abertos por último (pasta "Recentes" do Windows) e os nomes
//! de arquivos das pastas do usuário. A lista só existe enquanto a busca está aberta.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Pastas que não valem a pena (pesadas ou internas).
const SKIP: &[&str] = &[
    "node_modules", ".git", "target", "appdata", "__pycache__", ".venv", "venv", "dist", "build", ".next", ".cache", ".gradle", "bin", "obj",
    "$recycle.bin", ".vs", ".idea", "site-packages",
];

/// Nomes de arquivos sob as pastas do usuário (até `cap`, até 6 níveis).
pub fn index(cap: usize) -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) else { return Vec::new() };
    let mut roots: Vec<PathBuf> = ["Desktop", "Documents", "Downloads", "Pictures", "Videos", "Music", "OneDrive"].iter().map(|d| home.join(d)).collect();
    // Área de Trabalho e Documentos dentro do OneDrive, se for o caso.
    roots.retain(|r| r.is_dir());
    let mut out = Vec::new();
    for r in roots {
        walk(&r, 0, cap, &mut out);
        if out.len() >= cap {
            break;
        }
    }
    out.sort();
    out.dedup();
    out
}

fn walk(dir: &Path, depth: u32, cap: usize, out: &mut Vec<PathBuf>) {
    if depth > 6 || out.len() >= cap {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut subdirs = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name();
        let n = name.to_string_lossy();
        if n.starts_with('.') && n != ".github" {
            continue;
        }
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            if !SKIP.contains(&n.to_lowercase().as_str()) {
                subdirs.push(e.path());
                out.push(e.path());
            }
        } else {
            out.push(e.path());
        }
        if out.len() >= cap {
            return;
        }
    }
    for d in subdirs {
        walk(&d, depth + 1, cap, out);
    }
}

/// Atalhos da pasta "Recentes" do Windows, do mais novo para o mais antigo: (nome, caminho do .lnk).
pub fn recent(max: usize) -> Vec<(String, PathBuf)> {
    let Some(base) = std::env::var_os("APPDATA").map(PathBuf::from) else { return Vec::new() };
    let dir = base.join("Microsoft").join("Windows").join("Recent");
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<(SystemTime, String, PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| {
            let p = e.path();
            let name = p.file_stem()?.to_string_lossy().into_owned();
            Some((e.metadata().ok()?.modified().ok()?, name, p))
        })
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().take(max).map(|(_, n, p)| (n, p)).collect()
}
