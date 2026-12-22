//! Understanding the few things Ouro handles himself, without asking an AI:
//! going to sleep, yes / no, switching brain.

/// Lowercase, without accents, apostrophes unified.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.to_lowercase().chars() {
        match c {
            'à' | 'â' | 'ä' | 'á' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'î' | 'ï' | 'í' => out.push('i'),
            'ô' | 'ö' | 'ó' => out.push('o'),
            'ù' | 'û' | 'ü' | 'ú' => out.push('u'),
            'ç' => out.push('c'),
            'œ' => out.push_str("oe"),
            'æ' => out.push_str("ae"),
            '’' | '`' => out.push('\''),
            _ => out.push(c),
        }
    }
    out
}

/// The words of a sentence, folded, punctuation dropped.
pub fn words(s: &str) -> Vec<String> {
    fold(s)
        .split(|c: char| !(c.is_alphanumeric() || c == '\''))
        .filter(|w| !w.is_empty())
        .map(String::from)
        .collect()
}

fn has_phrase(text: &str, phrases: &[&str]) -> bool {
    let t = format!(" {} ", words(text).join(" "));
    phrases
        .iter()
        .any(|p| t.contains(&format!(" {} ", words(p).join(" "))))
}

/// "Va dormir", "bonne nuit", "mets-toi en veille"…
pub fn is_sleep(text: &str) -> bool {
    // A short order to sleep, even badly heard ("pas à dormir").
    let w = words(text);
    let has = |l: &[&str]| w.iter().any(|x| l.contains(&x.as_str()));
    if w.len() <= 4
        && has(&["dormir", "endors", "rendors", "rendormir", "recouche"])
        && !has(&["je", "j'ai", "veux", "envie", "ne", "n'arrive", "vais", "comment"])
    {
        return true;
    }
    has_phrase(
        text,
        &[
            "va dormir",
            "vas dormir",
            "aller dormir",
            "tu peux dormir",
            "va te coucher",
            "bonne nuit",
            "en veille",
            "eteins toi",
            "dodo",
            "dors",
        ],
    )
}

pub fn is_yes(text: &str) -> bool {
    has_phrase(
        text,
        &[
            "oui",
            "ouais",
            "vas y",
            "d'accord",
            "ok",
            "okay",
            "confirme",
            "je confirme",
            "fais le",
            "bien sur",
            "allez",
            "affirmatif",
            "c'est bon",
            "lance",
        ],
    ) && !is_no(text)
}

pub fn is_no(text: &str) -> bool {
    has_phrase(
        text,
        &[
            "non",
            "annule",
            "laisse tomber",
            "pas maintenant",
            "surtout pas",
            "arrete",
            "stop",
            "negatif",
        ],
    )
}

/// "Ne parle pas pendant ma soutenance", "mode silencieux".
pub fn is_silence_on(text: &str) -> bool {
    !is_silence_off(text)
        && has_phrase(
            text,
            &[
                "ne parle pas",
                "ne parle plus",
                "ne dis rien",
                "mode silencieux",
                "mode soutenance",
                "reste silencieux",
                "reste muet",
                "tais toi pendant",
                "plus un mot",
                "silence radio",
                "sois silencieux",
                "mode muet",
            ],
        )
}

/// "Tu peux reparler", "fin de la soutenance".
pub fn is_silence_off(text: &str) -> bool {
    has_phrase(
        text,
        &[
            "tu peux parler",
            "tu peux reparler",
            "tu peux de nouveau parler",
            "reparle",
            "mode normal",
            "fin de la soutenance",
            "soutenance est finie",
            "soutenance est terminee",
            "sors du mode silencieux",
            "quitte le mode silencieux",
            "fin du mode silencieux",
            "parle a nouveau",
        ],
    )
}

/// What to do with the running slideshow, if the sentence asks for it.
pub fn slide_command(text: &str) -> Option<&'static str> {
    let w = words(text);
    if w.len() > 5 {
        return None;
    }
    if has_phrase(
        text,
        &["suivante", "suivant", "diapo suivante", "avance", "next"],
    ) {
        Some("next")
    } else if has_phrase(
        text,
        &["precedente", "precedent", "recule", "reviens", "retour"],
    ) {
        Some("previous")
    } else if has_phrase(
        text,
        &[
            "termine la presentation",
            "fin du diaporama",
            "arrete le diaporama",
            "quitte le diaporama",
            "ferme le diaporama",
        ],
    ) {
        Some("end")
    } else {
        None
    }
}

/// "Stop", "tais-toi": cut Ouro off.
pub fn is_hush(text: &str) -> bool {
    let w = words(text);
    w.len() <= 3 && has_phrase(text, &["stop", "tais toi", "silence", "chut", "arrete"])
}

