//! Áudio e vídeo pelo Media Foundation do Windows (MediaTranscoder): MP3, M4A, WAV, FLAC, MP4 e
//! WMV, e "só o áudio" de um vídeo. Usa a placa de vídeo quando dá.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use windows::Foundation::AsyncStatus;
use windows::Media::MediaProperties::{AudioEncodingQuality, MediaEncodingProfile, VideoEncodingQuality};
use windows::Media::Transcoding::MediaTranscoder;
use windows::Foundation::AsyncActionProgressHandler;

use crate::pdf::{create_file, storage_file, wait};
use crate::{Error, MediaFmt, Result};

pub(crate) fn convert(src: &Path, fmt: MediaFmt, progress: &(dyn Fn(f32) + Sync)) -> Result<PathBuf> {
    let input = storage_file(src)?;
    let out = crate::free_path(&crate::parent(src), &crate::stem(src), Some(fmt.ext()));
    let profile = match fmt {
        MediaFmt::Mp3 => MediaEncodingProfile::CreateMp3(AudioEncodingQuality::High),
        MediaFmt::M4a => MediaEncodingProfile::CreateM4a(AudioEncodingQuality::High),
        MediaFmt::Wav => MediaEncodingProfile::CreateWav(AudioEncodingQuality::High),
        MediaFmt::Flac => MediaEncodingProfile::CreateFlac(AudioEncodingQuality::High),
        MediaFmt::Mp4 => MediaEncodingProfile::CreateMp4(VideoEncodingQuality::Auto),
        MediaFmt::Wmv => MediaEncodingProfile::CreateWmv(VideoEncodingQuality::Auto),
    }?;
    let output = create_file(&out)?;
    let r = (|| -> Result<()> {
        let tc = MediaTranscoder::new()?;
        let _ = tc.SetHardwareAccelerationEnabled(true);
        let prep = wait(tc.PrepareFileTranscodeAsync(&input, &output, &profile)?)?;
        if !prep.CanTranscode()? {
            return Err(Error::new("O Windows não sabe ler este áudio ou vídeo.", format!("{:?}", prep.FailureReason()?)));
        }
        let op = prep.TranscodeAsync()?;
        let done = Arc::new(AtomicU32::new(0));
        let d = done.clone();
        op.SetProgress(&AsyncActionProgressHandler::new(move |_, p: windows_core::Ref<f64>| {
            d.store(p.clamp(0.0, 100.0) as u32, Ordering::Relaxed);
            Ok(())
        }))?;
        // Vídeos longos podem levar minutos: sem limite de tempo, mas com o progresso andando.
        while op.Status()? == AsyncStatus::Started {
            progress(done.load(Ordering::Relaxed) as f32 / 100.0);
            std::thread::sleep(Duration::from_millis(100));
        }
        op.GetResults()?;
        Ok(())
    })();
    if r.is_err() {
        drop(output);
        let _ = std::fs::remove_file(&out);
    }
    r.map(|_| out)
}
