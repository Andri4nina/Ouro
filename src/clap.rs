//! Hand claps and finger snaps, from the microphone, offline.
//!
//! A clap or a snap is a transient: the level jumps far above the room's
//! background in a few milliseconds and is gone a few tens of milliseconds
//! later. Speech and music rise slowly and last, so they are not counted.
//! Every transient sends `Event::Clap`; two 150–900 ms apart also send
//! `Event::DoubleClap`.

use crate::Event;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

const WINDOW_MS: f32 = 5.0;
const COOLDOWN: Duration = Duration::from_millis(140);
const DOUBLE_MIN: Duration = Duration::from_millis(150);
const DOUBLE_MAX: Duration = Duration::from_millis(900);

/// Pure detector, fed with 5 ms windows of RMS level.
pub struct Detector {
    floor: f32,
    pending: Option<(f32, u32)>,
    last: Option<Instant>,
    last_clap: Option<Instant>,
}

pub enum Hit {
    Single,
    Double,
}

impl Detector {
    pub fn new() -> Self {
        Self {
            floor: 0.01,
            pending: None,
            last: None,
            last_clap: None,
        }
    }

    /// Feed one window's RMS; returns what was recognised, if anything.
    pub fn feed(&mut self, rms: f32, now: Instant) -> Option<Hit> {
        // A candidate is confirmed if the sound died down quickly.
        if let Some((peak, age)) = self.pending {
            let age = age + 1;
            if age >= 12 {
                // 60 ms later
                self.pending = None;
                if rms < peak * 0.35 {
                    return self.hit(now);
                }
            } else {
                self.pending = Some((peak.max(rms), age));
            }
            return None;
        }
        let cooled = self.last.map(|t| now - t > COOLDOWN).unwrap_or(true);
        let loud = rms > 0.06 && rms > self.floor * 7.0;
        if loud && cooled {
            self.pending = Some((rms, 0));
            self.last = Some(now);
        } else {
            // Background level follows slowly, and only the quiet parts.
            let a = if rms < self.floor { 0.05 } else { 0.005 };
            self.floor = (self.floor * (1.0 - a) + rms * a).max(0.002);
        }
        None
    }

    fn hit(&mut self, now: Instant) -> Option<Hit> {
        let prev = self.last_clap.replace(now);
        if let Some(p) = prev {
            let gap = now - p;
            if gap >= DOUBLE_MIN && gap <= DOUBLE_MAX {
                self.last_clap = None;
                return Some(Hit::Double);
            }
        }
        Some(Hit::Single)
    }
}

/// Listen to the default microphone forever, on its own thread.
pub fn spawn(tx: Sender<Event>) {
    std::thread::spawn(move || loop {
        if let Err(e) = listen(tx.clone()) {
            crate::log::line(&format!(
                "micro (claps) indisponible : {e} — nouvel essai dans 10 s"
            ));
        }
        std::thread::sleep(Duration::from_secs(10));
    });
}

fn listen(tx: Sender<Event>) -> anyhow::Result<()> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| anyhow::anyhow!("aucun micro"))?;
    let supported = device.default_input_config()?;
    let channels = supported.channels() as usize;
    let rate = supported.sample_rate() as f32;
    let per_window = ((rate * WINDOW_MS / 1000.0) as usize).max(1);
    let format = supported.sample_format();
    let config: cpal::StreamConfig = supported.into();

    let (dead_tx, dead_rx) = std::sync::mpsc::channel::<String>();
    let mut det = Detector::new();
    let mut sum = 0.0f32;
    let mut n = 0usize;
    let mut on_samples = move |mono: &mut dyn Iterator<Item = f32>| {
        for s in mono {
            sum += s * s;
            n += 1;
            if n == per_window {
                let rms = (sum / n as f32).sqrt();
                sum = 0.0;
                n = 0;
                match det.feed(rms, Instant::now()) {
                    Some(Hit::Single) => {
                        let _ = tx.send(Event::Clap(Instant::now()));
                    }
                    Some(Hit::Double) => {
                        let _ = tx.send(Event::Clap(Instant::now()));
                        let _ = tx.send(Event::DoubleClap(Instant::now()));
                    }
                    None => {}
                }
            }
        }
    };
    let err_tx = dead_tx.clone();
    let on_err = move |e: cpal::Error| {
        let msg = e.to_string();
        // An overrun drops a few samples; it is not worth restarting for.
        let m = msg.to_lowercase();
        if !m.contains("underrun") && !m.contains("overrun") {
            let _ = err_tx.send(msg);
        }
    };
    let stream = match format {
        cpal::SampleFormat::F32 => device.build_input_stream(
            config.clone(),
            move |data: &[f32], _: &cpal::InputCallbackInfo| {
                on_samples(&mut data.chunks(channels).map(|f| f[0]))
            },
            on_err,
            None,
        )?,
        cpal::SampleFormat::I16 => device.build_input_stream(
            config.clone(),
            move |data: &[i16], _: &cpal::InputCallbackInfo| {
                on_samples(&mut data.chunks(channels).map(|f| f[0] as f32 / 32768.0))
            },
            on_err,
            None,
        )?,
        other => anyhow::bail!("format de micro non géré : {other:?}"),
    };
    stream.play()?;
    crate::log::line("écoute des claps active");
    let why = dead_rx.recv().unwrap_or_default();
    anyhow::bail!("flux micro interrompu : {why}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(levels: &[f32]) -> (usize, usize) {
        let mut d = Detector::new();
        let t0 = Instant::now();
        let (mut s, mut dbl) = (0, 0);
        for (i, &l) in levels.iter().enumerate() {
            match d.feed(l, t0 + Duration::from_millis(5 * i as u64)) {
                Some(Hit::Single) => s += 1,
                Some(Hit::Double) => dbl += 1,
                None => {}
            }
        }
        (s, dbl)
    }

    fn clap(v: &mut Vec<f32>) {
        v.extend([0.5, 0.3, 0.1]);
        v.extend(std::iter::repeat(0.005).take(17));
    }

    #[test]
    fn two_claps_make_a_double() {
        let mut v = vec![0.005; 100];
        clap(&mut v);
        v.extend(std::iter::repeat(0.005).take(60)); // ~400 ms apart
        clap(&mut v);
        v.extend(std::iter::repeat(0.005).take(40));
        assert_eq!(run(&v), (1, 1));
    }

    #[test]
    fn talking_is_not_a_clap() {
        let mut v = vec![0.005; 100];
        v.extend(std::iter::repeat(0.2).take(200)); // a long loud sound
        assert_eq!(run(&v), (0, 0));
    }
}
