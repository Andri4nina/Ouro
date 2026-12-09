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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sleep_phrases() {
        assert!(is_sleep("Ouro, va dormir."));
        assert!(is_sleep("Bonne nuit Ouro"));
        assert!(is_sleep("mets-toi en veille"));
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
}
