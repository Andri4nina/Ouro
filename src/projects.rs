//! The user's projects: the sub-folders of the project folders in config.

use crate::ears::Hidden;
use crate::words::{fold, words};
use std::path::{Path, PathBuf};
use std::process::Command;

pub fn list(dirs: &[String]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for d in dirs {
        if let Ok(rd) = std::fs::read_dir(d) {
            for e in rd.flatten() {
                if e.file_type().map(|t| t.is_dir()).unwrap_or(false)
                    && !e.file_name().to_string_lossy().starts_with('.')
                {
                    out.push(e.path());
                }
            }
        }
    }
    out.sort();
    out
}

pub fn name(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default()
}

/// The project whose name best matches what was said.
pub fn find(dirs: &[String], spoken: &str) -> Option<PathBuf> {
    let want = fold(spoken.trim());
    let want = want
        .strip_prefix("le projet ")
        .or(want.strip_prefix("projet "))
        .unwrap_or(&want)
        .to_string();
    let ws = words(&want);
    let flat = |s: &str| {
        fold(s)
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
    };
    let want_flat = flat(&want);
    list(dirs)
        .into_iter()
        .map(|p| {
            let n = fold(&name(&p));
            let s = if flat(&n) == want_flat {
                100
            } else if !ws.is_empty() && ws.iter().all(|w| n.contains(w.as_str())) {
                60 - (n.len() as i32 - want.len() as i32).abs().min(30)
            } else if !want_flat.is_empty() && flat(&n).contains(&want_flat) {
                40
            } else {
                0
            };
            (s, p)
        })
        .filter(|(s, _)| *s > 0)
        .max_by_key(|(s, _)| *s)
        .map(|(_, p)| p)
}

/// How to start a project, guessed from its files — at its root, or else in
/// the sub-folder that looks like its front end (smkw-ui, web, client…).
pub fn run_command(dir: &Path) -> Option<String> {
    if let Some(c) = run_here(dir) {
        return Some(c);
    }
    let mut subs: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| e.path())
        .filter(|p| !name(p).starts_with('.') && name(p) != "node_modules")
        .collect();
    let rank = |p: &PathBuf| {
        let n = fold(&name(p));
        ["ui", "web", "front", "client", "app", "site"]
            .iter()
            .position(|k| n.contains(k))
            .unwrap_or(99)
    };
    subs.sort_by_key(rank);
    subs.iter()
        .find_map(|s| run_here(s).map(|c| format!("cd \"{}\" && {c}", name(s))))
}

fn run_here(dir: &Path) -> Option<String> {
    let pkg = dir.join("package.json");
    if pkg.exists() {
        let text = std::fs::read_to_string(&pkg).unwrap_or_default();
        let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
        let scripts = json.get("scripts");
        for s in ["dev", "start", "serve", "preview"] {
            if scripts.and_then(|x| x.get(s)).is_some() {
                let run = if s == "start" {
                    "npm start".to_string()
                } else {
                    format!("npm run {s}")
                };
                return Some(if dir.join("node_modules").exists() {
                    run
                } else {
                    format!("npm install && {run}")
                });
            }
        }
    }
    if dir.join("Cargo.toml").exists() {
        return Some("cargo run".into());
    }
    if dir.join("manage.py").exists() {
        return Some("python manage.py runserver".into());
    }
    for f in ["main.py", "app.py", "run.py"] {
        if dir.join(f).exists() {
            return Some(format!("python {f}"));
        }
    }
    if dir.join("index.html").exists() {
        return Some("start \"\" index.html".into());
    }
    None
}

pub fn open_folder(dir: &Path) -> std::io::Result<()> {
    Command::new("explorer.exe").arg(dir).spawn()?;
    Ok(())
}

pub fn open_in_editor(dir: &Path) -> std::io::Result<()> {
    Command::new("cmd")
        .args(["/C", "code", "."])
        .current_dir(dir)
        .creation_flags_hidden()
        .spawn()?;
    Ok(())
}

/// Run in its own console window, which stays open.
pub fn run(dir: &Path, cmd: &str) -> std::io::Result<()> {
    let title = format!("Ouro - {}", name(dir));
    Command::new("cmd")
        .args(["/C", "start", &title, "cmd", "/K", cmd])
        .current_dir(dir)
        .creation_flags_hidden()
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_how_to_run() {
        let d = std::env::temp_dir().join(format!("ouro-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("package.json"), r#"{"scripts":{"dev":"vite"}}"#).unwrap();
        assert_eq!(
            run_command(&d).as_deref(),
            Some("npm install && npm run dev")
        );
        std::fs::create_dir_all(d.join("node_modules")).unwrap();
        assert_eq!(run_command(&d).as_deref(), Some("npm run dev"));
        std::fs::remove_dir_all(&d).unwrap();

        let m = std::env::temp_dir().join(format!("ouro-mono-{}", std::process::id()));
        std::fs::create_dir_all(m.join("api")).unwrap();
        std::fs::create_dir_all(m.join("smkw-ui").join("node_modules")).unwrap();
        std::fs::write(m.join("api").join("main.py"), "").unwrap();
        std::fs::write(
            m.join("smkw-ui").join("package.json"),
            r#"{"scripts":{"dev":"vite"}}"#,
        )
        .unwrap();
        assert_eq!(
            run_command(&m).as_deref(),
            Some("cd \"smkw-ui\" && npm run dev")
        );
        std::fs::remove_dir_all(&m).unwrap();
    }

    #[test]
    fn finds_projects_by_spoken_name() {
        let root = std::env::temp_dir().join(format!("ouro-proj-{}", std::process::id()));
        for n in ["Portfolio", "super mario kart web", "Ouro"] {
            std::fs::create_dir_all(root.join(n)).unwrap();
        }
        let dirs = vec![root.to_string_lossy().to_string()];
        assert_eq!(
            name(&find(&dirs, "le projet portfolio").unwrap()),
            "Portfolio"
        );
        assert_eq!(
            name(&find(&dirs, "mario kart").unwrap()),
            "super mario kart web"
        );
        assert!(find(&dirs, "zelda").is_none());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
