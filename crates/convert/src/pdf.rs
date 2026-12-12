//! PDF: juntar imagens num PDF (escrito por nós), páginas → imagens (Windows.Data.Pdf) e
//! leitura do texto de imagens e PDFs com o leitor de texto do Windows (OCR).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Foundation::{AsyncStatus, IAsyncAction, IAsyncOperation};
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapEncoder, BitmapPixelFormat, BitmapTransform, ColorManagementMode, ExifOrientationMode, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{IRandomAccessStream, InMemoryRandomAccessStream};
use windows::Storage::{CreationCollisionOption, FileAccessMode, StorageFile, StorageFolder};
use windows_core::{HSTRING, RuntimeType};

use crate::{Error, ImgFmt, Result};

const WAIT: Duration = Duration::from_secs(120);
const CANCEL_DRAIN: Duration = Duration::from_secs(5);

pub(crate) enum WaitOp<T> {
    Done(T),
    /// `released`: a operação WinRT já saiu de `AsyncStatus::Started` e foi fechada com `Close()`.
    Cancelled { released: bool },
    /// Falha em estado terminal (operação já encerrada e fechada com `Close()`).
    Failed(Error),
}

/// Espera uma operação do Windows terminar (sem travar para sempre).
pub(crate) fn wait<T: RuntimeType + 'static>(op: IAsyncOperation<T>) -> Result<T> {
    let t0 = Instant::now();
    while op.Status()? == AsyncStatus::Started {
        if t0.elapsed() > WAIT {
            let _ = op.Cancel();
            return Err(Error::new("O Windows demorou demais para converter.", "tempo esgotado"));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(op.GetResults()?)
}

/// Espera uma operação WinRT com suporte a cancelamento cooperativo.
/// Só chama `Close()` após sair de `AsyncStatus::Started` e só chama `GetResults()` antes de `Close()`.
pub(crate) fn wait_cancellable<T: RuntimeType + 'static>(op: IAsyncOperation<T>, cancel: &AtomicBool) -> Result<WaitOp<T>> {
    let started = Instant::now();
    let mut cancel_at: Option<Instant> = None;
    let mut timed_out = false;
    let timeout = || Error::new("O Windows demorou demais para converter.", "tempo esgotado");

    let status = loop {
        let status = match op.Status() {
            Ok(status) => status,
            Err(e) => {
                let _ = op.Cancel();
                return Err(e.into());
            }
        };
        if status != AsyncStatus::Started {
            break status;
        }
        if let Some(at) = cancel_at {
            if at.elapsed() >= CANCEL_DRAIN {
                return if timed_out { Err(timeout()) } else { Ok(WaitOp::Cancelled { released: false }) };
            }
        } else if cancel.load(Ordering::Acquire) || started.elapsed() >= WAIT {
            timed_out = !cancel.load(Ordering::Acquire);
            let _ = op.Cancel();
            cancel_at = Some(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(10));
    };

    let result = match status {
        AsyncStatus::Completed | AsyncStatus::Error => Some(op.GetResults()),
        AsyncStatus::Canceled => None,
        _ => {
            let _ = op.Cancel();
            return Err(Error::new("O Windows não conseguiu converter este arquivo.", "estado assíncrono inesperado"));
        }
    };
    let _ = op.Close();
    if timed_out {
        return Ok(WaitOp::Failed(timeout()));
    }
    if cancel.load(Ordering::Acquire) || cancel_at.is_some() || status == AsyncStatus::Canceled {
        return Ok(WaitOp::Cancelled { released: true });
    }
    Ok(match result {
        Some(Ok(v)) if status == AsyncStatus::Completed => WaitOp::Done(v),
        Some(Err(e)) => WaitOp::Failed(e.into()),
        _ => WaitOp::Failed(Error::new("O Windows não conseguiu converter este arquivo.", "operação WinRT em estado de erro")),
    })
}


pub(crate) fn wait_action(op: IAsyncAction) -> Result<()> {
    let t0 = Instant::now();
    while op.Status()? == AsyncStatus::Started {
        if t0.elapsed() > WAIT {
            let _ = op.Cancel();
            return Err(Error::new("O Windows demorou demais para converter.", "tempo esgotado"));
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(op.GetResults()?)
}

pub(crate) fn storage_file(p: &Path) -> Result<StorageFile> {
    wait(StorageFile::GetFileFromPathAsync(&HSTRING::from(p.as_os_str()))?)
}

pub(crate) fn storage_file_cancellable(p: &Path, cancel: &AtomicBool) -> Result<WaitOp<StorageFile>> {
    wait_cancellable(StorageFile::GetFileFromPathAsync(&HSTRING::from(p.as_os_str()))?, cancel)
}

/// Cria `out` (que ainda não existe) pelo caminho do Windows Runtime.
pub(crate) fn create_file(out: &Path) -> Result<StorageFile> {
    let folder = wait(StorageFolder::GetFolderFromPathAsync(&HSTRING::from(crate::parent(out).as_os_str()))?)?;
    let name = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    wait(folder.CreateFileAsync(&HSTRING::from(name), CreationCollisionOption::FailIfExists)?)
        .map_err(|e| Error::new("Não deu para gravar o arquivo nesta pasta.", e.detail))
}

fn load_pdf(src: &Path) -> Result<PdfDocument> {
    wait(PdfDocument::LoadFromFileAsync(&storage_file(src)?)?).map_err(|e| Error::new("Não deu para abrir este PDF (protegido por senha ou danificado).", e.detail))
}

/// Página desenhada com o dobro da resolução da tela (bom para ler e para o OCR).
fn render(doc: &PdfDocument, i: u32, encoder: windows_core::GUID, stream: &IRandomAccessStream) -> Result<()> {
    let page = doc.GetPage(i)?;
    let size = page.Size()?;
    let opts = PdfPageRenderOptions::new()?;
    opts.SetDestinationWidth(((size.Width * 2.0) as u32).clamp(200, 6000))?;
    opts.SetBitmapEncoderId(encoder)?;
    wait_action(page.RenderWithOptionsToStreamAsync(stream, &opts)?)
}

/// PDF → uma imagem por página. Mais de uma página: numa pasta com o nome do PDF.
pub(crate) fn pages(src: &Path, fmt: ImgFmt, progress: &(dyn Fn(f32) + Sync)) -> Result<Vec<PathBuf>> {
    let doc = load_pdf(src)?;
    let n = doc.PageCount()?;
    let stem = crate::stem(src);
    let dir = if n > 1 {
        let d = crate::free_path(&crate::parent(src), &stem, None);
        std::fs::create_dir_all(&d).map_err(|e| Error::new("Não deu para gravar o arquivo nesta pasta.", e))?;
        d
    } else {
        crate::parent(src)
    };
    let encoder = if fmt == ImgFmt::Jpg { BitmapEncoder::JpegEncoderId()? } else { BitmapEncoder::PngEncoderId()? };
    let mut out = Vec::new();
    for i in 0..n {
        let name = if n > 1 { format!("{} {:0w$}", stem, i + 1, w = n.to_string().len()) } else { stem.clone() };
        let path = crate::free_path(&dir, &name, Some(fmt.ext()));
        let file = create_file(&path)?;
        let stream = wait(file.OpenAsync(FileAccessMode::ReadWrite)?)?;
        render(&doc, i, encoder, &stream)?;
        let _ = wait(stream.FlushAsync()?);
        drop(stream);
        out.push(path);
        progress((i + 1) as f32 / n as f32);
    }
    // Várias páginas: devolve a pasta (é ela que aparece selecionada).
    Ok(if n > 1 { vec![dir] } else { out })
}

fn ocr_engine() -> Result<OcrEngine> {
    // O idioma do perfil primeiro; se ele não tiver leitor, qualquer um que o Windows tenha.
    OcrEngine::TryCreateFromUserProfileLanguages()
        .or_else(|_| OcrEngine::AvailableRecognizerLanguages()?.First()?.Current().and_then(|l| OcrEngine::TryCreateFromLanguage(&l)))
        .map_err(|e| Error::new("O leitor de texto do Windows não está instalado.", e))
}

/// Há algum idioma com leitor de texto (OCR) instalado no Windows?
pub fn ocr_available() -> bool {
    OcrEngine::AvailableRecognizerLanguages().and_then(|l| l.Size()).is_ok_and(|n| n > 0)
}

fn ocr_stream(engine: &OcrEngine, stream: &IRandomAccessStream) -> Result<String> {
    let dec = wait(BitmapDecoder::CreateAsync(stream)?).map_err(|e| Error::new("Não deu para abrir esta imagem (formato sem suporte no Windows).", e.detail))?;
    let (w, h) = (dec.PixelWidth()?, dec.PixelHeight()?);
    let max = OcrEngine::MaxImageDimension()?.max(1);
    let bmp: SoftwareBitmap = if w > max || h > max {
        let k = (max as f32 / w as f32).min(max as f32 / h as f32);
        let t = BitmapTransform::new()?;
        t.SetScaledWidth(((w as f32 * k) as u32).max(1))?;
        t.SetScaledHeight(((h as f32 * k) as u32).max(1))?;
        wait(dec.GetSoftwareBitmapTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied, &t, ExifOrientationMode::RespectExifOrientation, ColorManagementMode::DoNotColorManage)?)?
    } else {
        wait(dec.GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)?)?
    };
    let result = wait(engine.RecognizeAsync(&bmp)?)?;
    let mut text = String::new();
    for line in result.Lines()? {
        text.push_str(&line.Text()?.to_string_lossy());
        text.push('\n');
    }
    Ok(text)
}

/// Lê o texto de uma imagem (OCR do Windows), sem gravar nada.
pub fn ocr_image(src: &Path) -> Result<String> {
    let engine = ocr_engine()?;
    let stream = wait(storage_file(src)?.OpenAsync(FileAccessMode::Read)?)?;
    ocr_stream(&engine, &stream)
}

/// Imagem ou PDF → texto (.txt ao lado do original).
pub(crate) fn ocr(src: &Path, progress: &(dyn Fn(f32) + Sync)) -> Result<PathBuf> {
    let engine = ocr_engine()?;
    let mut text = String::new();
    if crate::kind(src) == crate::Kind::Pdf {
        let doc = load_pdf(src)?;
        let n = doc.PageCount()?;
        let png = BitmapEncoder::PngEncoderId()?;
        for i in 0..n {
            let mem = InMemoryRandomAccessStream::new()?;
            let stream: IRandomAccessStream = windows_core::Interface::cast(&mem)?;
            render(&doc, i, png, &stream)?;
            stream.Seek(0)?;
            if i > 0 {
                text.push('\n');
            }
            text.push_str(&ocr_stream(&engine, &stream)?);
            progress((i + 1) as f32 / n as f32);
        }
    } else {
        let stream = wait(storage_file(src)?.OpenAsync(FileAccessMode::Read)?)?;
        text = ocr_stream(&engine, &stream)?;
    }
    if text.trim().is_empty() {
        return Err(Error::new("Não achei texto para ler neste arquivo.", "OCR vazio"));
    }
    let out = crate::free_path(&crate::parent(src), &crate::stem(src), Some("txt"));
    crate::text::write_utf8(&out, &text.replace('\n', "\r\n"))?;
    Ok(out)
}

/// Imagens → um PDF só, uma página por imagem, no tamanho dela (96 ppp).
pub(crate) fn images_to_pdf(paths: &[PathBuf], progress: &(dyn Fn(f32) + Sync)) -> Result<PathBuf> {
    let wic = crate::image::factory()?;
    let mut pages = Vec::new();
    for (i, p) in paths.iter().enumerate() {
        let px = crate::image::load(&wic, p)?;
        let jpg = crate::image::encode_bytes(&wic, &px, ImgFmt::Jpg)?;
        pages.push((px.w, px.h, jpg));
        progress((i + 1) as f32 / paths.len() as f32 * 0.9);
    }
    let first = &paths[0];
    let stem = if paths.len() == 1 { crate::stem(first) } else { crate::parent(first).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| crate::stem(first)) };
    let out = crate::free_path(&crate::parent(first), &stem, Some("pdf"));
    std::fs::write(&out, pdf_bytes(&pages)).map_err(|e| Error::new("Não deu para gravar o arquivo nesta pasta.", e))?;
    Ok(out)
}

