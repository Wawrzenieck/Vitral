//! Conversor de arquivos do Vitral.
//!
//! Usa só o que já vem no Windows: WIC (imagens), Windows.Data.Pdf (páginas de PDF), o leitor de
//! texto do Windows (OCR), Media Foundation (áudio e vídeo) e o `tar.exe` do sistema (ZIP, 7Z,
//! TAR, RAR). Documentos do Office (PDF ↔ DOCX/ODT/DOC) só com Word ou LibreOffice instalados.
//! Nada fica carregado: cada conversão roda numa thread curta e libera tudo ao terminar.

mod archive;
mod extra;
mod image;
mod media;
mod office;
mod packlib;
mod pdf;
pub mod photo;
mod record;
mod text;

use std::path::{Path, PathBuf};

pub use archive::{ArchiveItem, helper_main as archive_main, list as list_archive, set_helper as set_archive_helper, unpack};
pub use office::Office;
pub use media::{MediaBatch, run_media_batch};
pub use text::{TextBatch, run_text_batch};
pub use pdf::{ocr_available, ocr_image};
pub use record::{GifWriter, Mp4Writer};

/// Abre uma imagem qualquer (PNG, JPG, BMP...) como pixels BGRA de cima para baixo.
pub fn load_image(path: &Path) -> Result<(u32, u32, Vec<u8>)> {
    let wic = image::factory()?;
    let px = image::load(&wic, path)?;
    Ok((px.w, px.h, px.bgra))
}

/// Grava pixels BGRA (de cima para baixo) como PNG.
pub fn save_png(out: &Path, w: u32, h: u32, bgra: Vec<u8>) -> Result<()> {
    image::save_png(out, w, h, bgra)
}

/// JPG em memória (BGRA de cima para baixo; qualidade de 0 a 1).
pub fn encode_jpg(w: u32, h: u32, bgra: Vec<u8>, quality: f32) -> Result<Vec<u8>> {
    image::jpg_bytes(&image::factory()?, &image::Pixels { w, h, bgra }, quality)
}

/// Abre uma imagem que está na memória: (largura, altura, BGRA).
pub fn decode_image(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>)> {
    let px = image::decode(&image::factory()?, bytes)?;
    Ok((px.w, px.h, px.bgra))
}

/// Tamanhos de "comprimir até" (KB), do menor ao maior.
pub const FIT_KB: [u32; 4] = [200, 500, 1000, 2000];

/// "200 KB", "2 MB".
pub fn size_label(kb: u32) -> &'static str {
    match kb {
        200 => "200 KB",
        500 => "500 KB",
        1000 => "1 MB",
        _ => "2 MB",
    }
}

/// Cópia em PNG ao lado da imagem original.
pub fn to_png(src: &Path) -> Result<PathBuf> {
    image::convert(src, ImgFmt::Png)
}
/// O que este PC tem além do básico (procurado uma vez, ao abrir a roda).
#[derive(Clone, Debug)]
pub struct Caps {
    pub office: Office,
    pub ocr: bool,
}

impl Caps {
    pub fn detect() -> Caps {
        Caps { office: Office::detect(), ocr: ocr_available() }
    }
}

/// Que tipo de arquivo é (pela extensão).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Image,
    Pdf,
    Document,
    Text,
    Archive,
    Audio,
    Video,
    Folder,
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImgFmt {
    Png,
    Jpg,
    Bmp,
    Tiff,
    Gif,
    Ico,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pack {
    Zip,
    SevenZip,
    Tar,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediaFmt {
    Mp3,
    M4a,
    Wav,
    Flac,
    Mp4,
    Wmv,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DocFmt {
    Pdf,
    Docx,
    Doc,
    Odt,
    Rtf,
    Txt,
}

/// O que fazer com os arquivos escolhidos.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    /// Imagem → outra imagem.
    Image(ImgFmt),
    /// Imagens → um PDF só (uma página por imagem).
    ImagesToPdf,
    /// Foto grande → foto menor (1920 px no lado maior), para mandar por mensagem.
    Shrink,
    /// Imagem → JPG com no máximo tantos KB (limites de sites e formulários).
    Fit(u32),
    /// PDF → uma imagem por página.
    PdfPages(ImgFmt),
    /// Imagem ou PDF → texto, com o leitor de texto do Windows.
    Ocr,
    /// Arquivos e pastas → um arquivo compactado.
    Compress(Pack),
    /// Compactado → pasta.
    Extract,
    /// Compactado → outro formato compactado.
    Repack(Pack),
    /// Áudio ou vídeo → outro formato (ou só o áudio de um vídeo).
    Media(MediaFmt),
    /// Texto → RTF.
    TextToRtf,
    /// RTF, DOCX ou ODT → texto, sem Office.
    ToText,
    /// Documento → documento, pelo Word ou LibreOffice.
    Office(DocFmt),
}

impl ImgFmt {
    pub fn ext(self) -> &'static str {
        match self {
            ImgFmt::Png => "png",
            ImgFmt::Jpg => "jpg",
            ImgFmt::Bmp => "bmp",
            ImgFmt::Tiff => "tiff",
            ImgFmt::Gif => "gif",
            ImgFmt::Ico => "ico",
        }
    }
}

impl Pack {
    pub fn ext(self) -> &'static str {
        match self {
            Pack::Zip => "zip",
            Pack::SevenZip => "7z",
            Pack::Tar => "tar",
        }
    }

    fn from_ext(e: &str) -> Option<Self> {
        [Pack::Zip, Pack::SevenZip, Pack::Tar].into_iter().find(|p| p.ext() == e)
    }
}

