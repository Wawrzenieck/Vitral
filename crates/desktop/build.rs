//! Compila os shaders HLSL com o `fxc.exe` do Windows SDK e grava o bytecode
//! em OUT_DIR, para ser embutido no executável com `include_bytes!`.
//! Assim o app não precisa carregar o `d3dcompiler_47.dll` em tempo de execução.

use std::path::{Path, PathBuf};
use std::process::Command;

const SHADERS: &[(&str, &str, &str)] = &[
    ("VSFull", "vs_5_0", "wallpaper_vs.cso"),
    ("PSAurora", "ps_5_0", "wallpaper_aurora.cso"),
    ("PSWaves", "ps_5_0", "wallpaper_waves.cso"),
    ("PSStars", "ps_5_0", "wallpaper_stars.cso"),
    ("PSLights", "ps_5_0", "wallpaper_lights.cso"),
    ("PSSilk", "ps_5_0", "wallpaper_silk.cso"),
];

fn find_fxc() -> PathBuf {
    if let Some(p) = std::env::var_os("VITRAL_FXC") {
        return PathBuf::from(p);
    }
    let pf86 = std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
    let bin = Path::new(&pf86).join(r"Windows Kits\10\bin");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(&bin)
        .map(|rd| rd.filter_map(|e| e.ok()).map(|e| e.path()).collect())
        .unwrap_or_default();
    versions.sort();
    for v in versions.iter().rev() {
        let fxc = v.join(r"x64\fxc.exe");
        if fxc.exists() {
            return fxc;
        }
    }
    panic!("fxc.exe não encontrado. Instale o Windows SDK (Visual Studio Build Tools) ou defina VITRAL_FXC.");
}

fn main() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let src = manifest.join(r"..\..\shaders\wallpaper.hlsl");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed={}", src.display());
    println!("cargo:rerun-if-env-changed=VITRAL_FXC");
    let fxc = find_fxc();
    for (entry, profile, file) in SHADERS {
        let dst = out.join(file);
        let status = Command::new(&fxc)
            .args(["/nologo", "/O3", "/Qstrip_reflect", "/Qstrip_debug", "/T", profile, "/E", entry, "/Fo"])
            .arg(&dst)
            .arg(&src)
            .status()
            .expect("falha ao rodar fxc");
        assert!(status.success(), "fxc falhou ao compilar {entry}");
    }
}
