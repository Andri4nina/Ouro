//! Finding things on the disks by name — documents, slideshows, folders,
//! shortcuts, programs, media — and starting slideshows.
//!
//! The disks are indexed in the background at start-up and again every ten
//! minutes, so a search never waits on a scan; a search that finds nothing
//! re-reads the disks once, so something created a minute ago is found too.

use crate::ears::Hidden;
use crate::words::{fold, words};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const DOCS: &[&str] = &[
    "pptx", "ppt", "ppsx", "pps", "pdf", "docx", "doc", "odt", "xlsx", "xls", "csv", "txt", "md",
    "odp",
];
/// Also indexed, for "lance …" / "ouvre …" of anything.
const OTHER: &[&str] = &[
    "lnk", "url", "exe", "bat", "cmd", "ps1", "html", "mp4", "mkv", "avi", "mov", "mp3", "wav",
    "flac", "jpg", "jpeg", "png", "gif", "zip", "rar", "7z", "iso", "blend", "psd", "fig",
];
/// Things that run code when opened: Ouro asks before starting them.
pub const PROGRAMS: &[&str] = &["exe", "bat", "cmd", "ps1", "msi", "vbs", "py", "jar"];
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

#[derive(Clone)]
pub struct Entry {
    pub path: PathBuf,
    pub dir: bool,
}

struct Index {
    entries: Vec<Entry>,
    built: Instant,
}

static INDEX: OnceLock<Mutex<Option<Index>>> = OnceLock::new();

fn index() -> &'static Mutex<Option<Index>> {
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
            "Music",
            "Videos",
        ] {
            let p = home.join(sub);
            if p.is_dir() {
                r.push(p);
            }
        }
    }
    let public = PathBuf::from(r"C:\Users\Public\Desktop");
    if public.is_dir() {
        r.push(public);
    }
    for d in b'D'..=b'J' {
        let p = PathBuf::from(format!("{}:\\", d as char));
        if p.is_dir() {
            r.push(p);
        }
    }
    r
}

fn build() {
    let t = Instant::now();
    let mut found = Vec::new();
    let mut dirs = 0usize;
    for root in roots() {
        walk(&root, 0, &mut found, &mut dirs);
    }
    crate::log::line(&format!(
        "index : {} éléments dans {} dossiers en {} ms",
        found.len(),
        dirs,
        t.elapsed().as_millis()
    ));
    *index().lock().unwrap() = Some(Index {
        entries: found,
        built: Instant::now(),
    });
}

/// Build the index on a background thread, then keep it fresh.
pub fn start_indexing() {
    std::thread::spawn(|| loop {
        build();
        std::thread::sleep(std::time::Duration::from_secs(600));
    });
}

/// Re-read the disks now, unless the index is less than a minute old.
pub fn refresh() {
    let fresh = index()
        .lock()
        .unwrap()
        .as_ref()
        .map(|i| i.built.elapsed().as_secs() < 60)
        .unwrap_or(false);
    if !fresh {
        build();
    }
}

fn walk(dir: &Path, depth: usize, out: &mut Vec<Entry>, dirs: &mut usize) {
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
                out.push(Entry {
                    path: e.path(),
                    dir: true,
                });
                walk(&e.path(), depth + 1, out, dirs);
            }
        } else if ft.is_file() && !name.starts_with("~$") {
            if let Some(ext) = name.rsplit('.').next() {
                if DOCS.contains(&ext) || OTHER.contains(&ext) {
                    out.push(Entry {
                        path: e.path(),
                        dir: false,
                    });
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

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Slides,
    Docs,
    Any,
}

fn ext_of(p: &Path) -> String {
    p.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default()
}

pub fn is_program(p: &Path) -> bool {
    PROGRAMS.contains(&ext_of(p).as_str())
}

fn is_slides(p: &Path) -> bool {
    matches!(
        p.extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .as_deref(),
        Some("pptx" | "ppt" | "ppsx" | "pps" | "odp")
    )
}

/// Best matches for a spoken description, best first, with their score.
pub fn search_scored(query: &str, kind: Kind) -> Option<Vec<(i32, PathBuf)>> {
    let guard = index().lock().unwrap();
    let all = &guard.as_ref()?.entries;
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
        "dossier",
        "lance",
        "ouvre",
    ];
    let q: Vec<String> = words(query)
        .into_iter()
        .filter(|w| !stop.contains(&w.as_str()))
        .collect();
    let whole = q.join(" ");
    let mut scored: Vec<(i32, &PathBuf)> = all
        .iter()
        .filter(|e| match kind {
            Kind::Slides => !e.dir && is_slides(&e.path),
            Kind::Docs => !e.dir && DOCS.contains(&ext_of(&e.path).as_str()),
            Kind::Any => true,
        })
        .map(|e| &e.path)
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
            // The exact name beats a name that merely contains the words.
            let flat = |x: &str| {
                x.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
            };
            if s > 0 && (flat(&stem) == flat(&whole) || flat(&stem) == flat(&fold(query))) {
                s += 20;
            }
            // Every word said, stop words included, in the name: a closer match.
            if s > 0 && words(query).iter().all(|w| stem.contains(w.as_str())) {
                s += 5;
            }
            // To launch something, a shortcut is what one means.
            if s > 0 && kind == Kind::Any && matches!(ext_of(p).as_str(), "lnk" | "url") {
                s += 3;
            }
            (s > 0).then_some((s, p))
        })
        .collect();
    let top = scored.iter().map(|(s, _)| *s).max().unwrap_or(0);
    scored.retain(|(s, _)| *s == top);
    // Among equals, the shallowest path, then the most recently changed.
    let mut best: Vec<(usize, std::time::SystemTime, PathBuf)> = scored
        .into_iter()
        .map(|(_, p)| {
            (
                p.components().count(),
                std::fs::metadata(p)
                    .and_then(|m| m.modified())
                    .unwrap_or(std::time::UNIX_EPOCH),
                p.clone(),
            )
        })
        .collect();
    best.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    Some(best.into_iter().take(5).map(|(_, _, p)| (top, p)).collect())
}

/// What "lance <name>" may open from the disks: shortcuts and programs that
/// match, or anything named exactly so, not buried in a project's sources.
pub fn search_launchable(query: &str) -> Search {
    let pick = || -> Option<Vec<PathBuf>> {
        let v = search_scored(query, Kind::Any)?;
        Some(
            v.into_iter()
                .filter(|(s, p)| {
                    let launch = matches!(ext_of(p).as_str(), "lnk" | "url") || is_program(p);
                    let exact = *s >= 30;
                    let shallow = p.components().count() <= 5;
                    (launch && *s >= 10) || (exact && shallow)
                })
                .map(|(_, p)| p)
                .collect(),
        )
    };
    match pick() {
        None => Search::NotReady,
        Some(v) if !v.is_empty() => Search::Found(v),
        Some(_) => {
            refresh();
            match pick() {
                Some(v) if !v.is_empty() => Search::Found(v),
                _ => Search::None,
            }
        }
    }
}

/// Best matches; if nothing matches, the disks are read again once.
pub fn search(query: &str, kind: Kind) -> Search {
    match search_scored(query, kind) {
        None => Search::NotReady,
        Some(v) if !v.is_empty() => Search::Found(v.into_iter().map(|(_, p)| p).collect()),
        Some(_) => {
            refresh();
            match search_scored(query, kind) {
                Some(v) if !v.is_empty() => Search::Found(v.into_iter().map(|(_, p)| p).collect()),
                _ => Search::None,
            }
        }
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
