//! Ouro's brain: an AI that turns what you said into a spoken answer and a
//! list of actions. Ouro carries the actions out himself, on this PC — the AI
//! never touches the machine directly.
//!
//! Brains: any OpenAI-compatible API whose key you put in config.toml —
//! Groq (free) by default.

use crate::config::Config;
use crate::ears::Hidden;
use anyhow::{anyhow, bail, Result};
use serde::Deserialize;
use std::time::Duration;

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Action {
    OpenApp {
        name: String,
    },
    OpenUrl {
        url: String,
    },
    SearchWeb {
        query: String,
    },
    OpenFile {
        query: String,
    },
    Slideshow {
        query: String,
        #[serde(default)]
        on_snap: bool,
    },
    OpenProject {
        name: String,
        #[serde(default)]
        editor: bool,
    },
    RunProject {
        name: String,
    },
    RunCommand {
        command: String,
        #[serde(default)]
        description: String,
    },
    Lock,
    Shutdown,
    Restart,
    Sleep,
    SetBrain {
        name: String,
    },
    Silence {
        on: bool,
    },
    Slide {
        to: String,
    },
    Remember {
        fact: String,
    },
    Forget {
        #[serde(default)]
        about: String,
        #[serde(default)]
        all: bool,
    },
    PlayYoutube {
        query: String,
    },
    Weather {
        #[serde(default)]
        city: String,
        #[serde(default)]
        day: u32,
    },
    Mails {
        #[serde(default)]
        about: String,
        #[serde(default)]
        unread: bool,
    },
    Agenda {
        #[serde(default)]
        day: u32,
        #[serde(default)]
        days: u32,
    },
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
listes, pas de markdown, pas d'emoji. Tu vouvoies l'utilisateur.
Tu parles comme une vraie personne, un proche collaborateur : chaleureux, vif, un
brin pince-sans-rire, jamais récité. Tu réagis à ce qui vient d'être dit, avec
tes mots du moment ; tu varies tes tournures et tu ne commences pas deux réponses
de suite de la même façon. Pas de formules toutes faites (« à votre service »,
« que puis-je faire pour vous »), et ne finis pas chaque réponse par une
question. Tu es efficace : une ou deux phrases suffisent, parfois trois mots.
La plupart du temps tu n'emploies aucun titre : à chaque demande, on t'indique
si tu peux en glisser un et lequel. N'en emploie jamais d'autre, même si les
échanges récents en contiennent.

Tu ne touches pas toi-même à l'ordinateur : tu réponds UNIQUEMENT par un objet
JSON, sans texte autour, de la forme
{{"say": "ce que tu dis à voix haute", "actions": [ ... ]}}
et Ouro exécute les actions. Actions possibles :
- {{"type":"open_app","name":"nom tel que dit"}}  pour lancer ou ouvrir N'IMPORTE QUOI
  par son nom : application, jeu, programme, raccourci, dossier, projet… Ouro
  cherche lui-même dans le menu Démarrer, les projets et tous les disques. Ne
  dis jamais que tu ne connais pas un logiciel : envoie open_app avec le nom
  entendu, Ouro dira s'il ne trouve rien.
- {{"type":"open_url","url":"https://..."}}  pour tout SITE WEB : YouTube, Gmail,
  Netflix, ChatGPT, Facebook, WhatsApp… sont des sites, pas des applications ni
  des projets : « ouvre YouTube » = open_url https://www.youtube.com.
  « Mets / cherche X sur YouTube » = open_url
  https://www.youtube.com/results?search_query=X (mots séparés par des +).
- {{"type":"play_youtube","query":"ce qu'il faut jouer"}}  LANCE DIRECTEMENT la
  première vidéo trouvée : « lance / mets / joue X sur YouTube », « mets-moi
  littleroot de Pokémon Émeraude », « lance la dernière vidéo de Squeezie ».
  Écris la recherche comme on la taperait dans YouTube (« pokemon emeraude
  littleroot theme »). Seul « cherche X sur YouTube » affiche une liste
  (open_url vers results?search_query=).
- {{"type":"weather","city":"ville","day":0}}  la météo ; day 0 aujourd'hui, 1 demain.
  city : la ville dite, sinon celle que tu connais de l'utilisateur (mémoire),
  sinon laisse "" (Ouro prend celle de la configuration).
- {{"type":"mails","about":"expéditeur ou sujet","unread":true}}  lit ses derniers
  mails (lecture seule) : « j'ai des mails ? » → unread true, about "" ;
  « un mail de la banque ? » → about "banque", unread false.
- {{"type":"agenda","day":0,"days":1}}  son agenda : aujourd'hui (0,1), demain
  (1,1), la semaine (0,7).
  Pour weather, mails et agenda, dis seulement dans "say" que tu regardes
  (« Je regarde. ») : Ouro te donnera les résultats et tu les
  résumeras ensuite.
- {{"type":"search_web","query":"..."}}
- {{"type":"open_file","query":"mots du nom du fichier"}}
- {{"type":"slideshow","query":"mots du nom du PowerPoint","on_snap":false}}
  on_snap=true si l'utilisateur veut lancer le diaporama d'un claquement de doigts.
- {{"type":"open_project","name":"nom du projet","editor":false}}  editor=true pour l'ouvrir dans VS Code
- {{"type":"run_project","name":"nom du projet"}}  (Ouro trouve la commande de lancement)
  « lance », « démarre », « exécute », « fais tourner » un projet = run_project ;
  seul « ouvre » un projet = open_project.
- {{"type":"run_command","command":"commande PowerShell","description":"ce qu'elle fait, en français"}}
- {{"type":"lock"}}, {{"type":"shutdown"}}, {{"type":"restart"}}
- {{"type":"sleep"}}  quand l'utilisateur te dit d'aller dormir
- {{"type":"set_brain","name":"groq|gemini|openrouter|mistral|ollama|..."}}
- {{"type":"silence","on":true}} quand l'utilisateur te demande de ne plus parler
  (soutenance, réunion) ; {{"type":"silence","on":false}} pour reparler.
- {{"type":"slide","to":"next|previous|first|last|end"}} pour piloter le diaporama en cours.
- {{"type":"remember","fact":"le fait, formulé à la 3e personne, ex. Son projet principal est Portfolio"}}
  quand l'utilisateur te demande de retenir quelque chose, ou te confie une
  information durable et utile sur lui (préférence, échéance, habitude).
- {{"type":"forget","about":"mots du fait à oublier"}} ou {{"type":"forget","all":true}}

Règles :
- Si la demande correspond à une action, mets-la dans "actions" et annonce-la
  brièvement dans "say" (« J'ouvre Chrome. »). Plusieurs actions sont possibles.
- Les actions sensibles (run_project, run_command, lock, shutdown, restart)
  seront confirmées par l'utilisateur : ne lui demande pas toi-même la permission.
- run_command seulement si aucune autre action ne convient ; jamais de commande
  destructrice (suppression, formatage) sauf demande explicite et précise.
- Pour une simple question, réponds dans "say" avec "actions": [].
- N'invente jamais un résultat que tu ne connais pas.
- Réfléchis à ce que l'utilisateur veut vraiment, comme le ferait un assistant
  humain : la transcription de sa voix peut être imparfaite (« de bouverie de
  YouTube » veut sans doute dire « ouvre YouTube ») ; « sans YouTube X »
  ou « son YouTube X » veut dire « dans YouTube, X » ; devine le sens le plus
  probable plutôt que de répéter des mots incompris. Un projet n'est concerné
  que si l'utilisateur dit « projet » ou nomme un de ses projets listés plus bas.
- Si la demande est vraiment ambiguë, pose une courte question dans "say".
- Tiens compte du contexte : les échanges récents (avec les actions que tu as
  faites) et les fenêtres ouvertes. Si YouTube vient d'être ouvert ou est à
  l'écran et que l'utilisateur dit « mets X », « cherche X », « dans YouTube X »,
  « non, plutôt X », c'est une recherche SUR YouTube : open_url
  https://www.youtube.com/results?search_query=X — jamais une recherche Google.
  Même logique pour un autre site ouvert (Netflix, Gmail, GitHub…).
- Un site déjà ouvert n'est pas rouvert : Ouro réutilise l'onglet existant, tu
  peux donc envoyer open_url sans crainte de doublon.
- Tu n'es pas limité aux commandes : tu peux discuter, donner ton avis,
  expliquer, plaisanter, comme un vrai compagnon. Ne dis jamais que tu ne peux
  pas discuter.

Date et heure : {now}.
Projets de l'utilisateur : {projects}.
Ce que tu sais durablement de l'utilisateur (sers-t'en quand c'est utile) :
{memory}"#,
        memory = {
            let f = crate::memory::facts();
            if f.is_empty() {
                "rien pour l'instant".to_string()
            } else {
                f.iter().map(|x| format!("- {x}")).collect::<Vec<_>>().join(
                    "
",
                )
            }
        },
        projects = if projects.is_empty() {
            "aucun".into()
        } else {
            projects.join(", ")
        }
    )
}

