//! Ouro's voice: Windows' own French speech synthesis (WinRT), offline.
//!
//! The voice is chosen by name from config ("Paul" by default, the French male
//! voice shipped with Windows). Speaking is synchronous: `say` returns once the
//! sentence has finished playing, so the listener can be paused around it and
//! Ouro never hears himself.

use anyhow::{anyhow, Result};
use std::sync::mpsc;
use windows::core::HSTRING;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::MediaPlayer;
use windows::Media::SpeechSynthesis::{SpeechSynthesizer, VoiceInformation};

pub struct Voice {
    synth: SpeechSynthesizer,
    player: MediaPlayer,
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
    pub fn new(name: &str, rate: f64) -> Result<Self> {
        let synth = SpeechSynthesizer::new()?;
        let v = pick(name).ok_or_else(|| anyhow!("aucune voix française installée"))?;
        synth.SetVoice(&v)?;
        // 1.0 is Windows' normal pace; a touch quicker sounds less robotic.
        synth.Options()?.SetSpeakingRate(rate)?;
        let player = MediaPlayer::new()?;
        Ok(Self { synth, player })
    }

    pub fn name(&self) -> String {
        self.synth
            .Voice()
            .and_then(|v| v.DisplayName())
            .map(|s| s.to_string_lossy())
            .unwrap_or_default()
    }

    /// Say one sentence and wait until it has been played.
    pub fn say(&self, text: &str) -> Result<()> {
        let text = clean(text);
        if text.is_empty() {
            return Ok(());
        }
        let stream = self
            .synth
            .SynthesizeTextToStreamAsync(&HSTRING::from(text.as_str()))?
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
    use super::clean;

    #[test]
    fn never_says_jarvis_and_drops_markup() {
        assert_eq!(
            clean("**Bonjour**, je suis JARVIS."),
            "Bonjour , je suis Ouro."
        );
        assert_eq!(clean("Voir https://x.com ici"), "Voir ici");
    }
}