/// Drop a leading "Ouro," and fillers so the request is what is left.
pub fn strip_name(text: &str) -> String {
    let t = text.trim();
    let f = fold(t);
    for name in [
        "hey ouro", "he ouro", "ok ouro", "dis ouro", "ouro", "euro", "hourra",
    ] {
        if f.starts_with(name) {
            let rest = t
                .char_indices()
                .nth(name.chars().count())
                .map(|(i, _)| &t[i..])
                .unwrap_or("");
            return rest
                .trim_start_matches([',', ' ', '.', '!'])
                .trim()
                .to_string();
        }
    }
    t.to_string()
}

/// Sounds the recogniser hears in noise: not worth an answer.
pub fn is_noise(text: &str) -> bool {
    let w = words(text);
    w.is_empty()
        || (w.len() == 1
            && ["euh", "hum", "ah", "oh", "hein", "bah", "ben", "mmh", "hm"]
                .contains(&w[0].as_str()))
}

/// "Utilise Mistral", "passe sur Groq", "change de cerveau pour Gemini".
pub fn brain_switch(text: &str, names: &[String]) -> Option<String> {
    let w = words(text);
    let asks = has_phrase(
        text,
        &[
            "utilise",
            "passe sur",
            "passe a",
            "change de cerveau",
            "bascule sur",
            "prends",
        ],
    );
    if !asks {
        return None;
    }
    names
        .iter()
        .cloned()
        .find(|n| w.iter().any(|x| x == &fold(n)))
}

/// "prends la voix Siwis", "change de voix" → Some(the name heard, or "" for the next one).
pub fn voice_switch(text: &str, names: &[String]) -> Option<String> {
    let t = fold(text);
    if !t.contains("voix") {
        return None;
    }
    let w = words(text);
    if let Some(n) = names.iter().find(|n| w.iter().any(|x| x == &fold(n))) {
        return Some(n.clone());
    }
    has_phrase(
        text,
        &[
            "change de voix",
            "autre voix",
            "change ta voix",
            "change la voix",
        ],
    )
    .then(String::new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_phrases() {
        assert!(is_sleep("Ouro, va dormir."));
        assert!(is_sleep("Bonne nuit Ouro"));
        assert!(is_sleep("mets-toi en veille"));
        assert!(is_sleep("pas à dormir"));
        assert!(is_sleep("Ouro, endors-toi."));
        assert!(!is_sleep("je vais dormir"));
        assert!(!is_sleep("ouvre le dossier dehors"));
    }

    #[test]
    fn yes_and_no() {
        assert!(is_yes("Oui vas-y"));
        assert!(is_yes("d'accord"));
        assert!(is_no("Non, annule"));
        assert!(!is_yes("non"));
        assert!(!is_yes("ouvre chrome"));
    }

    #[test]
    fn silent_mode_phrases() {
        assert!(is_silence_on("Ouro, ne parle pas pendant ma soutenance"));
        assert!(is_silence_on("passe en mode silencieux"));
        assert!(!is_silence_on("sors du mode silencieux"));
        assert!(is_silence_off("Ouro, tu peux reparler"));
        assert!(is_silence_off("la soutenance est finie"));
    }

    #[test]
    fn slide_phrases() {
        assert_eq!(slide_command("suivante"), Some("next"));
        assert_eq!(slide_command("Ouro, diapo précédente"), Some("previous"));
        assert_eq!(slide_command("termine la présentation"), Some("end"));
        assert_eq!(slide_command("ouvre le projet portfolio"), None);
    }

    #[test]
    fn name_is_stripped() {
        assert_eq!(strip_name("Ouro, ouvre Chrome"), "ouvre Chrome");
        assert_eq!(strip_name("Hey Ouro lance Spotify"), "lance Spotify");
        assert_eq!(strip_name("ouvre Word"), "ouvre Word");
    }

    #[test]
    fn brain_switching() {
        let names = vec!["mistral".to_string(), "openai".to_string()];
        assert_eq!(
            brain_switch("Ouro, utilise Mistral", &names).as_deref(),
            Some("mistral")
        );
        assert_eq!(
            brain_switch("passe sur OpenAI", &names).as_deref(),
            Some("openai")
        );
        assert_eq!(brain_switch("ouvre mistral", &names), None);
    }

    #[test]
    fn voice_switching() {
        let names = vec!["tom".to_string(), "siwis".to_string(), "paul".to_string()];
        assert_eq!(
            voice_switch("Ouro, prends la voix Siwis", &names).as_deref(),
            Some("siwis")
        );
        assert_eq!(voice_switch("change de voix", &names).as_deref(), Some(""));
        assert_eq!(voice_switch("ouvre Siwis", &names), None);
    }
}
