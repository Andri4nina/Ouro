//! Finding documents by name (PowerPoint first), and slideshows.
//!
//! The disks are indexed once in the background at start-up, so a search
//! never waits on a scan; until the index is ready, searches say so.

use crate::ears::Hidden;
use crate::words::{fold, words};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const KEEP: &[&str] = &[
    "pptx", "ppt", "ppsx", "pps", "pdf", "docx", "doc", "odt", "xlsx", "xls", "csv", "txt", "md",
    "odp",
];
const SKIP: &[&str] = &[
    "node_modules",
    ".git",
    "target",
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "appdata",
    "$recycle.bin",
    "system volume information",
    ".venv",
    "venv",
    "__pycache__",
    "dist",
    "build",
    ".next",
    ".cache",
    "library",
    "vendor",
    "obj",
    "bin",
    ".gradle",
    ".idea",
    "packages",
];
const MAX_DEPTH: usize = 9;

static INDEX: OnceLock<Mutex<Option<Vec<PathBuf>>>> = OnceLock::new();

fn index() -> &'static Mutex<Option<Vec<PathBuf>>> {
    INDEX.get_or_init(|| Mutex::new(None))
}

fn roots() -> Vec<PathBuf> {
    let mut r = Vec::new();
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for sub in [
            "Desktop",
            "Bureau",
            "Documents",
            "Downloads",
            "Téléchargements",
            "OneDrive",
            "Pictures",
        ] {
            let p = home.join(sub);
            if p.is_dir() {
                r.push(p);
            }
        }
    }
    for d in b'D'..=b'J' {
        let p = PathBuf::from(format!("{}:\\", d as char));
        if p.is_dir() {
            r.push(p);
        }
    }
    r
}

/// Build the index on a background thread.
pub fn start_indexing() {
    std::thread::spawn(|| {
        let t = Instant::now();
        let mut found = Vec::new();
        let mut dirs = 0usize;
        for root in roots() {
            walk(&root, 0, &mut found, &mut dirs);
        }
        crate::log::line(&format!(
            "index : {} documents dans {} dossiers en {} ms",
            found.len(),
            dirs,
            t.elapsed().as_millis()
        ));
        *index().lock().unwrap() = Some(found);
    });
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>, dirs: &mut usize) {
    if depth > MAX_DEPTH {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    *dirs += 1;
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        let name = e.file_name().to_string_lossy().to_lowercase();
        if ft.is_dir() {
            if !name.starts_with('.') && !name.starts_with('$') && !SKIP.contains(&name.as_str()) {
                walk(&e.path(), depth + 1, out, dirs);
            }
        } else if ft.is_file() && !name.starts_with("~$") {
            if let Some(ext) = name.rsplit('.').next() {
                if KEEP.contains(&ext) {
                    out.push(e.path());
                }
            }
        }
    }
}

pub enum Search {
    NotReady,
    None,
    Found(Vec<PathBuf>),
}

fn is_slides(p: &Path) -> bool {
    matches!(
        p.extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .as_deref(),
        Some("pptx" | "ppt" | "ppsx" | "pps" | "odp")
    )
}

/// Best matches for a spoken description, best first.
pub fn search(query: &str, slides_only: bool) -> Search {
    let guard = index().lock().unwrap();
    let Some(all) = guard.as_ref() else {
        return Search::NotReady;
    };
    let stop = [
        "le",
        "la",
        "les",
        "de",
        "du",
        "des",
        "ma",
        "mon",
        "mes",
        "sur",
        "un",
        "une",
        "fichier",
        "presentation",
        "powerpoint",
        "diaporama",
        "document",
        "pdf",
        "d'",
        "l'",
    ];
    let q: Vec<String> = words(query)
        .into_iter()
        .filter(|w| !stop.contains(&w.as_str()))
        .collect();
    let mut scored: Vec<(i32, &PathBuf)> = all
        .iter()
        .filter(|p| !slides_only || is_slides(p))
        .filter_map(|p| {
            let stem = fold(&p.file_stem()?.to_string_lossy());
            let parent = fold(&p.parent()?.to_string_lossy());
            let mut s = 0;
            for w in &q {
                if stem.contains(w.as_str()) {
                    s += 10;
                } else if parent.contains(w.as_str()) {
                    s += 4;
                }
            }
            if q.is_empty() {
                s = 1;
            }
            (s > 0).then_some((s, p))
        })
        .collect();
    let top = scored.iter().map(|(s, _)| *s).max().unwrap_or(0);
    scored.retain(|(s, _)| *s == top);
    // Among equals, the most recently changed first.
    let mut best: Vec<(std::time::SystemTime, PathBuf)> = scored
        .into_iter()
        .map(|(_, p)| {
            (
                std::fs::metadata(p)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH),
                p.clone(),
            )
        })
        .collect();
    best.sort_by(|a, b| b.0.cmp(&a.0));
    if best.is_empty() {
        Search::None
    } else {
        Search::Found(best.into_iter().take(5).map(|(_, p)| p).collect())
    }
}

fn powerpoint() -> Option<PathBuf> {
    let out = Command::new("reg")
        .args([
            "query",
            r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\powerpnt.exe",
            "/ve",
        ])
        .creation_flags_hidden()
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    let line = text.lines().find(|l| l.contains("REG_SZ"))?;
    let path = line
        .split("REG_SZ")
        .nth(1)?
        .trim()
        .trim_matches('"')
        .to_string();
    let p = PathBuf::from(path);
    p.exists().then_some(p)
}

/// Start a slideshow full screen (PowerPoint), or open the file if PowerPoint
/// is not installed.
pub fn slideshow(path: &Path) -> std::io::Result<()> {
    if let Some(pp) = powerpoint() {
        Command::new(pp).arg("/S").arg(path).spawn()?;
        Ok(())
    } else {
        crate::apps::open_target(&path.to_string_lossy())
    }
}

/// A name to say out loud for a file.
pub fn spoken_name(p: &Path) -> String {
    p.file_stem()
        .map(|s| s.to_string_lossy().replace(['_', '-'], " "))
        .unwrap_or_default()
}
