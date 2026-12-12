//! Áudio e vídeo pelo Media Foundation do Windows (MediaTranscoder): MP3, M4A, WAV, FLAC, MP4 e
//! WMV, e "só o áudio" de um vídeo. Usa a placa de vídeo quando dá.

use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use windows::Foundation::{AsyncActionProgressHandler, AsyncStatus};
use windows::Media::MediaProperties::{AudioEncodingQuality, MediaEncodingProfile, VideoEncodingQuality};
use windows::Media::Transcoding::MediaTranscoder;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS, ERROR_SHARING_VIOLATION};
use windows::Win32::Storage::FileSystem::{DELETE, FILE_FLAG_DELETE_ON_CLOSE, MoveFileW};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows_core::HSTRING;

use crate::pdf::{WaitOp, storage_file_cancellable, wait_cancellable};
use crate::{Action, Error, MediaFmt, Result};

const WRITE_ERROR: &str = "Não deu para gravar o arquivo nesta pasta.";
/// Espera máxima pós-`Cancel()` para o pipeline do Media Foundation liberar o arquivo (100 × 50 ms = 5 s).
const MAX_CANCEL_DRAIN_TICKS: u32 = 100;
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const SHARE_RETRIES: u32 = 5;
const SHARE_RETRY_DELAY: Duration = Duration::from_millis(50);

pub struct MediaBatch {
    pub files: Vec<PathBuf>,
    pub cancelled: bool,
}

/// Converte áudio/vídeo em lote com cancelamento cooperativo.
/// Saídas já publicadas permanecem disponíveis; o temporário da conversão em curso só é
/// removido depois que o `MediaTranscoder` confirma a liberação do arquivo.
pub fn run_media_batch(
    action: Action,
    paths: &[PathBuf],
    progress: &(dyn Fn(f32) + Sync),
    cancel: &AtomicBool,
) -> Result<MediaBatch> {
    if paths.is_empty() || cancel.load(Ordering::Acquire) {
        return run_media_batch_inner(action, paths, progress, cancel);
    }
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
    let _apartment = MediaApartment;
    run_media_batch_inner(action, paths, progress, cancel)
}

struct MediaApartment;

impl Drop for MediaApartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

/// Para o caminho legado, que já inicializa COM antes de despachar a conversão.
pub(crate) fn run_media_batch_inner(
    action: Action,
    paths: &[PathBuf],
    progress: &(dyn Fn(f32) + Sync),
    cancel: &AtomicBool,
) -> Result<MediaBatch> {
    let Action::Media(fmt) = action else {
        return Err(Error::new("Este formato não oferece cancelamento.", format!("{action:?}")));
    };
    let mut files = Vec::new();
    if cancel.load(Ordering::Acquire) {
        return Ok(MediaBatch { files, cancelled: true });
    }
    if paths.is_empty() {
        return Ok(MediaBatch { files, cancelled: false });
    }
    let n = paths.len() as f32;
    for (i, src) in paths.iter().enumerate() {
        if cancel.load(Ordering::Acquire) {
            return Ok(MediaBatch { files, cancelled: true });
        }
        let base = i as f32 / n;
        let per_file = move |x: f32| progress(base + x.clamp(0.0, 1.0) / n);
        match convert_cancellable(src, fmt, &per_file, cancel)? {
            Some(out) => {
                files.push(out);
                progress((i + 1) as f32 / n);
            }
            None => return Ok(MediaBatch { files, cancelled: true }),
        }
    }
    Ok(MediaBatch { files, cancelled: false })
}

/// Temporário reservado com criação exclusiva por este job.
/// Só remove o arquivo no `Drop` se o chamador confirmar que a operação já liberou o handle.
struct OwnedTempFile {
    path: Option<PathBuf>,
    released: bool,
}

