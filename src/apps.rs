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

/// Websites people name like apps. An installed app of the same name wins.
const SITES: &[(&str, &str)] = &[
    ("youtube", "https://www.youtube.com"),
    ("youtube music", "https://music.youtube.com"),
    ("gmail", "https://mail.google.com"),
    ("google", "https://www.google.com"),
    ("google drive", "https://drive.google.com"),
    ("drive", "https://drive.google.com"),
    ("google docs", "https://docs.google.com"),
    ("google maps", "https://maps.google.com"),
    ("maps", "https://maps.google.com"),
    ("traduction", "https://translate.google.com"),
    ("google traduction", "https://translate.google.com"),
    ("facebook", "https://www.facebook.com"),
    ("messenger", "https://www.messenger.com"),
    ("instagram", "https://www.instagram.com"),
    ("whatsapp", "https://web.whatsapp.com"),
    ("netflix", "https://www.netflix.com"),
    ("chatgpt", "https://chatgpt.com"),
    ("claude", "https://claude.ai"),
    ("github", "https://github.com"),
    ("linkedin", "https://www.linkedin.com"),
    ("twitter", "https://x.com"),
    ("tiktok", "https://www.tiktok.com"),
    ("twitch", "https://www.twitch.tv"),
    ("outlook", "https://outlook.live.com"),
    ("wikipedia", "https://fr.wikipedia.org"),
    ("amazon", "https://www.amazon.fr"),
    ("canva", "https://www.canva.com"),
    ("figma", "https://www.figma.com"),
    ("vercel", "https://vercel.com"),
];

/// The site an address belongs to ("youtube" for a YouTube search), as it
/// appears in a browser tab's title.
pub fn site_name(url: &str) -> Option<&'static str> {
    let host = |u: &str| {
        u.split("://")
            .nth(1)
            .unwrap_or(u)
            .split(['/', '?', '#'])
            .next()
            .unwrap_or("")
            .to_lowercase()
    };
    let h = host(url);
    let bare = |x: &str| x.trim_start_matches("www.").to_string();
    SITES
        .iter()
        .filter(|(_, u)| bare(&host(u)) == bare(&h))
        .map(|(k, _)| *k)
        .min_by_key(|k| k.len())
}

/// Is this address a site's home page (not a search or a video)?
pub fn is_home(url: &str) -> bool {
    let rest = url.split("://").nth(1).unwrap_or(url);
    !rest.trim_end_matches('/').contains(['/', '?'])
}

/// The address of a website named like an app ("YouTube", "le site Gmail").
pub fn site(spoken: &str) -> Option<&'static str> {
    let mut w = fold(spoken.trim());
    for p in ["le site de ", "le site ", "site ", "le ", "la ", "l'"] {
        if let Some(r) = w.strip_prefix(p) {
            w = r.to_string();
        }
    }
    let w = w.trim_end_matches(".com").replace(['-', '.'], " ");
    SITES.iter().find(|(k, _)| *k == w.trim()).map(|(_, u)| *u)
}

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
