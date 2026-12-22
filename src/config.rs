//! Ouro's settings: `%USERPROFILE%\.ouro\config.toml`.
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
        Self {
            base_url: String::new(),
            model: String::new(),
            api_key: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// "pocket" (Estelle, Pocket TTS, offline, in .ouro\pocket), "edge"
    /// (Microsoft's neural voices, needs Internet),
    /// "piper" (natural voice offline, in .ouro\piper) or "windows".
    pub voice_engine: String,
    /// Microsoft voice: remy, vivienne, henri, denise.
    pub edge_voice: String,
    /// Piper voice: the name of a .onnx file in .ouro\piper (fr_FR-tom-medium…).
    pub piper_voice: String,
    /// Windows voice to speak with (part of its name): Paul, Julie, Hortense.
    /// Also the fallback when Piper is missing or fails.
    pub voice: String,
    /// 1.0 is Windows' normal pace.
    pub speaking_rate: f64,
    /// The name of one of the [providers] below.
    pub brain: String,
    /// How Ouro may address you, now and then ("patron", "Monsieur"…).
    pub address: Vec<String>,
    /// How many recent exchanges are sent back to the AI while Ouro is awake.
    pub history: usize,
    /// Whisper model used to hear you, through Groq (same key as [providers.groq]).
    pub stt_model: String,
    /// Folders whose sub-folders are your projects.
    pub project_dirs: Vec<String>,
    /// How sure the offline recogniser must be that it heard "Ouro" (0-3:
    /// rejected, low, medium, high). 2 = medium.
    pub wake_confidence: i32,
    /// Your town, for the weather ("Antananarivo", "Paris"…).
    pub city: String,
    /// OpenWeather key (free on https://openweathermap.org/api). Empty:
    /// Open-Meteo is used instead, free and without a key.
    pub openweather_key: String,
    /// Your calendar's secret iCal address, read only. Google Agenda:
    /// Paramètres › (ton agenda) › « Adresse secrète au format iCal ».
    pub calendar_ics: String,
    /// Other AIs, all through the OpenAI-compatible API.
    pub providers: BTreeMap<String, Provider>,
    /// Your mailbox, read only (IMAP).
    pub mail: Mail,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Mail {
    /// imap.gmail.com for Gmail, outlook.office365.com for Outlook/Hotmail.
    pub imap_host: String,
    pub imap_port: u16,
    /// Your address.
    pub user: String,
    /// Gmail: an « mot de passe d'application » (https://myaccount.google.com/apppasswords),
    /// never your real password.
    pub app_password: String,
}

impl Default for Mail {
    fn default() -> Self {
        Self {
            imap_host: "imap.gmail.com".into(),
            imap_port: 993,
            user: String::new(),
            app_password: String::new(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        let mut providers = BTreeMap::new();
        let p = |url: &str, model: &str| Provider {
            base_url: url.into(),
            model: model.into(),
            api_key: String::new(),
        };
        providers.insert(
            "openai".into(),
            p("https://api.openai.com/v1", "gpt-4o-mini"),
        );
        providers.insert(
            "mistral".into(),
            p("https://api.mistral.ai/v1", "mistral-large-latest"),
        );
        providers.insert(
            "groq".into(),
            p("https://api.groq.com/openai/v1", "openai/gpt-oss-120b"),
        );
        providers.insert(
            "openrouter".into(),
            p("https://openrouter.ai/api/v1", "google/gemini-2.5-flash"),
        );
        providers.insert(
            "gemini".into(),
            p(
                "https://generativelanguage.googleapis.com/v1beta/openai",
                "gemini-2.5-flash",
            ),
        );
        providers.insert("ollama".into(), p("http://localhost:11434/v1", "llama3.1"));
        Self {
            voice_engine: if crate::voice::pocket_available() {
                "pocket"
            } else if crate::voice::edge_available() {
                "edge"
            } else {
                "piper"
            }
            .into(),
            edge_voice: "vivienne".into(),
            piper_voice: "fr_FR-tom-medium".into(),
            voice: "Paul".into(),
            speaking_rate: 1.05,
            brain: "groq".into(),
            stt_model: "whisper-large-v3-turbo".into(),
            address: vec!["patron".into(), "Monsieur".into()],
            history: 20,
            city: String::new(),
            openweather_key: String::new(),
            calendar_ics: String::new(),
            mail: Mail::default(),
            project_dirs: [
                "C:\\Projet",
                "D:\\Projet",
                "E:\\Projet",
                "D:\\Projets",
                "E:\\Projets",
            ]
            .iter()
            .filter(|d| std::path::Path::new(d).exists())
            .map(|d| d.to_string())
            .collect(),
            wake_confidence: 2,
            providers,
        }
    }
}

/// Everything of Ouro's lives in `%USERPROFILE%\.ouro` — deliberately not in
/// AppData, which Windows redirects for programs started from a packaged app
/// (the copies would then disagree about where the settings are).
pub fn home() -> PathBuf {
    let dir = match std::env::var_os("OURO_HOME") {
        Some(h) => PathBuf::from(h),
        None => std::env::var_os("USERPROFILE")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join(".ouro"),
    };
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn path() -> PathBuf {
    home().join("config.toml")
}

const HEADER: &str = "\
# Ouro — configuration
#
# brain : l'IA qu'Ouro utilise, parmi les fournisseurs ci-dessous.
#         Par défaut Groq, gratuit : crée ta clé sur https://console.groq.com/keys
#         et colle-la dans api_key sous [providers.groq].
#         Gemini (https://aistudio.google.com/apikey) et OpenRouter (modèles
#         « :free ») ont aussi des offres gratuites ; Ollama tourne en local.
#         Tu peux aussi dire : « Ouro, utilise Gemini ».
# Tu peux ajouter un fournisseur : toute API compatible OpenAI fonctionne.
#
# address         : comment Ouro peut t'appeler, de temps en temps.
# city            : ta ville, pour la météo.
# openweather_key : clé gratuite sur https://openweathermap.org/api (facultatif :
#                   sans clé, Ouro utilise Open-Meteo, gratuit et sans compte).
# calendar_ics    : l'adresse secrète iCal de ton agenda (Google Agenda :
#                   Paramètres › ton agenda › « Adresse secrète au format iCal »).
# [mail]          : ta boîte, en lecture seule. Gmail : user = ton adresse,
#                   app_password = un mot de passe d'application créé sur
#                   https://myaccount.google.com/apppasswords (jamais ton vrai
#                   mot de passe).
# Ne partage jamais ce fichier : il contient tes clés.

";

impl Config {
    /// How to address the user this time: usually not at all, like people do.
    pub fn pick_address(&self) -> Option<&str> {
        if self.address.is_empty() || rand::random::<u32>() % 10 >= 3 {
            return None;
        }
        let a = &self.address[rand::random::<usize>() % self.address.len()];
        Some(a.trim()).filter(|a| !a.is_empty())
    }

    /// The same, ready to follow a sentence: ", patron", or nothing.
    pub fn address(&self) -> String {
        self.pick_address()
            .map(|a| format!(", {a}"))
            .unwrap_or_default()
    }
}

pub fn load() -> Config {
    let p = path();
    match std::fs::read_to_string(&p) {
        Ok(text) => {
            let mut c: Config = match toml::from_str(&text) {
                Ok(c) => c,
                Err(e) => {
                    // Never saved over: the keys in it must not be lost.
                    crate::log::line(&format!("config illisible ({e}) — valeurs par défaut"));
                    return Config::default();
                }
            };
            // Settings added since the file was written show up in it, ready
            // to be filled in (everything already there is kept).
            if !text.contains("\naddress =") || !text.contains("calendar_ics") || !text.contains("[mail]") {
                let _ = save(&c);
            }
            // Claude is no longer a brain: an old file is moved to Groq.
            if c.provider().is_none() {
                c.brain = "groq".into();
                c.providers
                    .entry("groq".into())
                    .or_insert_with(|| Config::default().providers["groq"].clone());
                let _ = save(&c);
            }
            c
        }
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
    /// Where and how Ouro sends what he hears to be written down.
    pub fn whisper(&self) -> crate::ears::Whisper {
        let p = self.providers.get("groq").cloned().unwrap_or_default();
        let base = if p.base_url.is_empty() {
            "https://api.groq.com/openai/v1".to_string()
        } else {
            p.base_url
        };
        crate::ears::Whisper {
            url: format!("{}/audio/transcriptions", base.trim_end_matches('/')),
            key: p.api_key,
            model: self.stt_model.clone(),
        }
    }

    /// The provider currently selected as brain.
    pub fn provider(&self) -> Option<(&String, &Provider)> {
        self.providers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(&self.brain))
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
        assert_eq!(back.brain, "groq");
        assert!(back.providers.contains_key("mistral"));
        assert_eq!(
            back.provider().unwrap().1.base_url,
            "https://api.groq.com/openai/v1"
        );
    }

    #[test]
    fn a_partial_file_keeps_the_other_defaults() {
        let c: Config = toml::from_str("brain = \"mistral\"\n").unwrap();
        assert_eq!(c.voice, "Paul");
        assert_eq!(c.provider().unwrap().0, "mistral");
    }
}
