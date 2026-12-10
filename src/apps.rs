//! Opening the applications of the Start menu by their spoken name.

use crate::ears::Hidden;
use crate::words::fold;
use serde::Deserialize;
use std::process::Command;
use std::sync::Mutex;
use std::time::Instant;

#[derive(Debug, Clone, Deserialize)]
pub struct App {
    #[serde(rename = "Name")]
    pub name: String,
    #[serde(rename = "AppID")]
    pub id: String,
}

static CATALOGUE: Mutex<Option<(Vec<App>, Instant)>> = Mutex::new(None);

/// Everything in the Start menu (read once, ~1 s).
/// The Start menu's apps, read once and re-read by `refresh`.
pub fn catalogue() -> Vec<App> {
    let mut c = CATALOGUE.lock().unwrap();
    if c.is_none() {
        *c = Some((read_catalogue(), Instant::now()));
    }
    c.as_ref().unwrap().0.clone()
}

/// Re-read the Start menu (a program installed a minute ago), at most once a minute.
pub fn refresh() {
    let stale = CATALOGUE
        .lock()
        .unwrap()
        .as_ref()
        .map_or(true, |(_, t)| t.elapsed().as_secs() >= 60);
    if stale {
        let apps = read_catalogue();
        *CATALOGUE.lock().unwrap() = Some((apps, Instant::now()));
    }
}

fn read_catalogue() -> Vec<App> {
    {
        let out = Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-StartApps | ConvertTo-Json -Compress",
            ])
            .creation_flags_hidden()
            .output();
        let mut apps: Vec<App> = match out {
            Ok(o) => serde_json::from_slice(&o.stdout).unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        // Scripts and uninstallers are not apps one asks for.
        apps.retain(|a| {
            let n = fold(&a.name);
            !n.contains("uninstall")
                && !n.contains("desinstall")
                && !a.id.ends_with(".bat")
                && !a.id.ends_with(".ps1")
        });
        crate::log::line(&format!("{} applications au menu Démarrer", apps.len()));
        apps
    }
}

/// What people say → a name in the Start menu (or a command).
const SPOKEN: &[(&str, &str)] = &[
    ("vs code", "visual studio code"),
    ("vscode", "visual studio code"),
    ("code", "visual studio code"),
    ("calculette", "calculatrice"),
    ("calculator", "calculatrice"),
    ("bloc note", "bloc-notes"),
    ("bloc notes", "bloc-notes"),
    ("notepad", "bloc-notes"),
    ("edge", "microsoft edge"),
    ("chrome", "google chrome"),
    ("word", "word"),
    ("excel", "excel"),
    ("powerpoint", "powerpoint"),
    ("terminal", "terminal"),
    ("invite de commande", "invite de commandes"),
    ("explorateur", "explorateur de fichiers"),
    ("fichiers", "explorateur de fichiers"),
    ("parametres", "parametres"),
    ("reglages", "parametres"),
    ("musique", "spotify"),
];

/// Built-ins that are not always listed by Get-StartApps.
const EXTRAS: &[(&str, &str)] = &[
    ("explorateur de fichiers", "explorer.exe"),
    ("parametres", "ms-settings:"),
    ("gestionnaire des taches", "taskmgr.exe"),
    ("calculatrice", "calc.exe"),
    ("bloc-notes", "notepad.exe"),
    ("microsoft edge", "microsoft-edge:"),
    ("navigateur", "https://www.google.com"),
    ("internet", "https://www.google.com"),
];

#[derive(Clone)]
pub enum Found {
    App(App),
    Command(String),
}

fn score(name: &str, want: &str) -> i32 {
    let n = fold(name);
    if n == want {
        return 100;
    }
    if n.starts_with(want) {
        return 80 - (n.len() as i32 - want.len() as i32).min(30);
    }
    let ws: Vec<&str> = want.split_whitespace().collect();
    if !ws.is_empty() && ws.iter().all(|w| n.contains(w)) {
        return 60 - (n.len() as i32 - want.len() as i32).abs().min(30);
    }
    if n.contains(want) {
        return 40;
    }
    0
}

pub fn find(spoken: &str) -> Option<Found> {
    find_scored(spoken)
        .filter(|(s, _)| *s >= 40)
        .map(|(_, f)| f)
}

/// The best match and how good it is (100 = the exact name).
pub fn find_scored(spoken: &str) -> Option<(i32, Found)> {
    let mut want = fold(spoken.trim());
    for prefix in [
        "l'application ",
        "l'appli ",
        "application ",
        "le ",
        "la ",
        "les ",
        "l'",
    ] {
        if let Some(r) = want.strip_prefix(prefix) {
            want = r.to_string();
        }
    }
    let want = SPOKEN
        .iter()
        .find(|(k, _)| *k == want)
        .map(|(_, v)| v.to_string())
        .unwrap_or(want);
    let all = catalogue();
    let best = all
        .iter()
        .map(|a| (score(&a.name, &want), a))
        .filter(|(s, _)| *s > 0)
        .max_by_key(|(s, _)| *s);
    if let Some((_, c)) = EXTRAS.iter().find(|(k, _)| fold(k) == want) {
        return Some((100, Found::Command(c.to_string())));
    }
    best.map(|(s, a)| (s, Found::App(a.clone())))
}

pub fn open(found: &Found) -> std::io::Result<()> {
    match found {
        Found::App(a) => {
            Command::new("explorer.exe")
                .arg(format!("shell:AppsFolder\\{}", a.id))
                .spawn()?;
        }
        Found::Command(c) => {
            open_target(c)?;
        }
    }
    Ok(())
}

/// Open a file, folder, URL or program the way a double-click would.
pub fn open_target(target: &str) -> std::io::Result<()> {
    Command::new("cmd")
        .args(["/C", "start", "", target])
        .creation_flags_hidden()
        .spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::score;

    #[test]
    fn closest_name_wins() {
        assert!(
            score("Visual Studio Code", "visual studio code")
                > score("Visual Studio 2022", "visual studio code")
        );
        assert!(score("Spotify", "spotify") > score("Spotify Web Helper", "spotify"));
        assert_eq!(score("Paint", "word"), 0);
    }
}