impl MediaFmt {
    pub fn ext(self) -> &'static str {
        match self {
            MediaFmt::Mp3 => "mp3",
            MediaFmt::M4a => "m4a",
            MediaFmt::Wav => "wav",
            MediaFmt::Flac => "flac",
            MediaFmt::Mp4 => "mp4",
            MediaFmt::Wmv => "wmv",
        }
    }
}

impl DocFmt {
    pub fn ext(self) -> &'static str {
        match self {
            DocFmt::Pdf => "pdf",
            DocFmt::Docx => "docx",
            DocFmt::Doc => "doc",
            DocFmt::Odt => "odt",
            DocFmt::Rtf => "rtf",
            DocFmt::Txt => "txt",
        }
    }
}

impl Action {
    /// Extensão do resultado (`None` para "extrair", que gera uma pasta).
    pub fn ext(self) -> Option<&'static str> {
        Some(match self {
            Action::Image(f) | Action::PdfPages(f) => f.ext(),
            Action::ImagesToPdf => "pdf",
            Action::Shrink | Action::Fit(_) => "jpg",
            Action::Ocr | Action::ToText => "txt",
            Action::Compress(p) | Action::Repack(p) => p.ext(),
            Action::Extract => return None,
            Action::Media(m) => m.ext(),
            Action::TextToRtf => "rtf",
            Action::Office(d) => d.ext(),
        })
    }

    /// Nome curto na roda (os que não são extensões passam pela tradução).
    pub fn label(self) -> &'static str {
        match self {
            Action::Extract => "Extrair",
            Action::Ocr => "Texto",
            Action::Shrink => "Reduzir",
            Action::Fit(kb) => size_label(kb),
            a => match a.ext().unwrap_or("") {
                "png" => "PNG",
                "jpg" => "JPG",
                "bmp" => "BMP",
                "tiff" => "TIFF",
                "gif" => "GIF",
                "ico" => "ICO",
                "pdf" => "PDF",
                "txt" => "TXT",
                "zip" => "ZIP",
                "7z" => "7Z",
                "tar" => "TAR",
                "mp3" => "MP3",
                "m4a" => "M4A",
                "wav" => "WAV",
                "flac" => "FLAC",
                "mp4" => "MP4",
                "wmv" => "WMV",
                "rtf" => "RTF",
                "docx" => "DOCX",
                "doc" => "DOC",
                "odt" => "ODT",
                _ => "?",
            },
        }
    }

    /// Explicação curta (aparece no centro da roda ao passar o mouse).
    pub fn hint(self) -> &'static str {
        match self {
            Action::Image(ImgFmt::Ico) => "Ícone em 4 tamanhos",
            Action::Image(ImgFmt::Png) => "Sem perder qualidade",
            Action::Image(ImgFmt::Jpg) => "Menor, bom para fotos",
            Action::Image(ImgFmt::Bmp) => "Sem compressão",
            Action::Image(ImgFmt::Tiff) => "Para impressão",
            Action::Image(ImgFmt::Gif) => "Até 256 cores",
            Action::ImagesToPdf => "Junta tudo num PDF",
            Action::Shrink => "Menor, para mandar",
            Action::Fit(_) => "Comprime até caber",
            Action::PdfPages(_) => "Uma imagem por página",
            Action::Ocr => "Lê o texto da imagem",
            Action::Compress(Pack::SevenZip) | Action::Repack(Pack::SevenZip) => "Compacta mais que o ZIP",
            Action::Compress(_) | Action::Repack(_) => "Compactar",
            Action::Extract => "Extrair para uma pasta",
            Action::Media(MediaFmt::Mp3) => "Áudio que toca em tudo",
            Action::Media(MediaFmt::Flac) => "Áudio sem perder qualidade",
            Action::Media(MediaFmt::M4a | MediaFmt::Wav) => "Áudio",
            Action::Media(_) => "Vídeo",
            Action::TextToRtf | Action::ToText | Action::Office(_) => "Documento",
        }
    }
}

