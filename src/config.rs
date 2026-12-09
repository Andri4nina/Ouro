//! Ouro's settings: `%APPDATA%\Ouro\config.toml`.
//!
//! Created with commented defaults on first run. This is also where the user
//! puts API keys for other AIs — never in the code, never in git.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Provider {
    /// OpenAI-compatible endpoint, ending in /v1.
    pub base_url: String,
    pub model: String,
    pub api_key: String,
}

impl Default for Provider {
    fn default() -> Self {
        Self { base_url: String::new(), model: String::new(), api_key: String::new() }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Windows voice to speak with (part of its name): Paul, Julie, Hortense.
    pub voice: String,
    /// 1.0 is Windows' normal pace.
    pub speaking_rate: f64,
    /// "claude" (your Claude subscription, through Claude Code) or the name of
    /// one of the [providers] below.
    pub brain: String,
    /// Model for the Claude brain: "sonnet", "opus", "haiku" or a full id.
    pub claude_model: String,
    /// Folders whose sub-folders are your projects.
    pub project_dirs: Vec<String>,
    /// How sure the offline recogniser must be that it heard "Ouro" (0-3:
    /// rejected, low, medium, high). 2 = medium.
    pub wake_confidence: i32,
    /// Other AIs, all through the OpenAI-compatible API.
    pub providers: BTreeMap<String, Provider>,
}

impl Default for Config {
    fn default() -> Self {
        let mut providers = BTreeMap::new();
        let p = |url: &str, model: &str| Provider {
            base_url: url.into(),
            model: model.into(),
            api_key: String::new(),
        };
        providers.insert("openai".into(), p("https://api.openai.com/v1", "gpt-4o-mini"));
        providers.insert("mistral".into(), p("https://api.mistral.ai/v1", "mistral-large-latest"));
        providers.insert("groq".into(), p("https://api.groq.com/openai/v1", "llama-3.3-70b-versatile"));
        providers.insert("openrouter".into(), p("https://openrouter.ai/api/v1", "google/gemini-2.5-flash"));
        providers.insert(
            "gemini".into(),
            p("https://generativelanguage.googleapis.com/v1beta/openai", "gemini-2.5-flash"),
        );
        providers.insert("ollama".into(), p("http://localhost:11434/v1", "llama3.1"));
        Self {
            voice: "Paul".into(),
            speaking_rate: 1.05,
            brain: "claude".into(),
            claude_model: "sonnet".into(),
            project_dirs: ["C:\\Projet", "D:\\Projet", "E:\\Projet", "D:\\Projets", "E:\\Projets"]
                .iter()
                .filter(|d| std::path::Path::new(d).exists())
                .map(|d| d.to_string())
                .collect(),
            wake_confidence: 2,
            providers,
        }
    }
}

pub fn home() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("Ouro");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn path() -> PathBuf {
    home().join("config.toml")
}

const HEADER: &str = "\
# Ouro — configuration
#
# brain : \"claude\" utilise ton abonnement Claude (via Claude Code, sans clé).
#         Pour une autre IA, mets ici le nom d'un fournisseur ci-dessous
#         (openai, mistral, groq, openrouter, gemini, ollama…) et renseigne
#         sa clé dans api_key. Tu peux aussi dire : « Ouro, utilise Mistral ».
# Tu peux ajouter un fournisseur : toute API compatible OpenAI fonctionne.
# Ne partage jamais ce fichier : il contient tes clés.

";

pub fn load() -> Config {
    let p = path();
    match std::fs::read_to_string(&p) {
        Ok(text) => toml::from_str(&text).unwrap_or_else(|e| {
            crate::log::line(&format!("config illisible ({e}) — valeurs par défaut"));
            Config::default()
        }),
        Err(_) => {
            let c = Config::default();
            let _ = save(&c);
            c
        }
    }
}

pub fn save(c: &Config) -> Result<()> {
    let body = toml::to_string_pretty(c)?;
    std::fs::write(path(), format!("{HEADER}{body}"))?;
    Ok(())
}

impl Config {
    /// The provider currently selected as brain, if it is not Claude.
    pub fn provider(&self) -> Option<(&String, &Provider)> {
        if self.brain.eq_ignore_ascii_case("claude") {
            return None;
        }
        self.providers.iter().find(|(k, _)| k.eq_ignore_ascii_case(&self.brain))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip_through_toml() {
        let c = Config::default();
        let text = toml::to_string_pretty(&c).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back.brain, "claude");
        assert!(back.providers.contains_key("mistral"));
        assert!(back.provider().is_none());
    }

    #[test]
    fn a_partial_file_keeps_the_other_defaults() {
        let c: Config = toml::from_str("brain = \"mistral\"\n").unwrap();
        assert_eq!(c.voice, "Paul");
        assert_eq!(c.provider().unwrap().0, "mistral");
    }
}
