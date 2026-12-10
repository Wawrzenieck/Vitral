//! Laboratório do Vidro Líquido (Fase 0).
//!
//! Abre um dock de teste com o Vidro Líquido, para provar que o efeito funciona
//! no Windows 10 e 11 e medir RAM e CPU. Atalhos (Ctrl+Alt+Shift + tecla):
//!   1/2/3/4  qualidade Baixo / Médio / Alto / Economia
//!   B        alterna a captura (Desktop Duplication ↔ Graphics.Capture)
//!   H        mostra/esconde o painel de medições
//!   P        aparecer nos prints (vidro estático, sem exclusão da captura)
//!   L        troca o conjunto de luzes
//!   M        move para o próximo monitor
//!   Q        sair
//! Ctrl + arrastar com o botão esquerdo move a janela.
//!
//! Opções de linha de comando: veja `options.rs`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod dock;
mod options;
mod spring;

use std::time::Instant;

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};

#[global_allocator]
static ALLOC: vitral_core::alloc::CountingAlloc = vitral_core::alloc::CountingAlloc;

fn main() {
    let start = Instant::now();
    vitral_core::logging::init("glass-lab", log::LevelFilter::Info);
    std::panic::set_hook(Box::new(|info| {
        log::error!("PANIC: {info}");
        log::logger().flush();
    }));

    let opts = options::Options::parse(std::env::args().skip(1));
    let v = vitral_core::winver::get();
    log::info!(
        "glass-lab {} iniciando em {} (build {}) com opções {:?}",
        env!("CARGO_PKG_VERSION"),
        v.label(),
        v.build,
        opts
    );

    unsafe {
        if let Err(e) = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) {
            log::warn!("DPI Per-Monitor V2 indisponível: {e}");
        }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    let code = app::run(opts, start);
    log::logger().flush();
    std::process::exit(code);
}
