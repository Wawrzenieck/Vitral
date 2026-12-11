//! Documentos do Office pelo programa que a pessoa já tem: Word (por automação, escondido) ou
//! LibreOffice (modo sem janela). Sem nenhum dos dois, essas opções nem aparecem na roda.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::{DocFmt, Error, Result};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const LIMIT: Duration = Duration::from_secs(180);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Office {
    None,
    Word,
    LibreOffice(PathBuf),
}

impl Office {
    /// Procura o Word e o LibreOffice (rápido: só registro e arquivos; nada é aberto).
    pub fn detect() -> Office {
        if word_installed() {
            return Office::Word;
        }
        for var in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
            if let Some(pf) = std::env::var_os(var) {
                let p = PathBuf::from(pf).join("LibreOffice").join("program").join("soffice.exe");
                if p.exists() {
                    return Office::LibreOffice(p);
                }
            }
        }
        Office::None
    }

    pub fn available(&self) -> bool {
        *self != Office::None
    }

    pub(crate) fn convert(&self, src: &Path, fmt: DocFmt) -> Result<PathBuf> {
        let out = crate::free_path(&crate::parent(src), &crate::stem(src), Some(fmt.ext()));
        match self {
            Office::None => Err(Error::new("Este formato precisa do Word ou do LibreOffice.", "sem Office")),
            Office::Word => word(src, &out, fmt).map(|_| out),
            Office::LibreOffice(exe) => libre(exe, src, &out, fmt).map(|_| out),
        }
    }
}

fn word_installed() -> bool {
    use windows::Win32::System::Registry::{HKEY, HKEY_CLASSES_ROOT, KEY_READ, RegCloseKey, RegOpenKeyExW};
    let mut k = HKEY::default();
    unsafe {
        let ok = RegOpenKeyExW(HKEY_CLASSES_ROOT, windows_core::w!("Word.Application\\CLSID"), Some(0), KEY_READ, &mut k).is_ok();
        if ok {
            let _ = RegCloseKey(k);
        }
        ok
    }
}

fn wait(mut child: std::process::Child, what: &str) -> Result<()> {
    let t0 = Instant::now();
    loop {
        if let Some(st) = child.try_wait().map_err(|e| Error::new("Não deu para converter este documento.", e))? {
            return if st.success() { Ok(()) } else { Err(Error::new("Não deu para converter este documento.", format!("{what}: {st}"))) };
        }
        if t0.elapsed() > LIMIT {
            let _ = child.kill();
            return Err(Error::new("O Windows demorou demais para converter.", format!("{what}: tempo esgotado")));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Script do Word: abre só para leitura, salva no formato pedido e fecha sem perguntar nada.
const WORD_VBS: &str = r#"On Error Resume Next
Set w = CreateObject("Word.Application")
If Err.Number <> 0 Then WScript.Quit 2
w.Visible = False
w.DisplayAlerts = 0
Set d = w.Documents.Open(WScript.Arguments(0), False, True, False)
If Err.Number <> 0 Then
  w.Quit 0
  WScript.Quit 3
End If
d.SaveAs2 WScript.Arguments(1), CInt(WScript.Arguments(2)), False, "", False, "", False, False, False, False, False, 65001
r = Err.Number
d.Close 0
w.Quit 0
If r <> 0 Then WScript.Quit 4
WScript.Quit 0
"#;

fn word(src: &Path, out: &Path, fmt: DocFmt) -> Result<()> {
    // Códigos do Word: wdFormatPDF 17, Document (docx) 16, Document97 (doc) 0, ODT 23, RTF 6, texto 2.
    let code = match fmt {
        DocFmt::Pdf => 17,
        DocFmt::Docx => 16,
        DocFmt::Doc => 0,
        DocFmt::Odt => 23,
        DocFmt::Rtf => 6,
        DocFmt::Txt => 2,
    };
    let script = std::env::temp_dir().join(format!("vitral-word-{}.vbs", std::process::id()));
    std::fs::write(&script, WORD_VBS).map_err(|e| Error::new("Não deu para converter este documento.", e))?;
    let cscript = std::env::var_os("SystemRoot").map(|r| PathBuf::from(r).join("System32").join("cscript.exe")).unwrap_or_else(|| "cscript.exe".into());
    let child = Command::new(cscript)
        .arg("//nologo")
        .arg("//B")
        .arg(&script)
        .arg(src)
        .arg(out)
        .arg(code.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| Error::new("Não deu para converter este documento.", e));
    let r = child.and_then(|c| wait(c, "Word"));
    let _ = std::fs::remove_file(&script);
    if r.is_ok() && !out.exists() {
        return Err(Error::new("Não deu para converter este documento.", "Word não gerou o arquivo"));
    }
    r
}

fn libre(exe: &Path, src: &Path, out: &Path, fmt: DocFmt) -> Result<()> {
    // O LibreOffice grava "nome.ext" na pasta pedida: usa uma pasta temporária e depois move.
    let tmp = std::env::temp_dir().join(format!("vitral-libre-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| Error::new("Não deu para converter este documento.", e))?;
    let filter = match fmt {
        DocFmt::Txt => "txt:Text (encoded):UTF8".to_string(),
        f => f.ext().to_string(),
    };
    let mut cmd = Command::new(exe);
    cmd.args(["--headless", "--norestore", "--nolockcheck"]);
    if src.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
        // PDF abre no Writer (texto editável), não no Draw.
        cmd.arg("--infilter=writer_pdf_import");
    }
    let child = cmd
        .arg("--convert-to")
        .arg(&filter)
        .arg("--outdir")
        .arg(&tmp)
        .arg(src)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| Error::new("Não deu para converter este documento.", e));
    let r = child.and_then(|c| wait(c, "LibreOffice")).and_then(|_| {
        let made = tmp.join(format!("{}.{}", src.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(), fmt.ext()));
        std::fs::rename(&made, out)
            .or_else(|_| std::fs::copy(&made, out).map(|_| ()))
            .map_err(|e| Error::new("Não deu para converter este documento.", format!("LibreOffice não gerou o arquivo: {e}")))
    });
    let _ = std::fs::remove_dir_all(&tmp);
    r
}