fn ext_of(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// Mesmo formato com outro nome (jpeg = jpg, tif = tiff).
fn same_ext(a: &str, b: &str) -> bool {
    let n = |e: &str| match e {
        "jpeg" | "jfif" | "jpe" => "jpg".to_string(),
        "tif" => "tiff".to_string(),
        e => e.to_string(),
    };
    n(a) == n(b)
}

pub fn kind(p: &Path) -> Kind {
    if p.is_dir() {
        return Kind::Folder;
    }
    match ext_of(p).as_str() {
        "png" | "jpg" | "jpeg" | "jfif" | "jpe" | "bmp" | "tif" | "tiff" | "gif" | "ico" | "heic" | "heif" | "avif" | "webp" | "dds" | "jxr" | "psd" | "psb" | "tga" | "qoi" | "ppm" | "pgm" | "pbm" => Kind::Image,
        "pdf" => Kind::Pdf,
        "doc" | "docx" | "odt" | "rtf" => Kind::Document,
        "txt" | "md" | "csv" | "log" => Kind::Text,
        "zip" | "7z" | "rar" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "cab" | "iso" => Kind::Archive,
        "mp3" | "wav" | "m4a" | "aac" | "wma" | "flac" | "ogg" | "opus" => Kind::Audio,
        "mp4" | "mov" | "avi" | "wmv" | "mkv" | "m4v" | "webm" | "3gp" => Kind::Video,
        _ => Kind::Other,
    }
}

/// O que dá para fazer com estes arquivos (no máximo 10, na ordem da roda).
pub fn targets(paths: &[PathBuf], caps: &Caps) -> Vec<Action> {
    let Some(first) = paths.first() else { return Vec::new() };
    let k = kind(first);
    let same = paths.iter().all(|p| kind(p) == k);
    // Formato que todos já têm (não aparece como opção).
    let own = {
        let e = ext_of(first);
        if paths.iter().all(|p| same_ext(&ext_of(p), &e)) { e } else { String::new() }
    };
    let packs = [Action::Compress(Pack::Zip), Action::Compress(Pack::SevenZip)];
    let has = caps.office.available();
    let mut v: Vec<Action> = if !same {
        vec![Action::Compress(Pack::Zip), Action::Compress(Pack::SevenZip), Action::Compress(Pack::Tar)]
    } else {
        match k {
            Kind::Image => {
                let mut v = vec![Action::Image(ImgFmt::Png), Action::Image(ImgFmt::Jpg), Action::Shrink, Action::ImagesToPdf, Action::Image(ImgFmt::Ico), Action::Ocr];
                v.extend([ImgFmt::Gif, ImgFmt::Tiff, ImgFmt::Bmp].into_iter().map(Action::Image));
                v.extend(packs);
                v
            }
            Kind::Pdf => {
                let mut v = vec![Action::PdfPages(ImgFmt::Png), Action::PdfPages(ImgFmt::Jpg)];
                if has {
                    v.extend([Action::Office(DocFmt::Docx), Action::Office(DocFmt::Odt), Action::Office(DocFmt::Rtf), Action::Office(DocFmt::Txt)]);
                }
                v.push(Action::Ocr);
                v.extend(packs);
                v
            }
            Kind::Document => {
                let mut v = Vec::new();
                if has {
                    v.extend([DocFmt::Pdf, DocFmt::Docx, DocFmt::Doc, DocFmt::Odt, DocFmt::Rtf, DocFmt::Txt].into_iter().map(Action::Office));
                } else if own != "doc" {
                    // RTF, DOCX e ODT viram texto sem Office (o DOC antigo é binário).
                    v.push(Action::ToText);
                }
                v.extend(packs);
                v
            }
            Kind::Text => {
                let mut v = vec![Action::TextToRtf];
                if has {
                    v.extend([Action::Office(DocFmt::Pdf), Action::Office(DocFmt::Docx), Action::Office(DocFmt::Odt)]);
                }
                v.extend(packs);
                v
            }
            Kind::Archive => vec![Action::Extract, Action::Repack(Pack::Zip), Action::Repack(Pack::SevenZip), Action::Repack(Pack::Tar)],
            Kind::Audio => {
                let mut v: Vec<Action> = [MediaFmt::Mp3, MediaFmt::M4a, MediaFmt::Wav, MediaFmt::Flac].into_iter().map(Action::Media).collect();
                v.extend(packs);
                v
            }
            Kind::Video => {
                let mut v: Vec<Action> = [MediaFmt::Mp4, MediaFmt::Wmv, MediaFmt::Mp3, MediaFmt::M4a].into_iter().map(Action::Media).collect();
                v.extend(packs);
                v
            }
            Kind::Folder | Kind::Other => vec![Action::Compress(Pack::Zip), Action::Compress(Pack::SevenZip), Action::Compress(Pack::Tar)],
        }
    };
    if !caps.ocr {
        v.retain(|a| *a != Action::Ocr);
    }
    // Tira o formato que o arquivo já tem (PNG → PNG, ZIP → ZIP…).
    v.retain(|a| match a {
        Action::Repack(_) | Action::Image(_) | Action::Media(_) | Action::Office(_) | Action::TextToRtf => !a.ext().is_some_and(|e| same_ext(e, &own)),
        _ => true,
    });
    v.truncate(10);
    v
}

/// Segunda volta da roda, depois de "Reduzir": foto menor ou um limite de tamanho.
pub fn shrink_options() -> Vec<Action> {
    std::iter::once(Action::Shrink).chain(FIT_KB.into_iter().map(Action::Fit)).collect()
}

/// Caminho livre ao lado do original: "nome.ext", "nome (2).ext"…
pub fn free_path(dir: &Path, stem: &str, ext: Option<&str>) -> PathBuf {
    let name = |n: u32| {
        let s = if n == 1 { stem.to_string() } else { format!("{stem} ({n})") };
        match ext {
            Some(e) => dir.join(format!("{s}.{e}")),
            None => dir.join(s),
        }
    };
    (1..10_000).map(name).find(|p| !p.exists()).unwrap_or_else(|| name(10_000))
}

/// Nome sem extensão ("foto.tar.gz" → "foto").
pub(crate) fn stem(p: &Path) -> String {
    let s = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "arquivo".into());
    s.strip_suffix(".tar").map(str::to_string).unwrap_or(s)
}