impl OwnedTempFile {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path), released: true }
    }

    fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    fn mark_in_use(&mut self) {
        self.released = false;
    }

    fn mark_released(&mut self) {
        self.released = true;
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for OwnedTempFile {
    fn drop(&mut self) {
        let Some(path) = self.path.take() else { return };
        if self.released && remove_if_idle(&path, SHARE_RETRIES, SHARE_RETRY_DELAY) {
            return;
        }
        // O cancelamento pode chegar ao limite antes de o driver liberar a gravação.
        // A limpeza tenta por mais dois minutos com acesso exclusivo e não bloqueia a interface.
        let _ = std::thread::Builder::new().name("vitral-limpeza-conversao".into()).spawn(move || {
            remove_if_idle(&path, 240, Duration::from_millis(500));
        });
    }
}

fn remove_if_idle(path: &Path, retries: u32, delay: Duration) -> bool {
    for attempt in 0..=retries {
        match OpenOptions::new()
            .access_mode(DELETE.0)
            .share_mode(0)
            .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
            .open(path)
        {
            Ok(file) => {
                drop(file);
                return true;
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return true,
            Err(e) if attempt < retries && (e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(ERROR_SHARING_VIOLATION.0 as i32)) => {
                std::thread::sleep(delay);
            }
            Err(_) => return false,
        }
    }
    false
}

fn strip_verbatim_prefix(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p
    }
}

/// Caminho absoluto sem prefixo `\\?\`, aceito pelo `StorageFile::GetFileFromPathAsync` do WinRT.
fn absolute_winrt_path(p: &Path, err_msg: &'static str) -> Result<PathBuf> {
    let path = if p.as_os_str().is_empty() { Path::new(".") } else { p };
    std::fs::canonicalize(path)
        .map(strip_verbatim_prefix)
        .map_err(|e| Error::new(err_msg, e))
}


fn reserve_temp(dir: &Path, ext: &str) -> Result<OwnedTempFile> {
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    loop {
        let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!(".vitral-media-{}-{id}.{ext}", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => {
                drop(file);
                return Ok(OwnedTempFile::new(path));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(Error::new(WRITE_ERROR, e)),
        }
    }
}

fn publish_unique(
    temp: &mut OwnedTempFile,
    dir: &Path,
    parent: &Path,
    stem: &str,
    ext: &str,
    cancel: &AtomicBool,
) -> Result<Option<PathBuf>> {
    let temp_path = temp.path().ok_or_else(|| Error::new(WRITE_ERROR, "temporário ausente"))?.to_path_buf();
    for _ in 0..32 {
        if cancel.load(Ordering::Acquire) {
            return Ok(None);
        }
        let out = crate::free_path(dir, stem, Some(ext));
        let from = HSTRING::from(temp_path.as_os_str());
        let to = HSTRING::from(out.as_os_str());
        for attempt in 0..=SHARE_RETRIES {
            if cancel.load(Ordering::Acquire) {
                return Ok(None);
            }
            match unsafe { MoveFileW(&from, &to) } {
                Ok(()) => {
                    temp.disarm();
                    return Ok(Some(parent.join(out.file_name().unwrap_or_default())));
                }
                Err(e)
                    if e.code() == ERROR_FILE_EXISTS.to_hresult()
                        || e.code() == ERROR_ALREADY_EXISTS.to_hresult() =>
                {
                    break;
                }
                Err(e) if attempt < SHARE_RETRIES && e.code() == ERROR_SHARING_VIOLATION.to_hresult() => {
                    std::thread::sleep(SHARE_RETRY_DELAY);
                }
                Err(e) => return Err(Error::new(WRITE_ERROR, e)),
            }
        }
    }
    Err(Error::new(WRITE_ERROR, "não foi encontrado um nome livre"))
}

fn encoding_profile(fmt: MediaFmt) -> Result<MediaEncodingProfile> {
    Ok(match fmt {
        MediaFmt::Mp3 => MediaEncodingProfile::CreateMp3(AudioEncodingQuality::High),
        MediaFmt::M4a => MediaEncodingProfile::CreateM4a(AudioEncodingQuality::High),
        MediaFmt::Wav => MediaEncodingProfile::CreateWav(AudioEncodingQuality::High),
        MediaFmt::Flac => MediaEncodingProfile::CreateFlac(AudioEncodingQuality::High),
        MediaFmt::Mp4 => MediaEncodingProfile::CreateMp4(VideoEncodingQuality::Auto),
        MediaFmt::Wmv => MediaEncodingProfile::CreateWmv(VideoEncodingQuality::Auto),
    }?)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WaitOutcome {
    Completed,
    Cancelled { released: bool },
    Failed,
}

/// Dirige o loop de espera do `TranscodeAsync` sem chamar `Cancel()` mais de uma vez
/// e sem declarar o arquivo liberado enquanto o status continuar em `Started`.
fn drive_transcode(
    mut status: impl FnMut() -> windows_core::Result<AsyncStatus>,
    mut request_cancel: impl FnMut(),
    mut current_progress: impl FnMut() -> f32,
    progress: &(dyn Fn(f32) + Sync),
    cancel: &AtomicBool,
    mut sleep: impl FnMut(Duration),
    max_cancel_ticks: u32,
) -> Result<WaitOutcome> {
    let mut cancel_sent = false;
    let mut cancel_ticks = 0u32;
    loop {
        match status()? {
            AsyncStatus::Started => {
                if cancel.load(Ordering::Acquire) {
                    if !cancel_sent {
                        request_cancel();
                        cancel_sent = true;
                    } else {
                        cancel_ticks += 1;
                        if cancel_ticks >= max_cancel_ticks {
                            return Ok(WaitOutcome::Cancelled { released: false });
                        }
                    }
                } else {
                    progress(current_progress());
                }
                sleep(POLL_INTERVAL);
            }
            AsyncStatus::Completed => {
                return Ok(if cancel_sent || cancel.load(Ordering::Acquire) {
                    WaitOutcome::Cancelled { released: true }
                } else {
                    WaitOutcome::Completed
                });
            }
            AsyncStatus::Canceled => return Ok(WaitOutcome::Cancelled { released: true }),
            AsyncStatus::Error => {
                return Ok(if cancel_sent || cancel.load(Ordering::Acquire) {
                    WaitOutcome::Cancelled { released: true }
                } else {
                    WaitOutcome::Failed
                });
            }
            _ => return Err(Error::new("O Windows não conseguiu converter este arquivo.", "estado assíncrono inesperado")),
        }
    }
}

fn convert_cancellable(
    src: &Path,
    fmt: MediaFmt,
    progress: &(dyn Fn(f32) + Sync),
    cancel: &AtomicBool,
) -> Result<Option<PathBuf>> {
    if cancel.load(Ordering::Acquire) {
        return Ok(None);
    }
    let src_winrt = absolute_winrt_path(src, "Não deu para abrir este arquivo.")?;
    let input = match storage_file_cancellable(&src_winrt, cancel)? {
        WaitOp::Done(f) => f,
        WaitOp::Cancelled { .. } => return Ok(None),
        WaitOp::Failed(e) => return Err(e),
    };
    let parent = crate::parent(src);
    let dir = absolute_winrt_path(&parent, WRITE_ERROR)?;
    let profile = encoding_profile(fmt)?;
    let mut temp = reserve_temp(&dir, fmt.ext())?;
    let temp_path = temp.path().expect("temporário reservado").to_path_buf();

    // Todos os objetos WinRT (`op`, `prep`, `tc`, `output`) vivem neste bloco e são fechados/dropados
    // antes de o `OwnedTempFile` mover ou remover o arquivo temporário.
    temp.mark_in_use();
    let mut released = true;
    let run_result: Result<bool> = (|| {
        released = false;
        let output = match storage_file_cancellable(&temp_path, cancel)? {
            WaitOp::Done(f) => {
                released = true;
                f
            }
            WaitOp::Cancelled { released: r } => {
                released = r;
                return Ok(false);
            }
            WaitOp::Failed(e) => {
                released = true;
                return Err(e);
            }
        };
        let tc = MediaTranscoder::new()?;
        let _ = tc.SetHardwareAccelerationEnabled(true);
        released = false;
        let prep = match wait_cancellable(tc.PrepareFileTranscodeAsync(&input, &output, &profile)?, cancel)? {
            WaitOp::Done(p) => {
                released = true;
                p
            }
            WaitOp::Cancelled { released: r } => {
                released = r;
                return Ok(false);
            }
            WaitOp::Failed(e) => {
                released = true;
                return Err(e);
            }
        };
        if !prep.CanTranscode()? {
            return Err(Error::new("O Windows não sabe ler este áudio ou vídeo.", format!("{:?}", prep.FailureReason()?)));
        }
        released = false;
        let op = prep.TranscodeAsync()?;
        let done = Arc::new(AtomicU32::new(0));
        let d = done.clone();
        if let Err(e) = op.SetProgress(&AsyncActionProgressHandler::new(move |_, p: windows_core::Ref<f64>| {
            d.store(p.clamp(0.0, 100.0) as u32, Ordering::Relaxed);
            Ok(())
        })) {
            let _ = op.Cancel();
            return Err(e.into());
        }
        let outcome = drive_transcode(
            || op.Status(),
            || {
                let _ = op.Cancel();
            },
            || done.load(Ordering::Relaxed) as f32 / 100.0,
            progress,
            cancel,
            std::thread::sleep,
            MAX_CANCEL_DRAIN_TICKS,
        );
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(e) => {
                let _ = op.Cancel();
                return Err(e);
            }
        };
        match outcome {
            WaitOutcome::Completed => {
                let res = op.GetResults();
                let _ = op.Close();
                released = true;
                res?;
                Ok(!cancel.load(Ordering::Acquire))
            }
            WaitOutcome::Cancelled { released: r } => {
                if r {
                    let _ = op.Close();
                }
                released = r;
                Ok(false)
            }
            WaitOutcome::Failed => {
                let res = op.GetResults();
                let _ = op.Close();
                released = true;
                res?;
                Err(Error::new("O Windows não conseguiu converter este arquivo.", "transcode falhou"))
            }
        }
    })();
    drop(input);
    if released {
        temp.mark_released();
    }

    match run_result {
        Ok(true) => publish_unique(&mut temp, &dir, &parent, &crate::stem(src), fmt.ext(), cancel),
        Ok(false) => Ok(None),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::fs;

    #[test]
    fn pre_cancelled_batch_leaves_inputs_untouched_and_reports_no_progress() {
        let cancel = AtomicBool::new(true);
        let batch = run_media_batch(
            Action::Media(MediaFmt::Mp3),
            &[PathBuf::from("vitral-media-nonexistent.wav")],
            &|_| panic!("job cancelado não deve reportar progresso"),
            &cancel,
        )
        .unwrap();
        assert!(batch.cancelled && batch.files.is_empty());
        assert!(run_media_batch(Action::TextToRtf, &[], &|_| {}, &cancel).is_err());
    }

    #[test]
    fn owned_temp_file_only_removes_after_release() {
        let dir = std::env::temp_dir().join(format!("vitral-media-owned-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let orig = dir.join("orig.wav");
        fs::write(&orig, b"orig").unwrap();

        let mut unreleased = reserve_temp(&dir, "mp3").unwrap();
        let unreleased_path = unreleased.path().unwrap().to_path_buf();
        let writer = OpenOptions::new().write(true).open(&unreleased_path).unwrap();
        assert!(!remove_if_idle(&unreleased_path, 0, Duration::ZERO));
        assert!(unreleased_path.exists());
        drop(writer);
        assert!(remove_if_idle(&unreleased_path, 0, Duration::ZERO));
        assert!(!unreleased_path.exists());
        unreleased.disarm();

        let mut released = reserve_temp(&dir, "mp3").unwrap();
        let released_path = released.path().unwrap().to_path_buf();
        released.mark_in_use();
        released.mark_released();
        drop(released);
        assert!(!released_path.exists());
        assert_eq!(fs::read(&orig).unwrap(), b"orig");

        fs::remove_file(orig).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn publish_unique_never_overwrites_and_respects_cancel() {
        let dir = std::env::temp_dir().join(format!("vitral-media-pub-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("clipe.mp4"), b"existente1").unwrap();
        fs::write(dir.join("clipe (2).mp4"), b"existente2").unwrap();

        let mut temp = reserve_temp(&dir, "mp4").unwrap();
        let temp_path = temp.path().unwrap().to_path_buf();
        fs::write(&temp_path, b"convertido").unwrap();
        let cancel = AtomicBool::new(false);
        let published = publish_unique(&mut temp, &dir, &dir, "clipe", "mp4", &cancel).unwrap().unwrap();
        assert_eq!(published, dir.join("clipe (3).mp4"));
        assert_eq!(fs::read(&published).unwrap(), b"convertido");
        assert_eq!(fs::read(dir.join("clipe.mp4")).unwrap(), b"existente1");
        assert_eq!(fs::read(dir.join("clipe (2).mp4")).unwrap(), b"existente2");
        assert!(!temp_path.exists());

        // Cancelamento antes de publicar descarta o temporário sem criar arquivo novo.
        let mut temp2 = reserve_temp(&dir, "mp4").unwrap();
        let temp2_path = temp2.path().unwrap().to_path_buf();
        fs::write(&temp2_path, b"descartado").unwrap();
        cancel.store(true, Ordering::Release);
        assert_eq!(publish_unique(&mut temp2, &dir, &dir, "clipe", "mp4", &cancel).unwrap(), None);
        drop(temp2);
        assert!(!temp2_path.exists());
        assert!(!dir.join("clipe (4).mp4").exists());

        for file in ["clipe.mp4", "clipe (2).mp4", "clipe (3).mp4"] {
            fs::remove_file(dir.join(file)).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn drive_transcode_waits_for_release_and_handles_drain_timeout() {
        // Cancelamento normal: chama Cancel() uma única vez e espera sair de Started.
        let states = RefCell::new(vec![AsyncStatus::Canceled, AsyncStatus::Started, AsyncStatus::Started]);
        let cancel_calls = Cell::new(0u32);
        let cancel = AtomicBool::new(true);
        let outcome = drive_transcode(
            || Ok(states.borrow_mut().pop().unwrap_or(AsyncStatus::Canceled)),
            || cancel_calls.set(cancel_calls.get() + 1),
            || 0.5,
            &|_| panic!("não deve reportar progresso após cancelar"),
            &cancel,
            |_| {},
            5,
        )
        .unwrap();
        assert_eq!(outcome, WaitOutcome::Cancelled { released: true });
        assert_eq!(cancel_calls.get(), 1);

        // Se o pipeline não sair de Started no teto, devolve `released: false`.
        let cancel_calls = Cell::new(0u32);
        let outcome = drive_transcode(
            || Ok(AsyncStatus::Started),
            || cancel_calls.set(cancel_calls.get() + 1),
            || 0.0,
            &|_| {},
            &cancel,
            |_| {},
            3,
        )
        .unwrap();
        assert_eq!(outcome, WaitOutcome::Cancelled { released: false });
        assert_eq!(cancel_calls.get(), 1);

        // Conclui exatamente quando cancel já estava ligado -> cancelado com arquivo liberado.
        let outcome = drive_transcode(
            || Ok(AsyncStatus::Completed),
            || {},
            || 1.0,
            &|_| {},
            &cancel,
            |_| {},
            3,
        )
        .unwrap();
        assert_eq!(outcome, WaitOutcome::Cancelled { released: true });

        // Caminho normal concluído reporta progresso.
        let ok_cancel = AtomicBool::new(false);
        let states = RefCell::new(vec![AsyncStatus::Completed, AsyncStatus::Started]);
        let seen = AtomicU32::new(0);
        let outcome = drive_transcode(
            || Ok(states.borrow_mut().pop().unwrap_or(AsyncStatus::Completed)),
            || panic!("não deve cancelar"),
            || 0.42,
            &|p| seen.store((p * 100.0) as u32, Ordering::Relaxed),
            &ok_cancel,
            |_| {},
            3,
        )
        .unwrap();
        assert_eq!(outcome, WaitOutcome::Completed);
        assert_eq!(seen.load(Ordering::Relaxed), 42);
    }

    #[test]
    #[ignore = "usa codecs do Windows e amostras indicadas em VITRAL_TEST_MEDIA_DIR"]
    fn real_media_cancels_and_publishes() {
        let fixtures = PathBuf::from(std::env::var_os("VITRAL_TEST_MEDIA_DIR").unwrap());
        let dir = fixtures.join(format!("smoke-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();

        for (source, fmt) in [("vitral-audio.wav", MediaFmt::Mp3), ("vitral-video.mp4", MediaFmt::Wmv)] {
            let original = fixtures.join(source);
            let input = dir.join(source);
            fs::copy(&original, &input).unwrap();
            let cancel = AtomicBool::new(false);
            let batch = run_media_batch(Action::Media(fmt), std::slice::from_ref(&input), &|_| {
                cancel.store(true, Ordering::Release);
            }, &cancel).unwrap();
            assert!(batch.cancelled, "cancelamento não observado para {source}");
            assert!(batch.files.is_empty());
            let until = std::time::Instant::now() + Duration::from_secs(15);
            while fs::read_dir(&dir).unwrap().count() != 1 && std::time::Instant::now() < until {
                std::thread::sleep(Duration::from_millis(100));
            }
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "temporário de {source} não foi removido");
            assert_eq!(fs::read(&original).unwrap(), fs::read(&input).unwrap());

            cancel.store(false, Ordering::Release);
            let batch = run_media_batch(Action::Media(fmt), std::slice::from_ref(&input), &|_| {}, &cancel).unwrap();
            assert!(!batch.cancelled);
            let [output] = batch.files.as_slice() else { panic!("sem saída para {source}") };
            assert!(fs::metadata(output).unwrap().len() > 0);
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
            fs::remove_file(output).unwrap();
            fs::remove_file(input).unwrap();
        }
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn strip_verbatim_prefix_handles_local_and_unc() {
        assert_eq!(strip_verbatim_prefix(PathBuf::from(r"\\?\C:\Pasta\a.mp4")), PathBuf::from(r"C:\Pasta\a.mp4"));
        assert_eq!(strip_verbatim_prefix(PathBuf::from(r"\\?\UNC\srv\comp\a.mp4")), PathBuf::from(r"\\srv\comp\a.mp4"));
        assert_eq!(strip_verbatim_prefix(PathBuf::from(r"C:\Pasta\a.mp4")), PathBuf::from(r"C:\Pasta\a.mp4"));
    }
}
