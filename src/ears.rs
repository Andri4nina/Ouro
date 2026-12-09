//! Ouro's ears: Windows' French dictation, continuous.
//!
//! Uses the WinRT speech recogniser with the dictation topic. It needs
//! "Reconnaissance vocale en ligne" switched on in Windows' privacy settings;
//! `online_speech_allowed` tells whether it is.

use crate::Event;
use anyhow::{bail, Result};
use std::process::Command;
use std::sync::mpsc::Sender;
use std::time::Instant;
use windows::core::HSTRING;
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Globalization::Language;
use windows::Media::SpeechRecognition::{
    SpeechContinuousRecognitionCompletedEventArgs, SpeechContinuousRecognitionResultGeneratedEventArgs,
    SpeechContinuousRecognitionSession, SpeechRecognitionConfidence, SpeechRecognitionResultStatus,
    SpeechRecognitionScenario, SpeechRecognitionTopicConstraint, SpeechRecognizer,
};

pub struct Ears {
    _rec: SpeechRecognizer,
    session: SpeechContinuousRecognitionSession,
    running: bool,
}

/// Whether the user has switched on Windows' online speech recognition.
pub fn online_speech_allowed() -> bool {
    let out = Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Speech_OneCore\Settings\OnlineSpeechPrivacy",
            "/v",
            "HasAccepted",
        ])
        .creation_flags_hidden()
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout).contains("0x1"),
        Err(_) => false,
    }
}

pub trait Hidden {
    fn creation_flags_hidden(&mut self) -> &mut Self;
}
impl Hidden for Command {
    fn creation_flags_hidden(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
    }
}

impl Ears {
    pub fn new(tx: Sender<Event>) -> Result<Self> {
        let lang = Language::CreateLanguage(&HSTRING::from("fr-FR"))?;
        let rec = SpeechRecognizer::Create(&lang)?;
        let topic = SpeechRecognitionTopicConstraint::Create(
            SpeechRecognitionScenario::Dictation,
            &HSTRING::from("dictee"),
        )?;
        rec.Constraints()?.Append(&topic)?;
        let compiled = rec.CompileConstraintsAsync()?.join()?;
        let status = compiled.Status()?;
        if status != SpeechRecognitionResultStatus::Success {
            bail!("la reconnaissance vocale n'a pas pu démarrer ({status:?})");
        }
        // Let a sentence breathe before it is cut, and never stop on silence.
        let t = rec.Timeouts()?;
        t.SetEndSilenceTimeout(TimeSpan { duration: 8_000_000 })?; // 0.8 s
        t.SetInitialSilenceTimeout(TimeSpan { duration: 36_000_000_000 })?;
        t.SetBabbleTimeout(TimeSpan { duration: 0 })?;
        let session = rec.ContinuousRecognitionSession()?;
        session.SetAutoStopSilenceTimeout(TimeSpan { duration: 864_000_000_000 })?; // 24 h

        let heard = tx.clone();
        session.ResultGenerated(&TypedEventHandler::new(move |_, args: windows::core::Ref<SpeechContinuousRecognitionResultGeneratedEventArgs>| {
            if let Ok(a) = args.ok() {
                let r = a.Result()?;
                let ok = r.Status()? == SpeechRecognitionResultStatus::Success
                    && r.Confidence()? != SpeechRecognitionConfidence::Rejected;
                if ok {
                    let text = r.Text()?.to_string_lossy();
                    let _ = heard.send(Event::Heard(text, Instant::now()));
                }
            }
            Ok(())
        }))?;
        session.Completed(&TypedEventHandler::new(move |_, args: windows::core::Ref<SpeechContinuousRecognitionCompletedEventArgs>| {
            let why = match args.ok() {
                Ok(a) => format!("{:?}", a.Status()?),
                Err(_) => "inconnu".into(),
            };
            let _ = tx.send(Event::EarsStopped(why));
            Ok(())
        }))?;
        Ok(Self { _rec: rec, session, running: false })
    }

    pub fn start(&mut self) -> Result<()> {
        if !self.running {
            self.session.StartAsync()?.join()?;
            self.running = true;
        }
        Ok(())
    }

    pub fn stop(&mut self) {
        if self.running {
            let _ = self.session.CancelAsync().and_then(|a| a.join());
            self.running = false;
        }
    }

    /// The session ended on its own (network, error): it must be restarted.
    pub fn mark_stopped(&mut self) {
        self.running = false;
    }

    pub fn running(&self) -> bool {
        self.running
    }
}
