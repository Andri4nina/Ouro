//! Ouro's voice.
//!
//! - **Piper** (default when installed): a natural neural French voice, offline,
//!   in `%USERPROFILE%\.ouro\piper`. Piper stays running so the voice is loaded
//!   once; answers are cut into sentences, so the first one is played while
//!   the next ones are being made.
//! - **Windows** (fallback): the system voice named in config ("Paul").
//!
//! Speaking is synchronous: `say` returns once everything has been played, so
//! the ears can be muted around it and Ouro never hears himself.

use crate::config::Config;
use crate::ears::Hidden;
use anyhow::{anyhow, Result};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{mpsc, Mutex};
use windows::core::HSTRING;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::MediaPlayer;
use windows::Media::SpeechSynthesis::{SpeechSynthesizer, VoiceInformation};

pub struct Voice {
    synth: Option<SpeechSynthesizer>,
    player: MediaPlayer,
    piper: Option<Mutex<Option<Piper>>>,
    piper_cfg: Option<(PathBuf, f64)>,
}

struct Piper {
    child: Child,
    stdin: ChildStdin,
    out: BufReader<ChildStdout>,
}

pub fn piper_dir() -> PathBuf {
    crate::config::home().join("piper")
}

fn piper_exe() -> PathBuf {
    piper_dir().join("piper").join("piper.exe")
}