pub(crate) fn parent(p: &Path) -> PathBuf {
    p.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."))
}

/// Erro para quem usa: uma frase curta (traduzível) e o detalhe técnico, que vai só para o log.
#[derive(Debug)]
pub struct Error {
    pub message: &'static str,
    pub detail: String,
}

impl Error {
    pub fn new(message: &'static str, detail: impl std::fmt::Display) -> Self {
        Error { message, detail: detail.to_string() }
    }
}

impl From<windows_core::Error> for Error {
    fn from(e: windows_core::Error) -> Self {
        Error::new("O Windows não conseguiu converter este arquivo.", e)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Converte. `progress` recebe de 0 a 1 (pode ser chamado de outra thread de trabalho).
/// Roda na thread de quem chama: nunca na thread da interface.
pub fn run(action: Action, paths: &[PathBuf], office: &Office, progress: &(dyn Fn(f32) + Sync)) -> Result<Vec<PathBuf>> {
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    if matches!(action, Action::TextToRtf | Action::ToText) {
        return run_text_batch(action, paths, progress, &std::sync::atomic::AtomicBool::new(false)).map(|batch| batch.files);
    }
    if matches!(action, Action::Media(_)) {
        return media::run_media_batch_inner(action, paths, progress, &std::sync::atomic::AtomicBool::new(false)).map(|batch| batch.files);
    }
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let n = paths.len() as f32;
    let each = |i: usize, f: &dyn Fn(&Path, &(dyn Fn(f32) + Sync)) -> Result<Vec<PathBuf>>| -> Result<Vec<PathBuf>> {
        let base = i as f32 / n;
        let p = move |x: f32| progress(base + x.clamp(0.0, 1.0) / n);
        f(&paths[i], &p)
    };
    let mut out = Vec::new();
    match action {
        Action::ImagesToPdf => out.push(pdf::images_to_pdf(paths, progress)?),
        Action::Compress(p) => out.push(archive::compress(paths, p, &mut |k| progress(k))?),
        _ => {
            for i in 0..paths.len() {
                let r = each(i, &|src, prog| match action {
                    Action::Image(f) => image::convert(src, f).map(|p| vec![p]),
                    Action::Shrink => image::shrink(src).map(|p| vec![p]),
                    Action::Fit(kb) => image::fit(src, kb).map(|p| vec![p]),
                    Action::PdfPages(f) => pdf::pages(src, f, prog),
                    Action::Ocr => pdf::ocr(src, prog).map(|p| vec![p]),
                    Action::Extract => archive::extract(src, &mut |k| prog(k)).map(|p| vec![p]),
                    Action::Repack(p) => archive::repack(src, p, &mut |k| prog(k)).map(|p| vec![p]),

                    Action::Office(d) => office.convert(src, d).map(|p| vec![p]),
                    Action::ImagesToPdf | Action::Compress(_) | Action::Media(_) | Action::TextToRtf | Action::ToText => unreachable!(),
                })?;
                out.extend(r);
                progress((i + 1) as f32 / n);
            }
        }
    }
    progress(1.0);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_skip_own_format() {
        let none = Caps { office: Office::None, ocr: true };
        let t = targets(&[PathBuf::from("foto.jpeg")], &none);
        assert!(!t.contains(&Action::Image(ImgFmt::Jpg)));
        assert!(t.contains(&Action::Image(ImgFmt::Png)));
        assert!(t.contains(&Action::ImagesToPdf));
        assert!(t.len() <= 10);
        let t = targets(&[PathBuf::from("a.zip")], &none);
        assert_eq!(t[0], Action::Extract);
        assert!(!t.contains(&Action::Repack(Pack::Zip)));
        // Misturados: só compactar.
        let t = targets(&[PathBuf::from("a.png"), PathBuf::from("b.mp3")], &none);
        assert!(t.iter().all(|a| matches!(a, Action::Compress(_))));
        // Sem Office, PDF não vira DOCX.
        let t = targets(&[PathBuf::from("a.pdf")], &none);
        assert!(!t.iter().any(|a| matches!(a, Action::Office(_))));
        let t = targets(&[PathBuf::from("a.pdf")], &Caps { office: Office::Word, ocr: false });
        assert!(t.contains(&Action::Office(DocFmt::Docx)));
        assert!(!t.contains(&Action::Ocr));
    }

    #[test]
    fn free_path_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("vitral-conv-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.png"), b"x").unwrap();
        assert_eq!(free_path(&dir, "a", Some("png")), dir.join("a (2).png"));
        assert_eq!(free_path(&dir, "b", Some("png")), dir.join("b.png"));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(stem(Path::new("x/foto.tar.gz")), "foto");
    }
}

