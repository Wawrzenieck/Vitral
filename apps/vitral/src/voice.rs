//! Microfone do assistente: o reconhecimento de fala do próprio Windows (Windows.Media.SpeechRecognition),
//! no idioma do Vitral. Só liga quando a pessoa clica no microfone e desliga sozinho ao fim da frase.
//! O ditado do Windows usa o serviço de fala da Microsoft: precisa de "Reconhecimento de fala online"
//! ligado em Configurações → Privacidade → Fala (o Vitral avisa e abre a página se estiver desligado).

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Foundation::{AsyncStatus, TimeSpan, TypedEventHandler};
use windows::Globalization::Language;
use windows::Media::SpeechRecognition::{SpeechRecognitionResultStatus, SpeechRecognizer};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows_core::HSTRING;

/// A janela recebe esta mensagem quando o texto ouvido muda ou a escuta acaba.
pub const WM_APP_VOICE: u32 = WM_APP + 69;

/// O que foi ouvido até agora.
#[derive(Default, Clone)]
pub struct Heard {
    /// Texto parcial (vai mudando enquanto a pessoa fala).
    pub partial: String,
    /// Fim: o texto final, ou o motivo de não ter dado.
    pub done: Option<Result<String, String>>,
}

static HEARD: Mutex<Option<Heard>> = Mutex::new(None);
static STOP: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);

/// Ouvindo agora?
pub fn listening() -> bool {
    RUNNING.load(Ordering::Acquire)
}

/// O que foi ouvido (cópia).
pub fn heard() -> Heard {
    HEARD.lock().map(|g| g.clone().unwrap_or_default()).unwrap_or_default()
}

/// Termina a escuta (o que já foi ouvido vale).
pub fn stop() {
    STOP.store(true, Ordering::Release);
}

fn post(notify: isize) {
    unsafe {
        let _ = PostMessageW(Some(HWND(notify as *mut _)), WM_APP_VOICE, WPARAM(0), LPARAM(0));
    }
}

fn set(f: impl FnOnce(&mut Heard)) {
    if let Ok(mut g) = HEARD.lock() {
        f(g.get_or_insert_with(Heard::default));
    }
}

/// Começa a ouvir uma frase. `notify` recebe WM_APP_VOICE a cada novidade.
pub fn start(notify: HWND) {
    if RUNNING.swap(true, Ordering::AcqRel) {
        return;
    }
    STOP.store(false, Ordering::Release);
    if let Ok(mut g) = HEARD.lock() {
        *g = Some(Heard::default());
    }
    let notify = notify.0 as isize;
    let _ = std::thread::Builder::new().name("microfone".into()).spawn(move || {
        let r = listen(notify);
        if let Err(e) = &r {
            log::info!("microfone: {e}");
        }
        set(|h| {
            h.done = Some(match r {
                Ok(t) if t.trim().is_empty() && !h.partial.trim().is_empty() => Ok(h.partial.clone()),
                other => other,
            })
        });
        RUNNING.store(false, Ordering::Release);
        post(notify);
    });
}

fn tag() -> &'static str {
    vitral_core::i18n::current().code()
}

