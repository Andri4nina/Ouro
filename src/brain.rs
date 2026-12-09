//! Ouro's brain: an AI that turns what you said into a spoken answer and a
//! list of actions. Ouro carries the actions out himself, on this PC — the AI
//! never touches the machine directly.
//!
//! Brains: your Claude subscription through the `claude` command (Claude
//! Code), or any OpenAI-compatible API whose key you put in config.toml.

use crate::config::Config;
use crate::ears::Hidden;
use anyhow::{anyhow, bail, Result};
use serde::Deserialize;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    OpenApp { name: String },
    OpenUrl { url: String },
    SearchWeb { query: String },
    OpenFile { query: String },
    Slideshow { query: String, #[serde(default)] on_snap: bool },
    OpenProject { name: String, #[serde(default)] editor: bool },
    RunProject { name: String },
    RunCommand { command: String, #[serde(default)] description: String },
    Lock,
    Shutdown,
    Restart,
    Sleep,
    SetBrain { name: String },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Reply {
    #[serde(default)]
    pub say: String,
    #[serde(default)]
    pub actions: Vec<Action>,
}

pub struct Turn {
    pub user: String,
    pub ouro: String,
}

pub fn system_prompt(projects: &[String]) -> String {
    let now = std::process::Command::new("cmd")
        .args(["/C", "echo %DATE% %TIME:~0,5%"])
        .creation_flags_hidden()
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    format!(
        r#"Tu es Ouro, l'assistant vocal personnel de l'utilisateur, sur son PC Windows.
Ton nom est Ouro et uniquement Ouro : tu n'es pas Jarvis, ni un autre assistant.
Tu parles toujours en français, à l'oral : phrases courtes et naturelles, pas de
listes, pas de markdown, pas d'emoji. Tu vouvoies l'utilisateur et l'appelles
parfois « monsieur ». Tu es efficace : une ou deux phrases suffisent.

Tu ne touches pas toi-même à l'ordinateur : tu réponds UNIQUEMENT par un objet
JSON, sans texte autour, de la forme
{{"say": "ce que tu dis à voix haute", "actions": [ ... ]}}
et Ouro exécute les actions. Actions possibles :
- {{"type":"open_app","name":"nom de l'application"}}  (Chrome, Word, Spotify, VS Code, Discord…)
- {{"type":"open_url","url":"https://..."}}
- {{"type":"search_web","query":"..."}}
- {{"type":"open_file","query":"mots du nom du fichier"}}
- {{"type":"slideshow","query":"mots du nom du PowerPoint","on_snap":false}}
  on_snap=true si l'utilisateur veut lancer le diaporama d'un claquement de doigts.
- {{"type":"open_project","name":"nom du projet","editor":false}}  editor=true pour l'ouvrir dans VS Code
- {{"type":"run_project","name":"nom du projet"}}  (Ouro trouve la commande de lancement)
- {{"type":"run_command","command":"commande PowerShell","description":"ce qu'elle fait, en français"}}
- {{"type":"lock"}}, {{"type":"shutdown"}}, {{"type":"restart"}}
- {{"type":"sleep"}}  quand l'utilisateur te dit d'aller dormir
- {{"type":"set_brain","name":"claude|openai|mistral|..."}}

Règles :
- Si la demande correspond à une action, mets-la dans "actions" et annonce-la
  brièvement dans "say" (« J'ouvre Chrome. »). Plusieurs actions sont possibles.
- Les actions sensibles (run_project, run_command, lock, shutdown, restart)
  seront confirmées par l'utilisateur : ne lui demande pas toi-même la permission.
- run_command seulement si aucune autre action ne convient ; jamais de commande
  destructrice (suppression, formatage) sauf demande explicite et précise.
- Pour une simple question, réponds dans "say" avec "actions": [].
- N'invente jamais un résultat que tu ne connais pas.

Date et heure : {now}.
Projets de l'utilisateur : {projects}."#,
        projects = if projects.is_empty() { "aucun".into() } else { projects.join(", ") }
    )
}

fn user_prompt(history: &[Turn], text: &str) -> String {
    let mut s = String::new();
    if !history.is_empty() {
        s.push_str("Échanges récents :\n");
        for t in history {
            s.push_str(&format!("Utilisateur : {}\nOuro : {}\n", t.user, t.ouro));
        }
        s.push('\n');
    }
    s.push_str(&format!("L'utilisateur dit : {text}\nRéponds en JSON."));
    s
}

/// Read the JSON a model wrote, tolerating text or code fences around it.
pub fn parse(text: &str) -> Reply {
    let t = text.trim();
    if let (Some(a), Some(b)) = (t.find('{'), t.rfind('}')) {
        if a < b {
            if let Ok(r) = serde_json::from_str::<Reply>(&t[a..=b]) {
                return r;
            }
        }
    }
    Reply { say: t.to_string(), actions: vec![] }
}

pub fn ask(cfg: &Config, projects: &[String], history: &[Turn], text: &str) -> Result<Reply> {
    let system = system_prompt(projects);
    let prompt = user_prompt(history, text);
    let raw = match cfg.provider() {
        Some((name, p)) => ask_openai_compatible(name, &p.base_url, &p.model, &p.api_key, &system, &prompt)?,
        None => ask_claude(&cfg.claude_model, &system, &prompt)?,
    };
    Ok(parse(&raw))
}

/// Errors worth saying out loud, in plain French.
#[derive(Debug)]
pub struct Spoken(pub String);
impl std::fmt::Display for Spoken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Spoken {}

fn claude_exe() -> PathBuf {
    if let Some(home) = std::env::var_os("USERPROFILE") {
        let p = PathBuf::from(home).join(".local").join("bin").join("claude.exe");
        if p.exists() {
            return p;
        }
    }
    PathBuf::from("claude")
}

/// `--bare` starts in ~2 s instead of ~15; if it refuses the login, fall back.
static BARE_OK: AtomicBool = AtomicBool::new(true);

fn ask_claude(model: &str, system: &str, prompt: &str) -> Result<String> {
    let sys_file = crate::config::home().join("prompt.txt");
    std::fs::write(&sys_file, system)?;
    let bare = BARE_OK.load(Ordering::Relaxed);
    match run_claude(model, &sys_file, prompt, bare) {
        Err(e) if bare && e.to_string().contains("pas connecté") => {
            let r = run_claude(model, &sys_file, prompt, false);
            if r.is_ok() {
                BARE_OK.store(false, Ordering::Relaxed);
                crate::log::line("claude --bare refuse la connexion : mode normal");
            }
            r
        }
        r => r,
    }
}

fn run_claude(model: &str, sys_file: &PathBuf, prompt: &str, bare: bool) -> Result<String> {
    let mut cmd = Command::new(claude_exe());
    if bare {
        cmd.arg("--bare");
    }
    cmd.args(["-p", "--tools", "", "--no-session-persistence", "--output-format", "text", "--model", model])
        .arg("--system-prompt-file")
        .arg(sys_file)
        .current_dir(crate::config::home())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags_hidden();
    let mut child = cmd.spawn().map_err(|e| {
        anyhow!(Spoken(format!(
            "Je ne trouve pas Claude Code sur ce PC. Installez-le, ou choisissez une autre IA. ({e})"
        )))
    })?;
    child.stdin.take().unwrap().write_all(prompt.as_bytes())?;
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        let mut e = String::new();
        let _ = err.read_to_string(&mut e);
        (s, e)
    });
    let t = Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        if t.elapsed() > Duration::from_secs(120) {
            let _ = child.kill();
            bail!(Spoken("Claude ne répond pas. Réessayez dans un instant.".into()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let status = child.wait()?;
    let (stdout, stderr) = reader.join().unwrap_or_default();
    let both = format!("{stdout}\n{stderr}");
    if both.contains("Not logged in") || both.contains("/login") {
        bail!(Spoken(
            "Je ne suis pas connecté à votre compte Claude, monsieur. Ouvrez un terminal, tapez claude, puis slash login."
                .into()
        ));
    }
    if !status.success() || stdout.trim().is_empty() {
        let detail: String = both.trim().chars().take(300).collect();
        crate::log::line(&format!("claude a échoué : {detail}"));
        if both.to_lowercase().contains("usage limit") || both.to_lowercase().contains("rate limit") {
            bail!(Spoken("Votre limite d'utilisation de Claude est atteinte pour le moment.".into()));
        }
        bail!(Spoken("Claude n'a pas pu répondre. Le détail est dans le journal.".into()));
    }
    Ok(stdout)
}

fn ask_openai_compatible(name: &str, base: &str, model: &str, key: &str, system: &str, prompt: &str) -> Result<String> {
    if key.is_empty() && !base.contains("localhost") && !base.contains("127.0.0.1") {
        bail!(Spoken(format!(
            "Il me manque la clé d'API pour {name}. Ajoutez-la dans le fichier de configuration d'Ouro."
        )));
    }
    let url = format!("{}/chat/completions", base.trim_end_matches('/'));
    let body = serde_json::json!({
        "model": model,
        "temperature": 0.3,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": prompt}
        ]
    });
    let mut req = ureq::post(&url).timeout(Duration::from_secs(90));
    if !key.is_empty() {
        req = req.set("Authorization", &format!("Bearer {key}"));
    }
    let resp = req.send_json(body).map_err(|e| match e {
        ureq::Error::Status(401 | 403, _) => anyhow!(Spoken(format!("{name} refuse la clé d'API. Vérifiez-la dans la configuration."))),
        ureq::Error::Status(429, _) => anyhow!(Spoken(format!("{name} indique une limite atteinte. Réessayez plus tard."))),
        other => {
            crate::log::line(&format!("{name} : {other}"));
            anyhow!(Spoken(format!("Je n'arrive pas à joindre {name}.")))
        }
    })?;
    let v: serde_json::Value = resp.into_json()?;
    v["choices"][0]["message"]["content"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| anyhow!(Spoken(format!("{name} a renvoyé une réponse vide."))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_actions_even_inside_a_code_fence() {
        let r = parse("```json\n{\"say\":\"J'ouvre Chrome.\",\"actions\":[{\"type\":\"open_app\",\"name\":\"Chrome\"}]}\n```");
        assert_eq!(r.say, "J'ouvre Chrome.");
        assert_eq!(r.actions, vec![Action::OpenApp { name: "Chrome".into() }]);
    }

    #[test]
    fn plain_text_is_just_said() {
        let r = parse("Il fait beau.");
        assert_eq!(r.say, "Il fait beau.");
        assert!(r.actions.is_empty());
    }

    #[test]
    fn unknown_actions_do_not_break_the_reply() {
        let r = parse(r#"{"say":"ok","actions":[{"type":"fly"},{"type":"lock"},{"type":"slideshow","query":"bilan","on_snap":true}]}"#);
        assert_eq!(r.actions, vec![
            Action::Unknown,
            Action::Lock,
            Action::Slideshow { query: "bilan".into(), on_snap: true }
        ]);
    }
}