/// Teste com arquivos de verdade (rodar à mão: `VITRAL_CONV_IMG=foto.png cargo test -p vitral-convert -- --ignored`).
#[cfg(test)]
mod real {
    use super::*;

    #[test]
    #[ignore]
    fn real_files() {
        let img = PathBuf::from(std::env::var("VITRAL_CONV_IMG").expect("VITRAL_CONV_IMG"));
        let dir = std::env::temp_dir().join(format!("vitral-real-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("tela.png");
        std::fs::copy(&img, &a).unwrap();
        let none = |_: f32| {};
        let pdf = run(Action::ImagesToPdf, &[a.clone(), a.clone()], &Office::None, &none).unwrap();
        println!("PDF: {:?} {} bytes", pdf, std::fs::metadata(&pdf[0]).unwrap().len());
        let pages = run(Action::PdfPages(ImgFmt::Png), &pdf, &Office::None, &none).unwrap();
        println!("páginas: {:?} -> {:?}", pages, std::fs::read_dir(&pages[0]).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>());
        match run(Action::Ocr, &[a.clone()], &Office::None, &none) {
            Ok(txt) => println!("OCR imagem:\n{}", std::fs::read_to_string(&txt[0]).unwrap()),
            Err(e) => println!("OCR: {} ({}) — disponível: {}", e.message, e.detail, ocr_available()),
        }
        let wav = dir.join("som.wav");
        std::fs::copy(r"C:\Windows\Media\Alarm01.wav", &wav).unwrap();
        for m in [MediaFmt::Mp3, MediaFmt::M4a, MediaFmt::Flac] {
            let last = std::sync::Mutex::new(0.0f32);
            let p = |x: f32| *last.lock().unwrap() = x;
            let out = run(Action::Media(m), &[wav.clone()], &Office::None, &p).unwrap();
            println!("{m:?}: {:?} {} bytes", out[0].file_name().unwrap(), std::fs::metadata(&out[0]).unwrap().len());
        }
        println!("Office: {:?}", Office::detect());
        println!("pasta: {}", dir.display());
    }
}
