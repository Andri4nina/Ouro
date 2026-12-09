//! Ouro's ears: the microphone, a voice detector, and Whisper (through Groq)
//! to turn each sentence into French text.
//!
//! The microphone stays open; while Ouro is asleep or talking the ears are
//! muted and nothing is recorded or sent. When awake, a sentence is cut where
//! you pause, sent to Groq's Whisper, and the text arrives as `Event::Heard`.

use crate::Event;
use anyhow::{anyhow, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub trait Hidden {
    fn creation_flags_hidden(&mut self) -> &mut Self;
}
impl Hidden for Command {
    fn creation_flags_hidden(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
    }
}

const RATE: usize = 16_000;
const FRAME: usize = RATE / 50; // 20 ms

pub struct Ears {
    live: Arc<AtomicBool>,
    whisper: Arc<std::sync::Mutex<Whisper>>,
}

#[derive(Clone)]
pub struct Whisper {
    pub url: String,
    pub key: String,
    pub model: String,
}

impl Ears {
    pub fn new(tx: Sender<Event>, whisper: Whisper) -> Self {
        let live = Arc::new(AtomicBool::new(false));
        let whisper = Arc::new(std::sync::Mutex::new(whisper));
        let (l, w) = (live.clone(), whisper.clone());
        std::thread::spawn(move || loop {
            if let Err(e) = capture(&tx, &l, &w) {
                crate::log::line(&format!(
                    "micro (voix) indisponible : {e} — nouvel essai dans 5 s"
                ));
            }
            std::thread::sleep(Duration::from_secs(5));
        });
        Self { live, whisper }
    }

    /// New key or model, after the configuration changed.
    pub fn set_whisper(&self, w: Whisper) {
        *self.whisper.lock().unwrap() = w;
    }

    /// Start hearing (and transcribing) what is said.
    pub fn start(&mut self) {
        self.live.store(true, Ordering::SeqCst);
    }

    /// Stop hearing: nothing is recorded or sent until `start`.
    pub fn stop(&mut self) {
        self.live.store(false, Ordering::SeqCst);
    }

    pub fn running(&self) -> bool {
        self.live.load(Ordering::SeqCst)
    }
}

/// Cuts the stream of 20 ms frames into sentences.
pub struct Detector {
    floor: f32,
    pre: std::collections::VecDeque<Vec<i16>>,
    speech: Vec<i16>,
    loud_run: usize,
    quiet_run: usize,
    voiced: usize,
    talking: bool,
}

impl Detector {
    pub fn new() -> Self {
        Self {
            floor: 0.005,
            pre: Default::default(),
            speech: Vec::new(),
            loud_run: 0,
            quiet_run: 0,
            voiced: 0,
            talking: false,
        }
    }

    pub fn reset(&mut self) {
        let floor = self.floor;
        *self = Self::new();
        self.floor = floor;
    }

    /// Feed one frame; returns a whole sentence when one has just ended.
    pub fn feed(&mut self, frame: &[i16]) -> Option<Vec<i16>> {
        let rms = (frame
            .iter()
            .map(|&s| (s as f32 / 32768.0).powi(2))
            .sum::<f32>()
            / frame.len() as f32)
            .sqrt();
        let start_level = (self.floor * 3.0).max(0.012);
        let loud = rms > start_level;
        if !self.talking {
            self.pre.push_back(frame.to_vec());
            if self.pre.len() > 15 {
                self.pre.pop_front(); // 300 ms kept from before the voice
            }
            self.loud_run = if loud { self.loud_run + 1 } else { 0 };
            if self.loud_run >= 3 {
                self.talking = true;
                self.voiced = 0;
                self.quiet_run = 0;
                self.speech = self.pre.drain(..).flatten().collect();
            } else {
                let a = if rms < self.floor { 0.05 } else { 0.01 };
                self.floor = (self.floor * (1.0 - a) + rms * a).clamp(0.001, 0.05);
            }
            return None;
        }
        self.speech.extend_from_slice(frame);
        if rms > start_level * 0.6 {
            self.voiced += 1;
            self.quiet_run = 0;
        } else {
            self.quiet_run += 1;
        }
        let too_long = self.speech.len() > RATE * 15;
        if self.quiet_run >= 35 || too_long {
            // 700 ms of quiet ends the sentence.
            self.talking = false;
            self.loud_run = 0;
            let s = std::mem::take(&mut self.speech);
            if self.voiced >= 15 {
                return Some(s); // at least 300 ms of voice
            }
        }
        None
    }
}

fn capture(
    tx: &Sender<Event>,
    live: &Arc<AtomicBool>,
    whisper: &Arc<std::sync::Mutex<Whisper>>,
) -> Result<()> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or_else(|| anyhow!("aucun micro"))?;
    let supported = device.default_input_config()?;
    let channels = supported.channels() as usize;
    let rate = supported.sample_rate() as f32;
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();

    let (pcm_tx, pcm_rx) = std::sync::mpsc::channel::<Vec<f32>>();
    let (dead_tx, dead_rx) = std::sync::mpsc::channel::<String>();
    let on_err = move |e: cpal::Error| {
        let msg = e.to_string();
        // An overrun drops a few samples; it is not worth restarting for.
        if !msg.to_lowercase().contains("underrun") && !msg.to_lowercase().contains("overrun") {
            let _ = dead_tx.send(msg);
        }
    };
    let stream = match format {
        cpal::SampleFormat::F32 => {
            let t = pcm_tx.clone();
            device.build_input_stream(
                config.clone(),
                move |d: &[f32], _: &cpal::InputCallbackInfo| {
                    let _ = t.send(d.chunks(channels).map(|f| f[0]).collect());
                },
                on_err,
                None,
            )?
        }
        cpal::SampleFormat::I16 => {
            let t = pcm_tx.clone();
            device.build_input_stream(
                config.clone(),
                move |d: &[i16], _: &cpal::InputCallbackInfo| {
                    let _ = t.send(d.chunks(channels).map(|f| f[0] as f32 / 32768.0).collect());
                },
                on_err,
                None,
            )?
        }
        other => anyhow::bail!("format de micro non géré : {other:?}"),
    };
    stream.play()?;
    crate::log::line("micro de la voix ouvert");

    // Resample to 16 kHz by averaging (a crude low-pass, fine for speech).
    let step = RATE as f32 / rate;
    let (mut acc, mut n, mut pos) = (0.0f32, 0u32, 0.0f32);
    let mut frame: Vec<i16> = Vec::with_capacity(FRAME);
    let mut det = Detector::new();
    let mut was_live = false;
    loop {
        if let Ok(why) = dead_rx.try_recv() {
            anyhow::bail!("flux micro interrompu : {why}");
        }
        let Ok(chunk) = pcm_rx.recv_timeout(Duration::from_millis(500)) else {
            continue;
        };
        let is_live = live.load(Ordering::SeqCst);
        if is_live != was_live {
            det.reset();
            frame.clear();
            was_live = is_live;
        }
        if !is_live {
            continue;
        }
        for s in chunk {
            acc += s;
            n += 1;
            pos += step;
            if pos >= 1.0 {
                pos -= 1.0;
                let v = (acc / n as f32).clamp(-1.0, 1.0);
                acc = 0.0;
                n = 0;
                frame.push((v * 32767.0) as i16);
                if frame.len() == FRAME {
                    if let Some(sentence) = det.feed(&frame) {
                        let (tx, w) = (tx.clone(), whisper.lock().unwrap().clone());
                        let ended = Instant::now();
                        std::thread::spawn(move || match transcribe(&w, &sentence) {
                            Ok(text) if !text.is_empty() => {
                                let _ = tx.send(Event::Heard(text, ended));
                            }
                            Ok(_) => {}
                            Err(e) => {
                                let _ = tx.send(Event::EarsStopped(e.to_string()));
                            }
                        });
                    }
                    frame.clear();
                }
            }
        }
    }
}