/// Installed Piper voices, by file name (fr_FR-tom-medium…).
pub fn piper_voices() -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(piper_dir())
        .map(|rd| {
            rd.flatten()
                .filter_map(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .strip_suffix(".onnx")
                        .map(String::from)
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// The short spoken name of a Piper voice: fr_FR-tom-medium → tom.
pub fn short_name(voice: &str) -> String {
    voice.split('-').nth(1).unwrap_or(voice).replace('_', " ")
}

/// The model file for a Piper voice name, if it is installed.
pub fn piper_model(name: &str) -> Option<PathBuf> {
    let m = piper_dir().join(format!("{name}.onnx"));
    (m.exists() && piper_exe().exists()).then_some(m)
}

impl Piper {
    fn start(model: &Path, rate: f64) -> Result<Self> {
        let out_dir = piper_dir().join("tmp");
        std::fs::create_dir_all(&out_dir)?;
        // length_scale > 1 is slower. Piper's natural pace is already right:
        // only a clearly different speaking_rate changes it.
        let rate = if (rate - 1.0).abs() < 0.1 { 1.0 } else { rate };
        let scale = format!("{:.2}", 1.0 / rate.clamp(0.5, 2.0));
        let mut child = Command::new(piper_exe())
            .arg("--model")
            .arg(model)
            .arg("--output_dir")
            .arg(&out_dir)
            // More variation in tone and rhythm than Piper's defaults
            // (0.667 / 0.8): less flat, more like someone talking.
            .args([
                "--length_scale",
                &scale,
                "--noise_scale",
                "0.8",
                "--noise_w",
                "1.0",
            ])
            .args(["--sentence_silence", "0.3"])
            .current_dir(piper_exe().parent().unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags_hidden()
            .spawn()?;
        let stdin = child.stdin.take().unwrap();
        let out = BufReader::new(child.stdout.take().unwrap());
        Ok(Self { child, stdin, out })
    }

    /// Queue sentences; Piper works through them in order.
    fn send(&mut self, sentences: &[String]) -> Result<()> {
        for s in sentences {
            self.stdin
                .write_all(s.replace(['\n', '\r'], " ").as_bytes())?;
            self.stdin.write_all(b"\n")?;
        }
        self.stdin.flush()?;
        Ok(())
    }

    /// The wav file of the next sentence.
    fn next_file(&mut self) -> Result<PathBuf> {
        let mut line = String::new();
        if self.out.read_line(&mut line)? == 0 {
            return Err(anyhow!("piper s'est arrêté"));
        }
        Ok(PathBuf::from(line.trim()))
    }
}

impl Drop for Piper {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

fn pick(name: &str) -> Option<VoiceInformation> {
    let all = SpeechSynthesizer::AllVoices().ok()?;
    let want = name.to_lowercase();
    let mut french = None;
    for v in all {
        let n = v.DisplayName().ok()?.to_string_lossy().to_lowercase();
        let fr = v.Language().ok()?.to_string_lossy().starts_with("fr");
        if fr && n.contains(&want) {
            return Some(v);
        }
        if fr && french.is_none() {
            french = Some(v);
        }
    }
    french
}

impl Voice {
    pub fn new(cfg: &Config) -> Result<Self> {
        let synth = match pick(&cfg.voice) {
            Some(v) => {
                let s = SpeechSynthesizer::new()?;
                s.SetVoice(&v)?;
                s.Options()?.SetSpeakingRate(cfg.speaking_rate)?;
                Some(s)
            }
            None => None,
        };
        let piper_cfg = if cfg.voice_engine.eq_ignore_ascii_case("piper") {
            piper_model(&cfg.piper_voice).map(|m| (m, cfg.speaking_rate))
        } else {
            None
        };
        if synth.is_none() && piper_cfg.is_none() {
            return Err(anyhow!("aucune voix française disponible"));
        }
        let piper = piper_cfg.as_ref().map(|(m, r)| {
            // Started now, so the voice is loaded before the first answer.
            Mutex::new(
                Piper::start(m, *r)
                    .map_err(|e| crate::log::line(&format!("piper : {e}")))
                    .ok(),
            )
        });
        Ok(Self {
            synth,
            player: MediaPlayer::new()?,
            piper,
            piper_cfg,
        })
    }

    pub fn name(&self) -> String {
        if let Some((m, _)) = &self.piper_cfg {
            return format!(
                "Piper {}",
                m.file_stem().unwrap_or_default().to_string_lossy()
            );
        }
        self.synth
            .as_ref()
            .and_then(|s| s.Voice().ok())
            .and_then(|v| v.DisplayName().ok())
            .map(|s| s.to_string_lossy())
            .unwrap_or_default()
    }

    /// Say something and wait until it has all been played.
    pub fn say(&self, text: &str) -> Result<()> {
        let text = clean(text);
        if text.is_empty() {
            return Ok(());
        }
        if self.piper.is_some() {
            match self.say_piper(&text) {
                Ok(()) => return Ok(()),
                Err(e) => crate::log::line(&format!("piper : {e} — voix Windows")),
            }
        }
        self.say_windows(&text)
    }

    fn say_piper(&self, text: &str) -> Result<()> {
        let lock = self.piper.as_ref().unwrap();
        let mut guard = lock.lock().unwrap();
        if guard.is_none() {
            let (m, r) = self.piper_cfg.as_ref().unwrap();
            *guard = Some(Piper::start(m, *r)?);
        }
        let sentences = sentences(text);
        let result = (|| {
            let p = guard.as_mut().unwrap();
            p.send(&sentences)?;
            for _ in &sentences {
                let wav = p.next_file()?;
                self.play_file(&wav);
                let _ = std::fs::remove_file(&wav);
            }
            Ok(())
        })();
        if result.is_err() {
            *guard = None; // restarted on the next sentence
        }
        result
    }

    fn play_file(&self, wav: &Path) {
        use windows::Win32::Media::Audio::{PlaySoundW, SND_FILENAME, SND_NODEFAULT, SND_SYNC};
        let path = HSTRING::from(wav.as_os_str());
        unsafe {
            let _ = PlaySoundW(&path, None, SND_FILENAME | SND_SYNC | SND_NODEFAULT);
        }
    }

    fn say_windows(&self, text: &str) -> Result<()> {
        let synth = self
            .synth
            .as_ref()
            .ok_or_else(|| anyhow!("pas de voix Windows"))?;
        let stream = synth
            .SynthesizeTextToStreamAsync(&HSTRING::from(text))?
            .join()?;
        let content_type = stream.ContentType()?;
        let source = MediaSource::CreateFromStream(&stream, &content_type)?;
        let (tx, rx) = mpsc::channel::<()>();
        let tx2 = tx.clone();
        let ended = self
            .player
            .MediaEnded(&windows::Foundation::TypedEventHandler::new(move |_, _| {
                let _ = tx.send(());
                Ok(())
            }))?;
        let failed = self
            .player
            .MediaFailed(&windows::Foundation::TypedEventHandler::new(move |_, _| {
                let _ = tx2.send(());
                Ok(())
            }))?;
        self.player.SetSource(&source)?;
        self.player.Play()?;
        // Generous ceiling: a stuck player must not freeze Ouro forever.
        let limit = std::time::Duration::from_secs(5 + text.len() as u64 / 8);
        let _ = rx.recv_timeout(limit);
        let _ = self.player.RemoveMediaEnded(ended);
        let _ = self.player.RemoveMediaFailed(failed);
        Ok(())
    }
}

/// Cut a text into sentences, merging fragments too short to stand alone.
pub fn sentences(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        cur.push(c);
        let end = matches!(c, '.' | '!' | '?' | '…')
            && chars.get(i + 1).map_or(true, |n| n.is_whitespace());
        if end {
            let s = cur.trim().to_string();
            cur.clear();
            if s.is_empty() {
                continue;
            }
            match out.last_mut() {
                Some(last) if last.chars().count() < 12 => {
                    last.push(' ');
                    last.push_str(&s);
                }
                _ => out.push(s),
            }
        }
    }
    let rest = cur.trim();
    if !rest.is_empty() {
        out.push(rest.to_string());
    }
    out
}

/// What a model writes is not always what should be read aloud.
pub fn clean(text: &str) -> String {
    let mut s = text.replace(['*', '#', '`', '_', '>'], " ");
    // Links are useless spoken.
    s = s
        .split_whitespace()
        .filter(|w| !w.starts_with("http://") && !w.starts_with("https://"))
        .collect::<Vec<_>>()
        .join(" ");
    // His name is Ouro, whatever a model says — and said as a word.
    for bad in [
        "J.A.R.V.I.S.",
        "J.A.R.V.I.S",
        "JARVIS",
        "Jarvis",
        "jarvis",
        "OURO",
        "O.U.R.O.",
    ] {
        s = s.replace(bad, "Ouro");
    }
    s.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn never_says_jarvis_and_drops_markup() {
        assert_eq!(
            clean("**Bonjour**, je suis JARVIS."),
            "Bonjour , je suis Ouro."
        );
        assert_eq!(clean("Voir https://x.com ici"), "Voir ici");
    }

    #[test]
    fn text_is_cut_into_sentences() {
        assert_eq!(
            sentences("Oui, patron. J'ouvre Word. Autre chose ?"),
            vec!["Oui, patron.", "J'ouvre Word.", "Autre chose ?"]
        );
        assert_eq!(sentences("Version 2.5 prête"), vec!["Version 2.5 prête"]);
        assert_eq!(
            sentences("Bien. Le diaporama est prêt !"),
            vec!["Bien. Le diaporama est prêt !"]
        );
    }
}