/// Monta o PDF: catálogo, páginas e uma imagem JPEG por página.
fn pdf_bytes(pages: &[(u32, u32, Vec<u8>)]) -> Vec<u8> {
    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    let n = pages.len();
    // Objetos: 1 catálogo, 2 páginas, depois 3 por página (página, conteúdo, imagem).
    let obj = |out: &mut Vec<u8>, offsets: &mut Vec<usize>, body: &[u8]| {
        offsets.push(out.len());
        let id = offsets.len();
        let _ = write!(out, "{id} 0 obj\n");
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    };
    obj(&mut out, &mut offsets, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", 3 + i * 3)).collect();
    obj(&mut out, &mut offsets, format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).as_bytes());
    for (i, (w, h, jpg)) in pages.iter().enumerate() {
        let (pw, ph) = (*w as f32 * 0.75, *h as f32 * 0.75);
        let (page, content, image) = (3 + i * 3, 4 + i * 3, 5 + i * 3);
        let _ = page;
        obj(&mut out, &mut offsets, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /XObject << /Im{i} {image} 0 R >> >> /Contents {content} 0 R >>").as_bytes());
        let draw = format!("q {pw:.2} 0 0 {ph:.2} 0 0 cm /Im{i} Do Q");
        obj(&mut out, &mut offsets, format!("<< /Length {} >>\nstream\n{draw}\nendstream", draw.len()).as_bytes());
        let mut img = format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n", jpg.len()).into_bytes();
        img.extend_from_slice(jpg);
        img.extend_from_slice(b"\nendstream");
        obj(&mut out, &mut offsets, &img);
    }
    let xref = out.len();
    let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", offsets.len() + 1);
    for o in &offsets {
        let _ = write!(out, "{o:010} 00000 n \n");
    }
    let _ = write!(out, "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", offsets.len() + 1);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(h: &[u8], n: &[u8]) -> usize {
        h.windows(n.len()).position(|w| w == n).unwrap()
    }

    #[test]
    fn pdf_has_valid_xref() {
        let b = pdf_bytes(&[(10, 20, vec![0xFF, 0xD8, 0xFF, 0xD9]), (30, 40, vec![0xFF, 0xD8, 0xFF, 0xD9])]);
        assert!(find(&b, b"/Count 2") > 0);
        // Cada deslocamento da tabela aponta para "N 0 obj".
        let sx = find(&b, b"startxref\n") + 10;
        let start: usize = std::str::from_utf8(&b[sx..]).unwrap().lines().next().unwrap().parse().unwrap();
        assert!(b[start..].starts_with(b"xref"));
        let table = std::str::from_utf8(&b[start..]).unwrap();
        for (i, line) in table.lines().skip(3).take(8).enumerate() {
            let off: usize = line[..10].parse().unwrap();
            assert!(b[off..].starts_with(format!("{} 0 obj", i + 1).as_bytes()), "objeto {}", i + 1);
        }
    }
}
