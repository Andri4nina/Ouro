//! "Ouro, lève-toi": the only words Ouro listens for while asleep.
//!
//! Windows' offline French recogniser filters what is said in the room, on
//! this PC. It is tolerant (it must not miss you), so what sounds like the
//! phrase — and only that — is then checked by Whisper.

use crate::ears::Hidden;
use anyhow::{anyhow, Result};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// Above this, it may be the phrase: worth asking Whisper. Measured on
/// synthetic voices: 11 of 12 "lève-toi" / "réveille-toi" kept, everyday
/// sentences nearly all dropped.
pub const MAYBE: f32 = 0.35;
/// Enough on its own when Whisper can't be reached.
pub const SURE: f32 = 0.6;
/// How much is looked at (and sent, if it sounds right) at a time, in seconds.
pub const WINDOW: usize = 4;

const SCRIPT: &str = include_str!("../voix/ouro_reveil.ps1");

pub struct Spotter {
    child: Child,
    stdin: ChildStdin,
    out: BufReader<ChildStdout>,
}

impl Spotter {
    pub fn start() -> Result<Self> {
        let dir = crate::config::home().join("reveil");
        std::fs::create_dir_all(&dir)?;
        let script = dir.join("ouro_reveil.ps1");
        std::fs::write(&script, SCRIPT)?;
        let mut child = Command::new("powershell")
            .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
            .arg(&script)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags_hidden()
            .spawn()?;
        let stdin = child.stdin.take().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        let mut s = Self { child, stdin, out };
        if s.line()? != "ready" {
            return Err(anyhow!("la reconnaissance vocale de Windows ne démarre pas"));
        }
        Ok(s)
    }

    fn line(&mut self) -> Result<String> {
        let mut l = String::new();
        if self.out.read_line(&mut l)? == 0 {
            return Err(anyhow!(
                "reconnaissance vocale française de Windows indisponible"
            ));
        }
        Ok(l.trim().to_string())
    }

    /// How much a recording sounds like the phrase, 0 to 1.
    pub fn score(&mut self, wav: &[u8]) -> Result<f32> {
        let f = crate::config::home().join("reveil").join("phrase.wav");
        std::fs::write(&f, wav)?;
        writeln!(self.stdin, "{}", f.display())?;
        self.stdin.flush()?;
        let r = self.line();
        let _ = std::fs::remove_file(&f);
        Ok(r?.parse()?)
    }
}

impl Drop for Spotter {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut diag = row[0];
        row[0] = i + 1;
        for (j, cb) in b.iter().enumerate() {
            let sub = diag + (ca != *cb) as usize;
            diag = row[j + 1];
            row[j + 1] = sub.min(row[j] + 1).min(diag + 1);
        }
    }
    row[b.len()]
}

/// Is this transcription "Ouro, lève-toi"? The name is unusual, so Whisper
/// may write it its own way (Euro, Oro, Houro…).
pub fn is_wake(text: &str) -> bool {
    let w = crate::words::words(text);
    // "Ouro, lève-toi" also comes out as "ou relève-toi".
    let glued = w.windows(3).any(|p| {
        matches!(p[0].as_str(), "ou" | "ouh" | "hou" | "au" | "oh")
            && p[1] == "releve"
            && p[2] == "toi"
    });
    glued || w.windows(2).enumerate().any(|(i, p)| {
        p[0].starts_with('l')
            && distance(&p[0], "leve") <= 1
            && p[1] == "toi"
            && i > 0
            && {
                let near = |s: &str| s.contains('r') && distance(s, "ouro") <= 2;
                near(&w[i - 1]) || (i > 1 && near(&format!("{}{}", w[i - 2], w[i - 1])))
            }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_ouro_leve_toi_wakes() {
        for t in [
            "Ouro, lève-toi !",
            "Euro, lève-toi.",
            "Oro lève toi",
            "Ouro, live-toi !",
            "Houro, lève-toi et ouvre YouTube",
            "Ou rot, lève-toi.",
            "ou relève-toi.",
        ] {
            assert!(is_wake(t), "{t}");
        }
        for t in [
            "Allez, lève-toi, il est tard.",
            "Lève-toi et marche.",
            "Aurore, lève-toi",
            "Papa, lève-toi",
            "Allez, relève-toi",
            "Ouro, quel temps fait-il ?",
            "Ouro",
        ] {
            assert!(!is_wake(t), "{t}");
        }
    }
}
