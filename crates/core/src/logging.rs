//! Log local com rotação: `logs\<nome>.log`, `.1.log`, `.2.log`, cada um com até 1 MB.
//! Sem dependências: usa o relógio local do Windows para o carimbo de hora.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

use log::{LevelFilter, Log, Metadata, Record};
use windows::Win32::System::SystemInformation::GetLocalTime;

const MAX_BYTES: u64 = 1024 * 1024;
const KEEP: u32 = 2; // além do arquivo atual

struct Inner {
    file: Option<File>,
    written: u64,
}

pub struct RotatingLogger {
    base: PathBuf,
    name: String,
    inner: Mutex<Inner>,
    level: LevelFilter,
}

impl RotatingLogger {
    fn path(&self, idx: u32) -> PathBuf {
        if idx == 0 {
            self.base.join(format!("{}.log", self.name))
        } else {
            self.base.join(format!("{}.{}.log", self.name, idx))
        }
    }

    fn rotate(&self, inner: &mut Inner) {
        inner.file = None;
        let _ = std::fs::remove_file(self.path(KEEP));
        for i in (0..KEEP).rev() {
            let _ = std::fs::rename(self.path(i), self.path(i + 1));
        }
        inner.file = OpenOptions::new().create(true).append(true).open(self.path(0)).ok();
        inner.written = 0;
    }
}

impl Log for RotatingLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= self.level
    }

    fn log(&self, record: &Record) {
        if !self.enabled(record.metadata()) {
            return;
        }
        let t = unsafe { GetLocalTime() };
        let line = format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} [{:5}] {}: {}\r\n",
            t.wYear,
            t.wMonth,
            t.wDay,
            t.wHour,
            t.wMinute,
            t.wSecond,
            t.wMilliseconds,
            record.level(),
            record.target(),
            record.args()
        );
        if cfg!(debug_assertions) {
            eprint!("{line}");
        }
        let Ok(mut inner) = self.inner.lock() else { return };
        // O arquivo não abriu ao ligar (ao entrar no Windows a pasta pode estar ocupada por um
        // instante): tenta de novo, senão o processo inteiro ficaria sem log.
        if inner.file.is_none() {
            inner.file = OpenOptions::new().create(true).append(true).open(self.path(0)).ok();
            inner.written = inner.file.as_ref().and_then(|f| f.metadata().ok()).map(|m| m.len()).unwrap_or(0);
        }
        if inner.written + line.len() as u64 > MAX_BYTES {
            self.rotate(&mut inner);
        }
        if let Some(f) = inner.file.as_mut() {
            if f.write_all(line.as_bytes()).is_ok() {
                inner.written += line.len() as u64;
            }
        }
    }

    fn flush(&self) {
        if let Ok(mut inner) = self.inner.lock() {
            if let Some(f) = inner.file.as_mut() {
                let _ = f.flush();
            }
        }
    }
}

/// Liga o log do processo. `name` vira o nome do arquivo (ex.: "vitral").
pub fn init(name: &str, level: LevelFilter) {
    let base = crate::paths::logs_dir();
    let path0 = base.join(format!("{name}.log"));
    let file = OpenOptions::new().create(true).append(true).open(&path0).ok();
    let written = file.as_ref().and_then(|f| f.metadata().ok()).map(|m| m.len()).unwrap_or(0);
    let logger: &'static RotatingLogger = Box::leak(Box::new(RotatingLogger {
        base,
        name: name.to_owned(),
        inner: Mutex::new(Inner { file, written }),
        level,
    }));
    if log::set_logger(logger).is_ok() {
        log::set_max_level(level);
    }
}