pub fn wav(samples: &[i16]) -> Vec<u8> {
    let data = samples.len() * 2;
    let mut w = Vec::with_capacity(44 + data);
    w.extend(b"RIFF");
    w.extend(((36 + data) as u32).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend(1u16.to_le_bytes()); // PCM
    w.extend(1u16.to_le_bytes()); // mono
    w.extend((RATE as u32).to_le_bytes());
    w.extend((RATE as u32 * 2).to_le_bytes());
    w.extend(2u16.to_le_bytes());
    w.extend(16u16.to_le_bytes());
    w.extend(b"data");
    w.extend((data as u32).to_le_bytes());
    for s in samples {
        w.extend(s.to_le_bytes());
    }
    w
}

/// Phrases Whisper invents out of noise or silence.
fn hallucination(text: &str) -> bool {
    let f = crate::words::fold(text);
    [
        "sous-titres",
        "sous-titrage",
        "amara.org",
        "merci d'avoir regarde",
        "abonnez-vous",
        "merci de votre attention",
        "radio-canada",
        "j'espere que vous avez apprecie",
    ]
    .iter()
    .any(|h| f.contains(h))
}

fn transcribe(w: &Whisper, samples: &[i16]) -> Result<String> {
    if w.key.trim().is_empty() {
        anyhow::bail!(
            "Il me manque la clé d'API Groq pour vous entendre. Ajoutez-la dans ma configuration."
        );
    }
    let boundary = format!("ouro{}", rand::random::<u64>());
    let mut body = Vec::new();
    for (k, v) in [
        ("model", w.model.as_str()),
        ("language", "fr"),
        ("response_format", "json"),
        ("temperature", "0"),
    ] {
        body.extend(
            format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{k}\"\r\n\r\n{v}\r\n")
                .as_bytes(),
        );
    }
    body.extend(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"phrase.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend(wav(samples));
    body.extend(format!("\r\n--{boundary}--\r\n").as_bytes());
    let resp = ureq::post(&w.url)
        .timeout(Duration::from_secs(30))
        .set("Authorization", &format!("Bearer {}", w.key.trim()))
        .set("Content-Type", &format!("multipart/form-data; boundary={boundary}"))
        .send_bytes(&body)
        .map_err(|e| match e {
            ureq::Error::Status(401 | 403, _) => anyhow!("Groq refuse la clé d'API. Vérifiez-la dans ma configuration."),
            ureq::Error::Status(429, _) => anyhow!("Groq indique une limite atteinte pour l'écoute. Réessayez dans un instant."),
            ureq::Error::Status(code, r) => {
                let detail = r.into_string().unwrap_or_default();
                crate::log::line(&format!("whisper {code} : {}", detail.chars().take(300).collect::<String>()));
                anyhow!("La transcription a échoué. Le détail est dans le journal.")
            }
            other => {
                crate::log::line(&format!("whisper : {other}"));
                anyhow!("Je n'arrive pas à joindre Groq pour vous entendre. Vérifiez la connexion internet.")
            }
        })?;
    let v: serde_json::Value = resp.into_json()?;
    let text = v["text"].as_str().unwrap_or("").trim().to_string();
    Ok(if hallucination(&text) {
        String::new()
    } else {
        text
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(n: usize, amp: f32) -> Vec<i16> {
        (0..n)
            .map(|i| ((i as f32 * 0.3).sin() * amp * 32767.0) as i16)
            .collect()
    }

    #[test]
    fn a_sentence_is_cut_at_the_pause() {
        let mut d = Detector::new();
        let mut got = Vec::new();
        let mut feed = |samples: Vec<i16>| {
            for f in samples.chunks(FRAME) {
                if let Some(s) = d.feed(f) {
                    got.push(s.len());
                }
            }
        };
        feed(tone(RATE, 0.002)); // 1 s of room noise
        feed(tone(RATE, 0.2)); // 1 s of voice
        feed(tone(RATE, 0.002)); // 1 s of quiet
        assert_eq!(got.len(), 1);
        assert!(got[0] >= RATE && got[0] < RATE * 2);
    }

    #[test]
    fn a_click_is_not_a_sentence() {
        let mut d = Detector::new();
        let mut v = tone(RATE, 0.002);
        v.extend(tone(FRAME * 4, 0.3));
        v.extend(tone(RATE, 0.002));
        assert!(v.chunks(FRAME).all(|f| d.feed(f).is_none()));
    }

    #[test]
    fn wav_header_is_well_formed() {
        let w = wav(&[0, 1, -1]);
        assert_eq!(&w[0..4], b"RIFF");
        assert_eq!(w.len(), 44 + 6);
        assert!(hallucination(
            "Sous-titres réalisés par la communauté d'Amara.org"
        ));
        assert!(!hallucination("Ouvre Word"));
    }
}