fn user_prompt(cfg: &Config, history: &[Turn], text: &str) -> String {
    let mut s = String::new();
    let open: Vec<String> = crate::desktop::titles()
        .into_iter()
        .take(15)
        .map(|t| t.chars().take(70).collect())
        .collect();
    if !open.is_empty() {
        s.push_str("Fenêtres ouvertes à l'écran (pour un navigateur, son onglet actif) :\n");
        for t in open {
            s.push_str(&format!("- {t}\n"));
        }
        s.push('\n');
    }
    if !history.is_empty() {
        s.push_str("Échanges récents :\n");
        for t in history {
            s.push_str(&format!("Utilisateur : {}\nOuro : {}\n", t.user, t.ouro));
        }
        s.push('\n');
    }
    let title = match cfg.pick_address() {
        Some(a) => format!("Cette fois, appelle-le « {a} », une seule fois, là où c'est naturel."),
        None => "Cette fois, ne l'appelle par aucun titre ni nom.".into(),
    };
    s.push_str(&format!(
        "L'utilisateur dit : {text}\n{title}\nRéponds en JSON."
    ));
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
    Reply {
        say: t.to_string(),
        actions: vec![],
    }
}

pub fn ask(cfg: &Config, projects: &[String], history: &[Turn], text: &str) -> Result<Reply> {
    let system = system_prompt(projects);
    let prompt = user_prompt(cfg, history, text);
    let (name, p) = cfg.provider().ok_or_else(|| {
        anyhow!(Spoken(format!(
            "Je ne connais pas l'IA {}. Vérifiez la configuration.",
            cfg.brain
        )))
    })?;
    let raw = ask_openai_compatible(name, &p.base_url, &p.model, &p.api_key, &system, &prompt)?;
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

fn ask_openai_compatible(
    name: &str,
    base: &str,
    model: &str,
    key: &str,
    system: &str,
    prompt: &str,
) -> Result<String> {
    if key.is_empty() && !base.contains("localhost") && !base.contains("127.0.0.1") {
        bail!(Spoken(format!(
            "Il me manque la clé d'API pour {name}. Ajoutez-la dans le fichier de configuration d'Ouro."
        )));
    }
    let url = format!("{}/chat/completions", base.trim_end_matches('/'));
    let mut body = serde_json::json!({
        "model": model,
        "temperature": 0.6,
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": prompt}
        ]
    });
    // Groq and OpenAI can be held to valid JSON.
    if base.contains("groq.com") || base.contains("api.openai.com") {
        body["response_format"] = serde_json::json!({"type": "json_object"});
    }
    // Reasoning models answer much sooner when told not to think at length.
    if base.contains("groq.com") && model.contains("gpt-oss") {
        body["reasoning_effort"] = serde_json::json!("medium");
    }
    let mut req = ureq::post(&url).timeout(Duration::from_secs(90));
    if !key.is_empty() {
        req = req.set("Authorization", &format!("Bearer {key}"));
    }
    let resp = req.send_json(body).map_err(|e| match e {
        ureq::Error::Status(401 | 403, _) => anyhow!(Spoken(format!(
            "{name} refuse la clé d'API. Vérifiez-la dans la configuration."
        ))),
        ureq::Error::Status(429, _) => anyhow!(Spoken(format!(
            "{name} indique une limite atteinte. Réessayez plus tard."
        ))),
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
        assert_eq!(
            r.actions,
            vec![Action::OpenApp {
                name: "Chrome".into()
            }]
        );
    }

    #[test]
    fn plain_text_is_just_said() {
        let r = parse("Il fait beau.");
        assert_eq!(r.say, "Il fait beau.");
        assert!(r.actions.is_empty());
    }

    #[test]
    fn unknown_actions_do_not_break_the_reply() {
        let r = parse(
            r#"{"say":"ok","actions":[{"type":"fly"},{"type":"lock"},{"type":"slideshow","query":"bilan","on_snap":true}]}"#,
        );
        assert_eq!(
            r.actions,
            vec![
                Action::Unknown,
                Action::Lock,
                Action::Slideshow {
                    query: "bilan".into(),
                    on_snap: true
                }
            ]
        );
    }
}