fn listen(notify: isize) -> Result<String, String> {
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }
    let rec = Language::CreateLanguage(&HSTRING::from(tag()))
        .and_then(|l| SpeechRecognizer::Create(&l))
        .or_else(|_| SpeechRecognizer::new())
        .map_err(|e| format!("reconhecimento de fala indisponível ({e})"))?;
    let tr = |t: &str| vitral_core::i18n::tr(t).into_owned();
    // Sem regras: ditado livre. Compilar já confere o idioma e a permissão.
    let compiled = rec.CompileConstraintsAsync().map_err(|e| e.to_string())?;
    let c = wait(&compiled, Duration::from_secs(10)).ok_or_else(|| tr("O reconhecimento de fala não respondeu"))?;
    let c = c.map_err(|e| explain(e.code().0))?;
    if c.Status().map_err(|e| e.to_string())? != SpeechRecognitionResultStatus::Success {
        return Err(tr("Este idioma não tem reconhecimento de fala instalado no Windows"));
    }
    if let Ok(t) = rec.Timeouts() {
        let ts = |ms: i64| TimeSpan { duration: ms * 10_000 };
        let _ = t.SetInitialSilenceTimeout(ts(6000));
        let _ = t.SetEndSilenceTimeout(ts(1100));
        let _ = t.SetBabbleTimeout(ts(0));
    }
    let token = rec
        .HypothesisGenerated(&TypedEventHandler::new(move |_, args: windows_core::Ref<windows::Media::SpeechRecognition::SpeechRecognitionHypothesisGeneratedEventArgs>| {
            if let Some(a) = args.as_ref() {
                if let Ok(t) = a.Hypothesis().and_then(|h| h.Text()) {
                    set(|h| h.partial = t.to_string_lossy());
                    post(notify);
                }
            }
            Ok(())
        }))
        .ok();
    let op = rec.RecognizeAsync().map_err(|e| explain(e.code().0))?;
    let start = Instant::now();
    let mut stopping: Option<Instant> = None;
    let result = loop {
        match op.Status() {
            Ok(AsyncStatus::Started) => {}
            Ok(AsyncStatus::Completed) => break op.GetResults().map_err(|e| explain(e.code().0)).map(Some)?,
            Ok(_) => break match op.ErrorCode() {
                Ok(code) if code.is_err() => return Err(explain(code.0)),
                _ => None,
            },
            Err(e) => return Err(explain(e.code().0)),
        }
        if STOP.load(Ordering::Acquire) && stopping.is_none() {
            stopping = Some(Instant::now());
            if let Ok(a) = rec.StopRecognitionAsync() {
                let _ = a;
            }
        }
        // Parar não respondeu, ou a frase passou de 30 s: corta.
        if stopping.is_some_and(|t| t.elapsed() > Duration::from_millis(1200)) || start.elapsed() > Duration::from_secs(30) {
            let _ = op.Cancel();
            break None;
        }
        std::thread::sleep(Duration::from_millis(40));
    };
    if let Some(t) = token {
        let _ = rec.RemoveHypothesisGenerated(t);
    }
    let _ = rec.Close();
    let text = result.and_then(|r| r.Text().ok()).map(|t| t.to_string_lossy()).unwrap_or_default();
    if text.trim().is_empty() && heard().partial.trim().is_empty() {
        return Err(tr("Não ouvi nada. Fale perto do microfone"));
    }
    Ok(text)
}

fn wait<T: windows_core::RuntimeType + 'static>(op: &windows::Foundation::IAsyncOperation<T>, max: Duration) -> Option<windows_core::Result<T>> {
    let t = Instant::now();
    while t.elapsed() < max {
        match op.Status() {
            Ok(AsyncStatus::Started) => std::thread::sleep(Duration::from_millis(30)),
            Ok(AsyncStatus::Completed) => return Some(op.GetResults()),
            Ok(_) => return Some(Err(op.ErrorCode().map(windows_core::Error::from_hresult).unwrap_or_else(|e| e))),
            Err(e) => return Some(Err(e)),
        }
    }
    let _ = op.Cancel();
    None
}

/// Erros conhecidos do ditado do Windows em palavras simples.
fn explain(code: i32) -> String {
    let tr = |t: &str| vitral_core::i18n::tr(t).into_owned();
    match code as u32 {
        // SPERR_SPEECH_PRIVACY_POLICY_NOT_ACCEPTED
        0x8004_5509 => {
            crate::apps::launch("ms-settings:privacy-speech");
            tr("Ligue \"Reconhecimento de fala online\" na página que abriu e tente de novo")
        }
        // Sem permissão de microfone para apps da área de trabalho.
        0x8007_0005 => {
            crate::apps::launch("ms-settings:privacy-microphone");
            tr("Permita o microfone para apps da área de trabalho na página que abriu")
        }
        0x8004_5503 | 0x8004_5508 => tr("O ditado precisa de internet"),
        _ => format!("{} (0x{:08X})", tr("O microfone não funcionou"), code as u32),
    }
}
