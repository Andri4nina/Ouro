//! Ouro's lasting memory: what you asked him to remember, one fact per line
//! in `%APPDATA%\Ouro\memoire.txt`. It survives sleep and restarts, and you
//! can read or edit the file yourself.

use crate::words::words;
use std::path::PathBuf;

const MAX_FACTS: usize = 200;

pub fn path() -> PathBuf {
    crate::config::home().join("memoire.txt")
}

pub fn facts() -> Vec<String> {
    std::fs::read_to_string(path())
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(String::from)
        .collect()
}

fn save(facts: &[String]) {
    let body = format!(
        "# Ce qu'Ouro retient de vous — un fait par ligne. Vous pouvez modifier ce fichier.\n{}\n",
        facts.join("\n")
    );
    if let Err(e) = std::fs::write(path(), body) {
        crate::log::line(&format!("mémoire : écriture impossible ({e})"));
    }
}

/// Add a fact (an equal one is not added twice). Returns false if it was
/// already known.
pub fn remember(fact: &str) -> bool {
    let fact = fact.trim().trim_end_matches('.').to_string();
    if fact.is_empty() {
        return false;
    }
    let mut all = facts();
    let key = words(&fact);
    if all.iter().any(|f| words(f) == key) {
        return false;
    }
    all.push(fact);
    if all.len() > MAX_FACTS {
        all.remove(0);
    }
    save(&all);
    true
}

/// Remove the facts that share most of their words with what was said.
/// Returns how many were removed.
pub fn forget(about: &str) -> usize {
    let want: Vec<String> = words(about).into_iter().filter(|w| w.len() > 2).collect();
    if want.is_empty() {
        return 0;
    }
    let all = facts();
    let before = all.len();
    let kept: Vec<String> = all
        .into_iter()
        .filter(|f| {
            let fw = words(f);
            let shared = want.iter().filter(|w| fw.contains(w)).count();
            shared * 2 < want.len().max(1) // keep unless half the words match
        })
        .collect();
    let removed = before - kept.len();
    if removed > 0 {
        save(&kept);
    }
    removed
}

pub fn forget_all() {
    save(&[]);
}

#[cfg(test)]
mod tests {
    use super::*;

    // One test touches the real file: run it alone with a temporary APPDATA.
    #[test]
    fn remember_and_forget() {
        let dir = std::env::temp_dir().join(format!("ouro-mem-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("APPDATA", &dir);
        assert!(remember("Mon projet principal est Portfolio."));
        assert!(!remember("mon projet principal est portfolio"));
        assert!(remember("Je présente le master lundi"));
        assert_eq!(facts().len(), 2);
        assert_eq!(forget("le master lundi"), 1);
        assert_eq!(
            facts(),
            vec!["Mon projet principal est Portfolio".to_string()]
        );
        forget_all();
        assert!(facts().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
