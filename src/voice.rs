//! Ouro's voice, by order of preference set in config (`voice_engine`):
//!
//! - **pocket**: Estelle, Kyutai's Pocket TTS — a small speech model run on
//!   this PC's processor, offline, in `%USERPROFILE%\.ouro\pocket`.
//! - **edge**: Microsoft's neural voices (Rémy, Vivienne…), free, over the
//!   Internet, through a small Python helper (edge-tts).
//! - **piper**: a neural French voice offline, in `%USERPROFILE%\.ouro\piper`.
//! - **windows**: the system voice named in config ("Paul").
//!
//! Each one falls back to the next if it fails (Estelle → Microsoft → Piper → Paul).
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
    Pocket,
    Edge { voice: String, rate: f64 },
    Piper { model: PathBuf, rate: f64 },
}

impl Spec {
    fn label(&self) -> String {
        match self {
            Spec::Pocket => "Pocket TTS estelle".into(),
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

/// A helper process: sentences in, one audio file per sentence out, in order.
struct Helper {
    child: Child,
    link: Link,
}

enum Link {
    /// One sentence per line on stdin, one file path per line on stdout.
    Pipe {
        stdin: ChildStdin,
        out: BufReader<ChildStdout>,
    },
    /// Pocket TTS: a local web server, called from a thread of its own.
    Http {
        ask: mpsc::Sender<String>,
        files: mpsc::Receiver<Result<PathBuf>>,
        /// Closing it ends the server, even if Ouro is killed.
        _job: Job,
    },
}

pub fn pocket_dir() -> PathBuf {
    crate::config::home().join("pocket")
}

/// Is Pocket TTS installed, with its French model and voice?
pub fn pocket_available() -> bool {
    [
        "pocket-tts.exe",
        "french.yaml",
        "model.safetensors",
        "tokenizer.json",
        "estelle.safetensors",
    ]
    .iter()
    .all(|f| pocket_dir().join(f).exists())
}

/// A Windows job that ends its processes when it is closed.
struct Job(windows::Win32::Foundation::HANDLE);

unsafe impl Send for Job {}

impl Job {
    fn holding(child: &Child) -> Result<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::JobObjects::*;
        unsafe {
            let job = Job(CreateJobObjectW(None, None)?);
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of_val(&info) as u32,
            )?;
            AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle()))?;
            Ok(job)
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

/// Pocket TTS streams its wav, so the sizes in the header are made up: put
/// the real ones, or Windows may refuse to play it.
fn fix_wav(wav: &mut [u8]) -> Result<()> {
    if wav.len() <= 44 || &wav[..4] != b"RIFF" || &wav[36..40] != b"data" {
        return Err(anyhow!("son illisible"));
    }
    let len = wav.len() as u32;
    wav[4..8].copy_from_slice(&(len - 8).to_le_bytes());
    wav[40..44].copy_from_slice(&(len - 44).to_le_bytes());
    Ok(())
}

/// Ask the Pocket TTS server for one sentence, waiting for it to be up.
fn pocket_sentence(port: u16, text: &str, file: &Path) -> Result<()> {
    use std::io::Read;
    use std::time::{Duration, Instant};
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let start = Instant::now();
    while std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_err() {
        if start.elapsed() > Duration::from_secs(20) {
            return Err(anyhow!("Pocket TTS ne démarre pas"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let edge = format!("ouro{:032x}", rand::random::<u128>());
    let body = format!(
        "--{edge}\r\nContent-Disposition: form-data; name=\"text\"\r\n\r\n{text}\r\n--{edge}--\r\n"
    );
    let mut wav = Vec::new();
    ureq::post(&format!("http://127.0.0.1:{port}/tts"))
        .timeout(Duration::from_secs(60))
        .set(
            "Content-Type",
            &format!("multipart/form-data; boundary={edge}"),
        )
        .send_string(&body)?
        .into_reader()
        .read_to_end(&mut wav)?;
    fix_wav(&mut wav)?;
    std::fs::write(file, wav)?;
    Ok(())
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
    /// Pocket TTS loads in 2 to 3 seconds: this returns at once, and the
    /// first sentence waits for it.
    fn start_pocket() -> Result<Self> {
        let dir = pocket_dir();
        let tmp = dir.join("tmp");
        std::fs::create_dir_all(&tmp)?;
        if let Ok(rd) = std::fs::read_dir(&tmp) {
            rd.flatten().for_each(|e| {
                let _ = std::fs::remove_file(e.path());
            });
        }
        // A free port, given back just before the server takes it.
        let port = std::net::TcpListener::bind("127.0.0.1:0")?
            .local_addr()?
            .port();
        let child = Command::new(dir.join("pocket-tts.exe"))
            .args(["serve", "--quantize", "--host", "127.0.0.1", "--port"])
            .arg(port.to_string())
            .arg("--config")
            .arg(dir.join("french.yaml"))
            .arg("--default-voice")
            .arg(dir.join("estelle.safetensors"))
            .current_dir(&dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags_hidden()
            .spawn()?;
        let job = Job::holding(&child)?;
        let (ask, asked) = mpsc::channel::<String>();
        let (done, files) = mpsc::channel();
        std::thread::spawn(move || {
            for (i, text) in asked.iter().enumerate() {
                let file = tmp.join(format!("{port}-{i}.wav"));
                let r = pocket_sentence(port, &text, &file).map(|_| file);
                if done.send(r).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            link: Link::Http {
                ask,
                files,
                _job: job,
            },
        })
    }

    fn start(spec: &Spec) -> Result<Self> {
        let mut cmd = match spec {
            Spec::Pocket => return Self::start_pocket(),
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
        Ok(Self {
            child,
            link: Link::Pipe { stdin, out },
        })
    }

    /// Queue sentences; the helper works through them in order.
    fn send(&mut self, sentences: &[String]) -> Result<()> {
        let lines = sentences.iter().map(|s| s.replace(['\n', '\r'], " "));
        match &mut self.link {
            Link::Pipe { stdin, .. } => {
                for s in lines {
                    stdin.write_all(s.as_bytes())?;
                    stdin.write_all(b"\n")?;
                }
                stdin.flush()?;
            }
            Link::Http { ask, .. } => {
                for s in lines {
                    ask.send(s)?;
                }
            }
        }
        Ok(())
    }

    /// The audio file of the next sentence.
    fn next_file(&mut self) -> Result<PathBuf> {
        let out = match &mut self.link {
            Link::Pipe { out, .. } => out,
            Link::Http { files, .. } => loop {
                match files.recv_timeout(std::time::Duration::from_millis(200)) {
                    Ok(f) => return f,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if self.child.try_wait()?.is_some() {
                            return Err(anyhow!("Pocket TTS s'est arrêté"));
                        }
                    }
                    Err(e) => return Err(e.into()),
                }
            },
        };
        let mut line = String::new();
        if out.read_line(&mut line)? == 0 {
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
        if engine == "pocket" && pocket_available() {
            specs.push(Spec::Pocket);
        }
        if (engine == "edge" || engine == "pocket") && edge_available() {
            let voice = edge_voice(&cfg.edge_voice)
                .unwrap_or(EDGE_VOICES[0].1)
                .to_string();
            specs.push(Spec::Edge {
                voice,
                rate: cfg.speaking_rate,
            });
        }
        // Piper is the chosen voice, or the fallback of the others.
        if engine != "windows" {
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
    fn streamed_wav_gets_its_real_size() {
        let mut w = b"RIFF\xff\xff\xff\x7fWAVEfmt ".to_vec();
        w.extend([0; 20]);
        w.extend(b"data\xff\xff\xff\x7f");
        w.extend([1; 100]);
        fix_wav(&mut w).unwrap();
        assert_eq!(w[4..8], 136u32.to_le_bytes());
        assert_eq!(w[40..44], 100u32.to_le_bytes());
        assert!(fix_wav(&mut b"erreur".to_vec()).is_err());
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
