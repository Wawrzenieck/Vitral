//! Caminhos do app em `%APPDATA%\Vitral`.

use std::path::PathBuf;

/// `%APPDATA%\Vitral` (criada se não existir).
pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let dir = base.join(crate::APP_NAME);
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// `%APPDATA%\Vitral\logs` (criada se não existir).
pub fn logs_dir() -> PathBuf {
    let dir = data_dir().join("logs");
    let _ = std::fs::create_dir_all(&dir);
    dir
}
