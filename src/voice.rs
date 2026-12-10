//! Ouro's voice, by order of preference set in config (`voice_engine`):
//!
//! - **edge**: Microsoft's neural voices (Rémy, Vivienne…) — the most human,
//!   free, over the Internet, through a small Python helper (edge-tts).
//! - **piper**: a neural French voice offline, in `%USERPROFILE%\.ouro\piper`.
//! - **windows**: the system voice named in config ("Paul").
//!
//! Each one falls back to the next if it fails (no Internet → Piper → Paul).
//! The helpers stay running, and answers are cut into sentences: the first
//! one plays while the next ones are being made. Speaking is synchronous:
//! `say` returns once everything has been played, so the ears can be muted
//! around it and Ouro never hears himself.

use crate::config::Config;
use crate::ears::Hidden;
use anyhow::{anyhow, Result};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{mpsc, Mutex};
use windows::core::HSTRING;
use windows::Foundation::Uri;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::MediaPlayer;
use windows::Media::SpeechSynthesis::{SpeechSynthesizer, VoiceInformation};

/// Microsoft voices by short spoken name.
pub const EDGE_VOICES: &[(&str, &str)] = &[
    ("remy", "fr-FR-RemyMultilingualNeural"),
    ("vivienne", "fr-FR-VivienneMultilingualNeural"),
    ("henri", "fr-FR-HenriNeural"),
    ("denise", "fr-FR-DeniseNeural"),
];

const SCRIPT: &str = include_str!("../voix/ouro_voix.py");

#[derive(Clone)]
enum Spec {
    Edge { voice: String, rate: f64 },
    Piper { model: PathBuf, rate: f64 },
}

impl Spec {
    fn label(&self) -> String {
        match self {
            Spec::Edge { voice, .. } => format!("Microsoft {voice}"),
            Spec::Piper { model, .. } => format!(
                "Piper {}",
                model.file_stem().unwrap_or_default().to_string_lossy()
            ),
        }
    }
}

struct Engine {
    spec: Spec,
    helper: Mutex<Option<Helper>>,
}

pub struct Voice {
    synth: Option<SpeechSynthesizer>,
    player: MediaPlayer,
    engines: Vec<Engine>,
}

/// A helper process: one sentence per line in, one audio file path per line out.
struct Helper {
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

/// The Python of Ouro's venv (shared with the gesture helper).
fn venv_python() -> PathBuf {
    crate::config::home()
        .join("gestes")
        .join("Scripts")
        .join("python.exe")
}

/// Is the Microsoft voice helper installed (edge-tts in the venv)?
pub fn edge_available() -> bool {
    venv_python().exists()
        && crate::config::home()
            .join("gestes")
            .join("Lib")
            .join("site-packages")
            .join("edge_tts")
            .is_dir()
}

/// The full Microsoft name of a voice ("remy" → fr-FR-RemyMultilingualNeural).
pub fn edge_voice(name: &str) -> Option<&'static str> {
    let n = crate::words::fold(name);
    EDGE_VOICES
        .iter()
        .find(|(k, full)| *k == n || crate::words::fold(full) == n)
        .map(|(_, f)| *f)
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

impl Helper {
    fn start(spec: &Spec) -> Result<Self> {
        let mut cmd = match spec {
            Spec::Piper { model, rate } => {
                let out_dir = piper_dir().join("tmp");
                std::fs::create_dir_all(&out_dir)?;
                // length_scale > 1 is slower. Piper's natural pace is already
                // right: only a clearly different speaking_rate changes it.
                let rate = if (rate - 1.0).abs() < 0.1 { 1.0 } else { *rate };
                let scale = format!("{:.2}", 1.0 / rate.clamp(0.5, 2.0));
                let mut c = Command::new(piper_exe());
                c.arg("--model")
                    .arg(model)
                    .arg("--output_dir")
                    .arg(&out_dir)
                    // More variation in tone and rhythm than Piper's
                    // defaults (0.667 / 0.8): less flat.
                    .args([
                        "--length_scale",
                        &scale,
                        "--noise_scale",
                        "0.8",
                        "--noise_w",
                        "1.0",
                    ])
                    .args(["--sentence_silence", "0.3"])
                    .current_dir(piper_exe().parent().unwrap());
                c
            }
            Spec::Edge { voice, rate } => {
                let dir = crate::config::home().join("edge");
                std::fs::create_dir_all(&dir)?;
                let script = dir.join("ouro_voix.py");
                if std::fs::read_to_string(&script).ok().as_deref() != Some(SCRIPT) {
                    std::fs::write(&script, SCRIPT)?;
                }
                // Sentences left over from last time (a file still being
                // played can't be deleted at once).
                if let Ok(rd) = std::fs::read_dir(dir.join("tmp")) {
                    rd.flatten().for_each(|e| {
                        let _ = std::fs::remove_file(e.path());
                    });
                }
                let pct = ((rate - 1.0) * 100.0).round() as i32;
                let mut c = Command::new(venv_python());
                c.arg("-I")
                    .arg(&script)
                    .arg(voice)
                    .arg(format!("{pct:+}%"))
                    .arg(dir.join("tmp"))
                    .current_dir(&dir);
                c
            }
        };
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags_hidden()
            .spawn()?;
        let stdin = child.stdin.take().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        if matches!(spec, Spec::Edge { .. }) {
            // The Python helper says "ready" once edge-tts is imported.
            let mut line = String::new();
            out.read_line(&mut line)?;
            if line.trim() != "ready" {
                return Err(anyhow!("la voix Microsoft ne démarre pas"));
            }
        }
        Ok(Self { child, stdin, out })
    }

