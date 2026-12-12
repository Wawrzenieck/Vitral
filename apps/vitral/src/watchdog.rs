//! Vigia da thread da interface: se ela ficar presa por mais de 4 s, registra no log em que
//! etapa estava (e quanto tempo durou); se passar de 15 s, a ilha se reinicia sozinha.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Ui {
    Waiting = 0,
    Messages,
    Drawing,
    Music,
    Lyrics,
    Cover,
    Menu,
    Fullscreen,
    Sound,
    Dock,
    Foreground,
    Timers,
    Taskbar,
    DrawIsland,
    DrawDock,
    DrawBar,
    DrawPanels,
}

impl Ui {
    fn from_u8(v: u8) -> Self {
        use Ui::*;
        [Waiting, Messages, Drawing, Music, Lyrics, Cover, Menu, Fullscreen, Sound, Dock, Foreground, Timers, Taskbar, DrawIsland, DrawDock, DrawBar, DrawPanels].get(v as usize).copied().unwrap_or(Messages)
    }

    fn label(self) -> &'static str {
        match self {
            Ui::Waiting => "esperando",
            Ui::Messages => "tratando mensagens do Windows",
            Ui::Drawing => "desenhando",
            Ui::Music => "atualizando a música",
            Ui::Lyrics => "atualizando a letra",
            Ui::Cover => "preparando a capa",
            Ui::Menu => "menu aberto",
            Ui::Fullscreen => "verificando tela cheia",
            Ui::Sound => "lendo o dispositivo de som",
            Ui::Dock => "atualizando o dock",
            Ui::Foreground => "reagindo à troca de janela",
            Ui::Timers => "tarefas periódicas",
            Ui::Taskbar => "escondendo a barra do Windows",
            Ui::DrawIsland => "desenhando a ilha",
            Ui::DrawDock => "desenhando o dock",
            Ui::DrawBar => "desenhando a barra",
            Ui::DrawPanels => "desenhando painéis",
        }
    }
}

/// Etapa e início do trabalho na mesma leitura. Zero significa que a UI está ociosa.
static ACTIVITY: AtomicU64 = AtomicU64::new(0);

fn clock() -> u64 {
    // O tempo de suspensão e hibernação não conta como tempo de travamento.
    let awake_ticks = unsafe { windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTimePrecise() };
    awake_ticks / 10_000 + 1
}

fn activity(since: u64, stage: Ui) -> u64 {
    (since << 8) | stage as u64
}

fn unpack_activity(value: u64) -> (u64, Ui) {
    (value >> 8, Ui::from_u8(value as u8))
}

/// Inicia um ciclo após a interface demonstrar que segue respondendo.
pub fn progress(stage: Ui) {
    ACTIVITY.store(activity(clock(), stage), Relaxed);
}

/// Atualiza a etapa dentro do mesmo ciclo, preservando o início para detectar travamentos.
pub fn busy(stage: Ui) {
    let (since, _) = unpack_activity(ACTIVITY.load(Relaxed));
    let since = if since == 0 { clock() } else { since };
    ACTIVITY.store(activity(since, stage), Relaxed);
}

pub fn idle() {
    ACTIVITY.store(0, Relaxed);
}


/// Depois de tanto tempo presa, a interface é dada como travada e a ilha se reinicia.
const RESTART_AFTER_MS: u64 = 15_000;
/// Reinícios automáticos por sessão (depois disso só registra, para não entrar em laço).
const MAX_RESTARTS: u32 = 3;

pub fn start(restarts: u32) {
    clock();
    let _ = std::thread::Builder::new().name("vitral-vigia-ui".into()).stack_size(64 * 1024).spawn(move || {
        let mut reported: Option<(u64, Ui)> = None;
        let mut gave_up = false;
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let snapshot = ACTIVITY.load(Relaxed);
            let (since, stage) = unpack_activity(snapshot);
            match reported {
                Some((s, st)) if s != since => {
                    let took = clock().saturating_sub(s) as f32 / 1000.0;
                    log::warn!("interface voltou a responder (ficou presa em \"{}\" por cerca de {took:.0} s)", st.label());
                    reported = None;
                }
                _ => {}
            }
            if since == 0 || stage == Ui::Menu {
                continue;
            }
            let stuck = clock().saturating_sub(since);
            if reported.is_none() && stuck > 4000 {
                log::warn!("interface presa há mais de 4 s em \"{}\" ({})", stage.label(), context());
                reported = Some((since, stage));
            }
            if stuck > RESTART_AFTER_MS && !gave_up && ACTIVITY.load(Relaxed) == snapshot {
                if restarts >= MAX_RESTARTS {
                    log::error!("interface travada de novo, mas já houve {restarts} reinícios nesta sessão; não reinicio mais");
                    gave_up = true;
                    continue;
                }
                restart_now(stage, restarts + 1);
            }
        }
    });
}

/// O que pode estar segurando a interface: o programa da frente e se o Explorer responde.
/// Só leituras que nunca esperam por outro programa.
fn context() -> String {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, IsHungAppWindow};
    unsafe {
        let fg = GetForegroundWindow();
        let mut pid = 0u32;
        GetWindowThreadProcessId(fg, Some(&mut pid));
        let exe = crate::apps::process_exe(pid).map(|e| e.rsplit('\\').next().unwrap_or_default().to_string()).unwrap_or_else(|| "?".into());
        let explorer = match vitral_shell::taskbar::tray_windows().first() {
            Some(h) if IsHungAppWindow(*h).as_bool() => "Explorer sem responder",
            Some(_) => "Explorer respondendo",
            None => "barra do Explorer não encontrada",
        };
        let fg_hung = !fg.is_invalid() && IsHungAppWindow(fg).as_bool();
        format!("janela da frente: {exe}{}; {explorer}", if fg_hung { " (sem responder)" } else { "" })
    }
}

/// Abre uma ilha nova e encerra esta na hora (sem rodar a limpeza normal, que poderia
/// esbarrar na mesma trava que prendeu a interface).
fn restart_now(stage: Ui, n: u32) {
    log::error!("interface travada há mais de {} s em \"{}\"; reiniciando a ilha ({n}º reinício)", RESTART_AFTER_MS / 1000, stage.label());
    let mut args: Vec<String> = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--reinicio" {
            it.next();
        } else {
            args.push(a);
        }
    }
    args.push("--reinicio".into());
    args.push(n.to_string());
    match std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args(&args).env_remove("VITRAL_TESTE").spawn()) {
        Ok(_) => log::info!("ilha nova aberta; encerrando esta"),
        Err(e) => log::error!("não deu para abrir a ilha nova: {e}"),
    }
    log::logger().flush();
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        let _ = TerminateProcess(GetCurrentProcess(), 3);
    }
}

/// Só para testar o vigia: `VITRAL_TESTE=interface` prende a interface por 30 s uma vez.
pub fn test_hang() {
    use std::sync::atomic::AtomicBool;
    static DONE: AtomicBool = AtomicBool::new(false);
    static FIRST: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    // Espera uns segundos depois de abrir (a barra do Windows já escondida, a bandeja ligada).
    let first = *FIRST.get_or_init(Instant::now);
    if first.elapsed() < Duration::from_secs(6) {
        return;
    }
    if std::env::var("VITRAL_TESTE").as_deref() == Ok("interface") && !DONE.swap(true, Relaxed) {
        log::warn!("teste: prendendo a interface de propósito");
        std::thread::sleep(Duration::from_secs(30));
    }
}
