//! Hand gestures in front of the webcam, during a slideshow:
//! the index finger alone moves forward, the left hand wide open goes back.
//!
//! The camera work is done by a small Python helper (MediaPipe hand
//! tracking) living in its own environment, `%USERPROFILE%\.ouro\gestes`.
//! The webcam is on only while a slideshow is on screen: the helper is
//! stopped as soon as the show ends.

use crate::ears::Hidden;
use crate::Event;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const SCRIPT: &str = include_str!("../gestes/ouro_gestes.py");

pub struct Gestures {
    tx: Sender<Event>,
    child: Arc<Mutex<Option<Child>>>,
}

fn home() -> PathBuf {
    crate::config::home().join("gestes")
}

pub fn python() -> PathBuf {
    home().join("Scripts").join("python.exe")
}

/// Whether the gesture helper's environment has been installed.
pub fn available() -> bool {
    python().exists()
}

impl Gestures {
    pub fn new(tx: Sender<Event>) -> Self {
        Self {
            tx,
            child: Arc::new(Mutex::new(None)),
        }
    }

    pub fn running(&self) -> bool {
        self.child.lock().unwrap().is_some()
    }

    /// Turn the webcam on and watch for gestures until the slideshow ends.
    pub fn start(&self) {
        if self.running() {
            return;
        }
        if !available() {
            crate::log::line("gestes : environnement absent (voir le README)");
            return;
        }
        let script = home().join("ouro_gestes.py");
        if std::fs::read_to_string(&script).ok().as_deref() != Some(SCRIPT) {
            let _ = std::fs::write(&script, SCRIPT);
        }
        let spawned = Command::new(python())
            .arg("-I")
            .arg(&script)
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .stdin(Stdio::null())
            .creation_flags_hidden()
            .spawn();
        let mut child = match spawned {
            Ok(c) => c,
            Err(e) => {
                crate::log::line(&format!("gestes : lancement impossible ({e})"));
                return;
            }
        };
        let out = child.stdout.take().unwrap();
        *self.child.lock().unwrap() = Some(child);
        crate::log::line("gestes : webcam allumée");

        let tx = self.tx.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                let line = line.trim().to_string();
                match line.as_str() {
                    "next" | "previous" => {
                        let _ = tx.send(Event::Gesture(line));
                    }
                    l if l.starts_with("error") => crate::log::line(&format!("gestes : {l}")),
                    _ => {}
                }
            }
        });

        // Stop the camera once no slideshow has been on screen for a while.
        let child = self.child.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            let mut gone_since: Option<Instant> = None;
            loop {
                std::thread::sleep(Duration::from_secs(2));
                if child.lock().unwrap().is_none() {
                    return;
                }
                if crate::slides::running() {
                    gone_since = None;
                    continue;
                }
                let since = *gone_since.get_or_insert_with(Instant::now);
                // PowerPoint takes a few seconds to open the show.
                if started.elapsed() > Duration::from_secs(30)
                    && since.elapsed() > Duration::from_secs(6)
                {
                    if let Some(mut c) = child.lock().unwrap().take() {
                        let _ = c.kill();
                        crate::log::line("gestes : diaporama terminé, webcam éteinte");
                    }
                    return;
                }
            }
        });
    }

    pub fn stop(&self) {
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
            crate::log::line("gestes : webcam éteinte");
        }
    }
}