    /// Queue sentences; the helper works through them in order.
    fn send(&mut self, sentences: &[String]) -> Result<()> {
        for s in sentences {
            self.stdin
                .write_all(s.replace(['\n', '\r'], " ").as_bytes())?;
            self.stdin.write_all(b"\n")?;
        }
        self.stdin.flush()?;
        Ok(())
    }

    /// The audio file of the next sentence.
    fn next_file(&mut self) -> Result<PathBuf> {
        let mut line = String::new();
        if self.out.read_line(&mut line)? == 0 {
            return Err(anyhow!("la voix s'est arrêtée"));
        }
        let line = line.trim();
        if let Some(e) = line.strip_prefix("ERR ") {
            return Err(anyhow!("{e}"));
        }
        Ok(PathBuf::from(line))
    }
}

impl Drop for Helper {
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
        let engine = cfg.voice_engine.to_lowercase();
        let mut specs = Vec::new();
        if engine == "edge" && edge_available() {
            let voice = edge_voice(&cfg.edge_voice)
                .unwrap_or(EDGE_VOICES[0].1)
                .to_string();
            specs.push(Spec::Edge {
                voice,
                rate: cfg.speaking_rate,
            });
        }
        // Piper is the chosen voice, or the fallback of a Microsoft voice
        // when the Internet is gone.
        if engine == "piper" || engine == "edge" {
            if let Some(model) = piper_model(&cfg.piper_voice) {
                specs.push(Spec::Piper {
                    model,
                    rate: cfg.speaking_rate,
                });
            }
        }
        if synth.is_none() && specs.is_empty() {
            return Err(anyhow!("aucune voix française disponible"));
        }
        let engines = specs
            .into_iter()
            .enumerate()
            .map(|(i, spec)| {
                // The chosen voice is started now, so it is ready for the
                // first answer; a fallback only when it is needed.
                let helper = if i == 0 {
                    Helper::start(&spec)
                        .map_err(|e| crate::log::line(&format!("{} : {e}", spec.label())))
                        .ok()
                } else {
                    None
                };
                Engine {
                    spec,
                    helper: Mutex::new(helper),
                }
            })
            .collect();
        Ok(Self {
            synth,
            player: MediaPlayer::new()?,
            engines,
        })
    }

    pub fn name(&self) -> String {
        if let Some(e) = self.engines.first() {
            return e.spec.label();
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
        for e in &self.engines {
            match self.say_with(e, &text) {
                Ok(()) => return Ok(()),
                Err(err) => {
                    crate::log::line(&format!("{} : {err} — voix suivante", e.spec.label()))
                }
            }
        }
        self.say_windows(&text)
    }

    fn say_with(&self, engine: &Engine, text: &str) -> Result<()> {
        let mut guard = engine.helper.lock().unwrap();
        if guard.is_none() {
            *guard = Some(Helper::start(&engine.spec)?);
        }
        let sentences = sentences(text);
        let mut played = 0;
        let result = (|| {
            let h = guard.as_mut().unwrap();
            h.send(&sentences)?;
            for _ in &sentences {
                let f = h.next_file()?;
                self.play_file(&f);
                played += 1;
                let _ = std::fs::remove_file(&f);
            }
            Ok(())
        })();
        if result.is_err() {
            *guard = None; // restarted next time
            if played > 0 {
                // Half said already: don't start over with another voice.
                return Ok(());
            }
        }
        result
    }

    fn play_file(&self, f: &Path) {
        let is_wav = f
            .extension()
            .map_or(false, |e| e.eq_ignore_ascii_case("wav"));
        if is_wav {
            use windows::Win32::Media::Audio::{PlaySoundW, SND_FILENAME, SND_NODEFAULT, SND_SYNC};
            let path = HSTRING::from(f.as_os_str());
            unsafe {
                let _ = PlaySoundW(&path, None, SND_FILENAME | SND_SYNC | SND_NODEFAULT);
            }
            return;
        }
        let uri = format!("file:///{}", f.to_string_lossy().replace('\\', "/"));
        let played = (|| -> Result<()> {
            let source = MediaSource::CreateFromUri(&Uri::CreateUri(&HSTRING::from(uri))?)?;
            self.play(&source, 60)
        })();
        if let Err(e) = played {
            crate::log::line(&format!("lecture : {e}"));
        }
    }

    /// Play a source and wait for its end (or `limit` seconds at most).
    fn play(&self, source: &MediaSource, limit: u64) -> Result<()> {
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
        self.player.SetSource(source)?;
        self.player.Play()?;
        // A stuck player must not freeze Ouro forever.
        let _ = rx.recv_timeout(std::time::Duration::from_secs(limit));
        let _ = self.player.RemoveMediaEnded(ended);
        let _ = self.player.RemoveMediaFailed(failed);
        Ok(())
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
        self.play(&source, 5 + text.len() as u64 / 8)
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
