//! A plain log file: `%USERPROFILE%\.ouro\ouro.log` (kept under 1 MB).

use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn line(msg: &str) {
    let path = crate::config::home().join("ouro.log");
    if std::fs::metadata(&path)
        .map(|m| m.len() > 1_000_000)
        .unwrap_or(false)
    {
        let _ = std::fs::rename(&path, path.with_extension("log.old"));
    }
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(f, "{secs} {msg}");
    }
    eprintln!("[ouro] {msg}");
}
