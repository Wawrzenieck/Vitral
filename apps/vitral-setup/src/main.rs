//! Instalador do Vitral (`Instalar Vitral.exe`).
//!
//! Sem argumentos abre a tela de instalação. Outros usos:
//! - `--desinstalar`: tela de desinstalação (é o que "Aplicativos instalados" chama);
//! - `--silencioso`: instala (ou desinstala) sem tela;
//! - `--destino <pasta>`: outra pasta em vez de `%LOCALAPPDATA%\Programs\Vitral`;
//! - `--foto <pasta>`: só desenha as telas em PNG (para revisar o visual);
//! - `--idioma <código>`: outro idioma (ex.: `en`, `ru`).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod install;
mod ui;

use std::path::PathBuf;

use install::{Options, Step};
use ui::Mode;

fn arg_value(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let has = |n: &str| args.iter().any(|a| a == n);
    vitral_core::logging::init("instalador", log::LevelFilter::Info);
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    // Mesmo idioma do Vitral (ou o do Windows).
    let settings = vitral_core::settings::Settings::load();
    let idioma = arg_value(&args, "--idioma");
    vitral_core::i18n::apply_setting(idioma.as_deref().or(settings.get("idioma")));

    let dir = arg_value(&args, "--destino").map(PathBuf::from).unwrap_or_else(install::default_dir);

    if let Some(out) = arg_value(&args, "--foto") {
        let code = match ui::photos(std::path::Path::new(&out), dir) {
            Ok(()) => 0,
            Err(e) => {
                log::error!("fotos: {e}");
                1
            }
        };
        std::process::exit(code);
    }

    let uninstall = has("--desinstalar");
    if uninstall && !has("--apagar-se") && install::relaunch_from_temp(&dir, &args) {
        return;
    }
    let opts = Options { autostart: !install::installed(&dir) || install::autostart_on(), desktop: false, wipe_settings: false };

    let code = if has("--silencioso") {
        let mut step = |s: Step| log::info!("etapa: {s:?}");
        let r = if uninstall { install::uninstall(&dir, opts, &mut step) } else { install::install(&dir, opts, &mut step) };
        match r {
            Ok(()) => 0,
            Err(f) => {
                log::error!("{f:?}");
                2
            }
        }
    } else {
        let mode = if uninstall {
            Mode::Uninstall
        } else if install::installed(&dir) {
            Mode::Update
        } else {
            Mode::Install
        };
        ui::run(mode, dir, opts)
    };
    if has("--apagar-se") {
        install::delete_self_later();
    }
    std::process::exit(code);
}
