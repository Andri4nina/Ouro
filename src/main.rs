//! Ouro — a personal voice assistant for Windows.
//!
//! Asleep, he only listens for "Ouro, lève-toi". Awake, he hears French,
//! asks an AI what to do and does it on this PC: applications, documents,
//! PowerPoint slideshows (on a finger snap if you like), your projects.
//! Anything sensitive waits for your "oui". "Va dormir" puts him back to sleep.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod apps;
mod brain;
mod clap;
mod config;
mod desktop;
mod ears;
mod files;
mod gestures;
mod log;
mod mail;
mod memory;
mod projects;
mod slides;
mod tray;
mod voice;
mod wake;
mod weather;
mod words;
mod youtube;

use brain::{Action, Spoken, Turn};
use ears::Hidden;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use tao::event_loop::EventLoopProxy;
use tray::{Cmd, Look, Ui};

pub enum Event {
    Heard(String, Instant),
    /// "Ouro, lève-toi", heard while asleep.
    WakePhrase(Instant),
    EarsStopped(String),
    Clap(Instant),
    DoubleClap(Instant),
    Menu(Cmd),
    /// "next" or "previous", from a hand gesture in front of the webcam.
    Gesture(String),
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("--install") => return install(),
        Some("--uninstall") => return uninstall(),
        Some("--check") => return check(),
        Some("--url") => {
            // Open an address the way Ouro does (reusing an open tab).
            println!("{:?}", open_url(&args[1..].join(" ")));
            return;
        }
        Some("--windows") => {
            desktop::titles().iter().for_each(|t| println!("{t}"));
            return;
        }
        Some("--try") => {
            // Try one of the information sources: youtube|weather|mails|agenda <words>.
            let cfg = config::load();
            let rest = args.get(2..).map(|a| a.join(" ")).unwrap_or_default();
            let r = match args.get(1).map(String::as_str) {
                Some("youtube") => youtube::first_video(&rest),
                Some("weather") => weather::report(&cfg, &rest, 0),
                Some("mails") => mail::mails(&cfg, &rest, rest.is_empty()),
                Some("agenda") => mail::agenda(&cfg, 0, 7),
                _ => Err(anyhow::anyhow!("youtube | weather | mails | agenda")),
            };
            match r {
                Ok(t) => println!("{t}"),
                Err(e) => println!("erreur : {e:#}"),
            }
            return;
        }
        Some("--ask") => {
            // Ask the brain in writing; prints its answer and actions, runs nothing.
            let cfg = config::load();
            let names: Vec<String> = projects::list(&cfg.project_dirs)
                .iter()
                .map(|p| projects::name(p))
                .collect();
            // Several sentences separated by "|" are asked in turn, as a conversation.
            let all = args[1..].join(" ");
            let mut said: Vec<&str> = all.split('|').map(str::trim).collect();
            let last = said.pop().unwrap_or("");
            let mut history = Vec::new();
            for q in said {
                if let Ok(r) = brain::ask(&cfg, &names, &history, q) {
                    println!("> {q}\n  {} {:?}", r.say, r.actions);
                    history.push(brain::Turn {
                        user: q.into(),
                        ouro: format!("{}  [actions faites : {:?}]", r.say, r.actions),
                    });
                }
            }
            let t = Instant::now();
            match brain::ask(&cfg, &names, &history, last) {
                Ok(r) => println!(
                    "({} ms) dit : {}\nactions : {:?}",
                    t.elapsed().as_millis(),
                    r.say,
                    r.actions
                ),
                Err(e) => println!("erreur : {e:#}"),
            }
            return;
        }
        Some("--hear") => {
            // What the ears make of recordings (16 kHz mono wav).
            let w = config::load().whisper();
            for f in &args[1..] {
                match ears::hear_file(&w, f) {
                    Ok(t) => println!("{f} : {t}"),
                    Err(e) => println!("{f} : erreur {e:#}"),
                }
            }
            return;
        }
        Some("--slide") => {
            let to = args.get(1).map(String::as_str).unwrap_or("next");
            println!(
                "diaporama ouvert : {} ; {to} : {}",
                slides::running(),
                slides::go(to)
            );
            return;
        }
        Some("--find") => {
            let cfg = config::load();
            let q = args[2..].join(" ");
            match args.get(1).map(String::as_str) {
                Some("app") => match apps::find(&q) {
                    Some(apps::Found::App(a)) => println!("{} ({})", a.name, a.id),
                    Some(apps::Found::Command(c)) => println!("commande {c}"),
                    None => println!("rien"),
                },
                Some("project") => match projects::find(&cfg.project_dirs, &q) {
                    Some(p) => println!("{} -> {:?}", p.display(), projects::run_command(&p)),
                    None => println!("rien"),
                },
                Some(kind) => {
                    files::start_indexing();
                    loop {
                        match files::search(
                            &q,
                            match kind {
                                "slides" => files::Kind::Slides,
                                "doc" => files::Kind::Docs,
                                _ => files::Kind::Any,
                            },
                        ) {
                            files::Search::NotReady => {
                                std::thread::sleep(Duration::from_millis(100))
                            }
                            files::Search::None => break println!("rien"),
                            files::Search::Found(v) => {
                                break v.iter().for_each(|p| println!("{}", p.display()))
                            }
                        }
                    }
                }
                None => {}
            }
            return;
        }
        Some("--say") => {
            let cfg = config::load();
            let v = voice::Voice::new(&cfg).expect("voix");
            let _ = v.say(&args[1..].join(" "));
            return;
        }
        _ => {}
    }
    if !single_instance() {
        return;
    }
    log::line("démarrage d'Ouro");
    let (tx, rx) = channel();
    clap::spawn(tx.clone());
    files::start_indexing();
    std::thread::spawn(|| {
        apps::catalogue();
    });
    let tx2 = tx.clone();
    tray::run(tx, move |ui| {
        std::thread::spawn(move || Ouro::new(rx, tx2, ui).run());
    });
}

struct Pending {
    actions: Vec<Action>,
    since: Instant,
    asked: u8,
}

/// Open an address, reusing the browser tab already on that site: its home
/// page just comes back to the front, anything else (a search, a video) is
/// loaded in that tab instead of a new one.
fn open_url(url: &str) -> Option<String> {
    static LAST: std::sync::Mutex<Option<(&'static str, Instant)>> = std::sync::Mutex::new(None);
    if let Some(site) = apps::site_name(url) {
        // A site opened seconds ago may not have its title yet.
        let recent = LAST
            .lock()
            .unwrap()
            .filter(|(s, t)| *s == site && t.elapsed() < Duration::from_secs(30))
            .is_some();
        let tab =
            desktop::browser_tab(site).or_else(|| recent.then(desktop::loading_tab).flatten());
        *LAST.lock().unwrap() = Some((site, Instant::now()));
        if let Some(h) = tab {
            let done = if apps::is_home(url) {
                desktop::focus(h)
            } else {
                desktop::navigate(h, url)
            };
            log::line(&format!("onglet {site} déjà ouvert, réutilisé ({done})"));
            if done {
                return None;
            }
        }
    }
    apps::open_target(url).err().map(|e| e.to_string())
}

/// Voices Ouro can switch to by name: the Piper ones, then Windows' Paul.
fn voice_names() -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if voice::pocket_available() {
        v.push("estelle".into());
    }
    if voice::edge_available() {
        v.extend(
            voice::EDGE_VOICES
                .iter()
                .take(2)
                .map(|(k, _)| k.to_string()),
        );
    }
    v.extend(voice::piper_voices().iter().map(|p| voice::short_name(p)));
    v.push("paul".into());
    v
}

/// The names a voice may be heard as, besides its own ("Viviane", "Rémi").
fn voice_heard_names() -> Vec<String> {
    let mut v = voice_names();
    v.extend(["viviane", "vivianne", "estel", "remi", "henri", "denise"].map(String::from));
    v
}

enum Located {
    App(apps::Found),
    Project(std::path::PathBuf),
    Path(std::path::PathBuf),
    NotReady,
    Nothing,
}

struct Ouro {
    cfg: config::Config,
    rx: Receiver<Event>,
    tx: Sender<Event>,
    ui: EventLoopProxy<Ui>,
    voice: Option<voice::Voice>,
    ears: Option<ears::Ears>,
    awake: bool,
    history: Vec<Turn>,
    pending: Option<Pending>,
    armed: Option<PathBuf>,
    quiet_until: Instant,
    last_ear_problem: Option<Instant>,
    silent: bool,
    gestures: gestures::Gestures,
    /// What the last actions found out (weather, mails…), for the AI to tell.
    found: Vec<String>,
}

impl Ouro {
    fn new(rx: Receiver<Event>, tx: Sender<Event>, ui: EventLoopProxy<Ui>) -> Self {
        let cfg = config::load();
        let voice = match voice::Voice::new(&cfg) {
            Ok(v) => Some(v),
            Err(e) => {
                log::line(&format!("voix indisponible : {e}"));
                None
            }
        };
        let gestures = gestures::Gestures::new(tx.clone());
        Self {
            cfg,
            rx,
            tx,
            ui,
            voice,
            ears: None,
            awake: false,
            history: Vec::new(),
            pending: None,
            armed: None,
            quiet_until: Instant::now(),
            last_ear_problem: None,
            silent: false,
            gestures,
            found: Vec::new(),
        }
    }

    fn show(&self, look: Look, tip: &str) {
        let _ = self.ui.send_event(Ui::Show(look, tip.to_string()));
    }

    fn idle_look(&self) {
        if self.awake {
            self.show(Look::Listening, "je vous écoute");
        } else {
            self.show(Look::Dormant, "en veille — dites « Ouro, lève-toi »");
        }
    }

    /// Speak with the ears shut, so Ouro never answers his own voice.
    fn say(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        if self.silent {
            // Silent mode: nothing is said; the dot's tooltip shows it instead.
            log::line(&format!("Ouro (muet) : {text}"));
            let tip: String = text.chars().take(100).collect();
            self.show(Look::Listening, &format!("muet — {tip}"));
            return;
        }
        log::line(&format!("Ouro : {text}"));
        if let Some(e) = &self.ears {
            e.set(ears::Mode::Off);
        }
        self.show(Look::Speaking, "parle");
        if let Some(v) = &self.voice {
            if let Err(e) = v.say(text) {
                log::line(&format!("voix : {e}"));
            }
        }
        self.quiet_until = Instant::now() + Duration::from_millis(400);
        self.listen();
        self.idle_look();
    }

    /// Open the ears: to everything when awake, to the wake phrase asleep.
    fn listen(&mut self) {
        let w = self.cfg.whisper();
        let tx = &self.tx;
        let e = self
            .ears
            .get_or_insert_with(|| ears::Ears::new(tx.clone(), w.clone()));
        e.set_whisper(w);
        e.set(if self.awake {
            ears::Mode::Live
        } else {
            ears::Mode::Wake
        });
    }

    fn run(mut self) {
        self.listen();
        self.idle_look();
        log::line(&format!(
            "prêt — voix {}, cerveau {}",
            self.voice.as_ref().map(|v| v.name()).unwrap_or_default(),
            self.cfg.brain
        ));
        while let Ok(ev) = self.rx.recv() {
            match ev {
                Event::WakePhrase(t) if t > self.quiet_until && !self.awake => self.wake(),
                // Claps only wake him on a PC that can't recognise the phrase.
                Event::DoubleClap(t)
                    if t > self.quiet_until
                        && !self.awake
                        && !self.ears.as_ref().map_or(false, |e| e.can_spot()) =>
                {
                    self.wake()
                }
                Event::Clap(t) if t > self.quiet_until && self.awake => {
                    if let Some(p) = self.armed.take() {
                        log::line(&format!("claquement : diaporama {}", p.display()));
                        match files::slideshow(&p) {
                            Ok(()) => self.gestures.start(),
                            Err(e) => {
                                self.say(&format!("Je n'arrive pas à lancer le diaporama. {e}"))
                            }
                        }
                        self.idle_look();
                    }
                }
                Event::Gesture(to) => {
                    if slides::running() {
                        log::line(&format!("geste : {to}"));
                        slides::go(&to);
                    }
                }
                Event::Heard(text, t) if self.awake && t > self.quiet_until => {
                    log::line(&format!("entendu : {text}"));
                    self.handle(&text);
                }
                Event::EarsStopped(why) => {
                    // A transcription failed: say why, but not over and over.
                    log::line(&format!("écoute : {why}"));
                    if self.awake
                        && self
                            .last_ear_problem
                            .map(|t| t.elapsed() > Duration::from_secs(30))
                            .unwrap_or(true)
                    {
                        self.last_ear_problem = Some(Instant::now());
                        self.say(&why);
                    }
                }
                Event::Menu(Cmd::Wake) => {
                    if !self.awake {
                        self.wake()
                    }
                }
                Event::Menu(Cmd::Sleep) => {
                    if self.awake {
                        self.sleep()
                    }
                }
                Event::Menu(Cmd::Config) => {
                    let _ = Command::new("notepad.exe").arg(config::path()).spawn();
                }
                Event::Menu(Cmd::Memory) => {
                    if !memory::path().exists() {
                        memory::forget_all(); // writes the file with its header
                    }
                    let _ = Command::new("notepad.exe").arg(memory::path()).spawn();
                }
                Event::Menu(Cmd::Log) => {
                    let _ = Command::new("notepad.exe")
                        .arg(config::home().join("ouro.log"))
                        .spawn();
                }
                Event::Menu(Cmd::Quit) => {
                    if let Some(e) = &self.ears {
                        e.set(ears::Mode::Off);
                    }
                    log::line("arrêt d'Ouro");
                    let _ = self.ui.send_event(Ui::Quit);
                    std::thread::sleep(Duration::from_millis(200));
                    std::process::exit(0);
                }
                _ => {}
            }
        }
    }

    fn wake(&mut self) {
        log::line("réveil");
        self.cfg = config::load();
        // Groq's key is needed to hear; the brain's key to think.
        let mut missing = None;
        if self.cfg.whisper().key.trim().is_empty() {
            missing = Some("groq".to_string());
        } else if let Some((name, p)) = self.cfg.provider() {
            let local = p.base_url.contains("localhost") || p.base_url.contains("127.0.0.1");
            if p.api_key.trim().is_empty() && !local {
                missing = Some(name.clone());
            }
        }
        if let Some(name) = missing {
            self.show(Look::Problem, &format!("clé d'API {name} manquante"));
            self.say(&format!(
                "Il me manque la clé d'API {name}. Je vous ouvre ma configuration : \
                     collez-y la clé, enregistrez, puis dites : Ouro, lève-toi."
            ));
            let _ = Command::new("notepad.exe").arg(config::path()).spawn();
            self.idle_look();
            return;
        }
        self.awake = true;
        self.last_ear_problem = None;
        self.listen();
        let hour = chrono::Timelike::hour(&chrono::Local::now());
        let greeting = if (5..18).contains(&hour) {
            "Bonjour"
        } else {
            "Bonsoir"
        };
        let a = self.cfg.address();
        let hello = [
            format!("Oui{a} ?"),
            format!("Je suis là{a}."),
            format!("{greeting}{a}. Je vous écoute."),
            format!("Me voilà{a}."),
            format!("Je suis debout{a}."),
        ];
        self.say(&hello[rand::random::<usize>() % hello.len()]);
    }

    fn sleep(&mut self) {
        log::line("veille");
        self.pending = None;
        self.armed = None;
        let a = self.cfg.address();
        let bye = [
            format!("Je vous laisse{a}. À plus tard."),
            format!("D'accord, je me repose{a}."),
            format!("À tout à l'heure{a}."),
        ];
        // Asleep from now on: after this, only the wake phrase is heard.
        self.awake = false;
        self.say(&bye[rand::random::<usize>() % bye.len()]);
        self.listen(); // also when silent, where `say` leaves the ears alone
        self.history.clear();
        self.idle_look();
    }

    fn handle(&mut self, heard: &str) {
        let text = words::strip_name(heard);
        let named = text != heard.trim();
        if words::is_noise(&text) {
            return;
        }
        if self.silent && words::is_silence_off(&text) {
            return self.set_silent(false);
        }
        if words::is_silence_on(&text) {
            return self.set_silent(true);
        }
        // Slideshow driving works by voice too, with or without the name.
        if let Some(to) = words::slide_command(&text) {
            if slides::running() {
                return self.slide(to);
            }
        }
        // Silent (a defence, a meeting): only what starts with "Ouro" counts,
        // so what you say to the room never turns into an action.
        if self.silent && !named && self.pending.is_none() {
            return;
        }
        // An answer to "Je le fais ?"
        if let Some(mut p) = self.pending.take() {
            if p.since.elapsed() < Duration::from_secs(60) {
                if words::is_yes(&text) {
                    for a in p.actions {
                        self.execute(a);
                    }
                    return;
                }
                if words::is_no(&text) {
                    self.say("Très bien, je ne fais rien.");
                    return;
                }
                if p.asked < 1 {
                    p.asked += 1;
                    self.pending = Some(p);
                    self.say("Oui ou non ?");
                    return;
                }
            }
            // Otherwise the question lapses and this is a new request.
        }
        if words::is_hush(&text) {
            return;
        }
        if words::is_sleep(&text) {
            return self.sleep();
        }
        let names: Vec<String> = self.cfg.providers.keys().cloned().collect();
        if let Some(b) = words::brain_switch(&text, &names) {
            return self.set_brain(&b);
        }
        if let Some(v) = words::voice_switch(&text, &voice_heard_names()) {
            return self.set_voice(&v);
        }
        self.think(&text);
    }

    fn set_silent(&mut self, on: bool) {
        if on {
            self.say(
                "Entendu, je me tais ; dites « Ouro » avant de me demander quelque chose.",
            );
            self.silent = true;
            log::line("mode silencieux");
            self.show(
                Look::Listening,
                "mode silencieux (dites « Ouro, tu peux reparler »)",
            );
        } else {
            self.silent = false;
            log::line("fin du mode silencieux");
            self.say("Me revoilà. Je peux de nouveau parler.");
        }
    }

    fn slide(&mut self, to: &str) {
        log::line(&format!("diaporama : {to}"));
        slides::go(to);
        if to == "end" {
            self.gestures.stop();
        }
    }

    /// Switch voice by its short name ("siwis", "tom", "paul"), or to the next
    /// one when `name` is empty — handy to compare them.
    fn set_voice(&mut self, name: &str) {
        let piper = voice::piper_voices();
        let current = match self.cfg.voice_engine.as_str() {
            "pocket" => "estelle".into(),
            "edge" => self.cfg.edge_voice.to_lowercase(),
            "piper" => voice::short_name(&self.cfg.piper_voice),
            _ => "paul".into(),
        };
        let all = voice_names();
        let mut want = if name.is_empty() {
            let i = all.iter().position(|n| *n == current).map_or(0, |i| i + 1);
            all[i % all.len()].clone()
        } else {
            words::fold(name)
        };
        want = match want.as_str() {
            "viviane" | "vivianne" => "vivienne".into(),
            "remi" => "remy".into(),
            "estel" => "estelle".into(),
            _ => want,
        };
        if want == "estelle" && voice::pocket_available() {
            self.cfg.voice_engine = "pocket".into();
        } else if voice::edge_voice(&want).is_some() && voice::edge_available() {
            self.cfg.voice_engine = "edge".into();
            self.cfg.edge_voice = want.clone();
        } else if let Some(full) = piper.iter().find(|p| voice::short_name(p) == want) {
            self.cfg.voice_engine = "piper".into();
            self.cfg.piper_voice = full.clone();
        } else {
            self.cfg.voice_engine = "windows".into();
            want = "paul".into();
        }
        let _ = config::save(&self.cfg);
        self.voice = voice::Voice::new(&self.cfg).ok();
        let shown = match want.as_str() {
            "remy" => "Rémy".to_string(),
            w => {
                let mut c = w.chars();
                c.next()
                    .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                    .unwrap_or_default()
            }
        };
        self.say(&format!(
            "Voici la voix {shown}. Elle vous convient ?"
        ));
    }

    fn set_brain(&mut self, name: &str) {
        let name = name.to_lowercase();
        if !self.cfg.providers.contains_key(&name) {
            return self.say(&format!("Je ne connais pas d'IA nommée {name}."));
        }
        self.cfg.brain = name.clone();
        let _ = config::save(&self.cfg);
        self.say(&format!("C'est noté, j'utilise maintenant {name}."));
    }

    fn think(&mut self, text: &str) {
        self.show(Look::Thinking, "réfléchit");
        let cfg = self.cfg.clone();
        let projects: Vec<String> = projects::list(&cfg.project_dirs)
            .iter()
            .map(|p| projects::name(p))
            .collect();
        let history: Vec<Turn> = self
            .history
            .iter()
            .map(|t| Turn {
                user: t.user.clone(),
                ouro: t.ouro.clone(),
            })
            .collect();
        let asked = text.to_string();
        let (done_tx, done_rx) = channel();
        std::thread::spawn(move || {
            let _ = done_tx.send(brain::ask(&cfg, &projects, &history, &asked));
        });
        let result = match done_rx.recv_timeout(Duration::from_millis(3500)) {
            Ok(r) => r,
            Err(_) => {
                self.say("Un instant.");
                self.show(Look::Thinking, "réfléchit");
                done_rx
                    .recv()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("le cerveau s'est arrêté")))
            }
        };
        match result {
            Ok(reply) => {
                log::line(&format!("actions : {:?}", reply.actions));
                // What he did, not only what he said: the next request
                // ("mets plutôt X", "dedans") often builds on it.
                let ouro = if reply.actions.is_empty() {
                    reply.say.clone()
                } else {
                    format!("{}  [actions faites : {:?}]", reply.say, reply.actions)
                };
                self.history.push(Turn {
                    user: text.to_string(),
                    ouro,
                });
                while self.history.len() > self.cfg.history {
                    self.history.remove(0);
                }
                self.say(&reply.say);
                let (sensitive, now): (Vec<Action>, Vec<Action>) = reply
                    .actions
                    .into_iter()
                    .partition(|a| self.confirm_text(a).is_some());
                for a in now {
                    self.execute(a);
                }
                if !self.found.is_empty() {
                    self.tell_found(text);
                }
                if !sensitive.is_empty() {
                    let what: Vec<String> = sensitive
                        .iter()
                        .filter_map(|a| self.confirm_text(a))
                        .collect();
                    self.pending = Some(Pending {
                        actions: sensitive,
                        since: Instant::now(),
                        asked: 0,
                    });
                    self.say(&format!(
                        "Je dois {}. Je le fais ?",
                        what.join(", puis ")
                    ));
                }
            }
            Err(e) => {
                log::line(&format!("erreur : {e:#}"));
                match e.downcast_ref::<Spoken>() {
                    Some(s) => {
                        let s = s.0.clone();
                        self.say(&s)
                    }
                    None => self.say(
                        "Désolé, quelque chose n'a pas marché. Le détail est dans le journal.",
                    ),
                }
            }
        }
        self.idle_look();
    }

    /// Have the AI put what the actions found (weather, mails, agenda) into
    /// a few spoken sentences.
    fn tell_found(&mut self, asked: &str) {
        let found = std::mem::take(&mut self.found).join(
            "
",
        );
        log::line(&format!("résultats : {found}"));
        self.show(Look::Thinking, "réfléchit");
        let projects: Vec<String> = Vec::new();
        let prompt = format!(
            "[Résultats obtenus par Ouro pour la demande « {asked} »]
{found}
             Réponds maintenant à l'utilisateur à partir de ces résultats : une à              quatre phrases parlées, naturelles, l'essentiel d'abord (pas de liste,              pas d'adresse mail complète). \"actions\": []."
        );
        match brain::ask(&self.cfg, &projects, &self.history, &prompt) {
            Ok(r) => {
                if let Some(last) = self.history.last_mut() {
                    last.ouro.push_str(&format!(" Puis : {}", r.say));
                }
                self.say(&r.say)
            }
            Err(e) => {
                log::line(&format!("résumé : {e:#}"));
                self.say("Je n'arrive pas à vous résumer cela pour le moment.")
            }
        }
    }

    /// Find what "lance / ouvre <name>" means, searching wider and wider:
    /// Start-menu apps, projects, then everything on the disks (shortcuts,
    /// programs, folders, files) — re-reading both if nothing matches.
    fn locate(&self, name: &str) -> Located {
        let app = apps::find_scored(name);
        if let Some((s, f)) = &app {
            if *s >= 90 {
                return Located::App(f.clone());
            }
        }
        // "Ouvre YouTube" is the website, not a folder that happens to be named so.
        if let Some(url) = apps::site(name) {
            return Located::App(apps::Found::Command(url.to_string()));
        }
        if let Some((s, f)) = &app {
            if *s >= 70 {
                return Located::App(f.clone());
            }
        }
        if let Some(p) = projects::find(&self.cfg.project_dirs, name) {
            return Located::Project(p);
        }
        if let Some((s, f)) = app {
            if s >= 40 {
                return Located::App(f);
            }
        }
        // On the disks, only what one launches by name: a shortcut or program,
        // or something whose name is exactly the one said — never a source
        // folder deep inside a project.
        match files::search_launchable(name) {
            files::Search::Found(v) => return Located::Path(v[0].clone()),
            files::Search::NotReady => return Located::NotReady,
            files::Search::None => {}
        }
        apps::refresh();
        match apps::find(name) {
            Some(f) => Located::App(f),
            None => Located::Nothing,
        }
    }

    /// What to ask before doing a sensitive action; None if it needs no "oui".
    fn confirm_text(&self, a: &Action) -> Option<String> {
        match a {
            Action::OpenApp { name } => match self.locate(name) {
                // A program found somewhere on the disks runs code: ask first.
                Located::Path(p) if files::is_program(&p) => Some(format!(
                    "lancer le programme {} trouvé dans {}",
                    files::spoken_name(&p),
                    p.parent()
                        .map(|d| d.display().to_string())
                        .unwrap_or_default()
                )),
                _ => None,
            },
            Action::RunProject { name } => {
                let p = projects::find(&self.cfg.project_dirs, name);
                let n = p
                    .as_deref()
                    .map(projects::name)
                    .unwrap_or_else(|| name.clone());
                match p.as_deref().and_then(projects::run_command) {
                    Some(cmd) => Some(format!("lancer le projet {n} avec {cmd}")),
                    None => Some(format!("lancer le projet {n}")),
                }
            }
            Action::RunCommand { description, .. } => Some(if description.trim().is_empty() {
                "exécuter une commande sur votre PC".into()
            } else {
                description.trim().trim_end_matches('.').to_lowercase()
            }),
            Action::Lock => Some("verrouiller l'ordinateur".into()),
            Action::Shutdown => Some("éteindre l'ordinateur".into()),
            Action::Restart => Some("redémarrer l'ordinateur".into()),
            _ => None,
        }
    }

    fn execute(&mut self, a: Action) {
        log::line(&format!("exécute : {a:?}"));
        let note: Option<String> = match a {
            Action::OpenApp { name } => match self.locate(&name) {
                Located::App(apps::Found::Command(c)) if c.starts_with("http") => open_url(&c),
                Located::App(f) => apps::open(&f)
                    .err()
                    .map(|e| format!("{name} ne s'ouvre pas : {e}")),
                Located::Project(p) => projects::open_folder(&p).err().map(|e| e.to_string()),
                Located::Path(p) => match apps::open_target(&p.to_string_lossy()) {
                    Ok(()) => {
                        log::line(&format!("trouvé sur le disque : {}", p.display()));
                        None
                    }
                    Err(e) => Some(format!("{name} ne s'ouvre pas : {e}")),
                },
                Located::NotReady => Some(NOT_READY.into()),
                Located::Nothing => Some(format!(
                    "J'ai cherché partout : rien ne s'appelle {name} sur ce PC."
                )),
            },
            Action::OpenUrl { url } => {
                if url.starts_with("http://") || url.starts_with("https://") {
                    open_url(&url)
                } else {
                    Some("Cette adresse ne me paraît pas valide.".into())
                }
            }
            Action::SearchWeb { query } => open_url(&format!(
                "https://www.google.com/search?q={}",
                url_encode(&query)
            )),
            Action::OpenFile { query } => match files::search(&query, files::Kind::Any) {
                files::Search::NotReady => Some(NOT_READY.into()),
                files::Search::None => Some(format!(
                    "Je ne trouve aucun fichier qui corresponde à {query}."
                )),
                files::Search::Found(v) => match apps::open_target(&v[0].to_string_lossy()) {
                    Ok(()) => Some(format!("J'ai ouvert {}.", files::spoken_name(&v[0]))),
                    Err(e) => Some(e.to_string()),
                },
            },
            Action::Slideshow { query, on_snap } => {
                match files::search(&query, files::Kind::Slides) {
                    files::Search::NotReady => Some(NOT_READY.into()),
                    files::Search::None => Some(format!(
                        "Je ne trouve aucune présentation qui corresponde à {query}."
                    )),
                    files::Search::Found(v) => {
                        let p = v[0].clone();
                        let n = files::spoken_name(&p);
                        if on_snap {
                            self.armed = Some(p);
                            Some(format!(
                                "{n} est prêt. Claquez des doigts quand vous voulez."
                            ))
                        } else {
                            match files::slideshow(&p) {
                                Ok(()) => {
                                    self.gestures.start();
                                    Some(format!("Je lance {n}."))
                                }
                                Err(e) => {
                                    Some(format!("Je n'arrive pas à lancer le diaporama. {e}"))
                                }
                            }
                        }
                    }
                }
            }
            Action::OpenProject { name, editor } => {
                match projects::find(&self.cfg.project_dirs, &name) {
                    Some(p) => {
                        let r = if editor {
                            projects::open_in_editor(&p)
                        } else {
                            projects::open_folder(&p)
                        };
                        r.err().map(|e| e.to_string())
                    }
                    None => Some(format!("Je ne trouve pas de projet nommé {name}.")),
                }
            }
            Action::RunProject { name } => match projects::find(&self.cfg.project_dirs, &name) {
                Some(p) => match projects::run_command(&p) {
                    Some(cmd) => match projects::run(&p, &cmd) {
                        Ok(()) => Some(format!("{} est lancé.", projects::name(&p))),
                        Err(e) => Some(e.to_string()),
                    },
                    None => {
                        let _ = projects::open_folder(&p);
                        Some(format!(
                            "Je ne sais pas comment lancer {}, je vous ouvre son dossier.",
                            projects::name(&p)
                        ))
                    }
                },
                None => Some(format!("Je ne trouve pas de projet nommé {name}.")),
            },
            Action::RunCommand { command, .. } => Command::new("cmd")
                .args([
                    "/C",
                    "start",
                    "Ouro",
                    "powershell",
                    "-NoExit",
                    "-Command",
                    &command,
                ])
                .creation_flags_hidden()
                .spawn()
                .err()
                .map(|e| e.to_string()),
            Action::Lock => Command::new("rundll32.exe")
                .args(["user32.dll,LockWorkStation"])
                .spawn()
                .err()
                .map(|e| e.to_string()),
            Action::Shutdown => shutdown("/s"),
            Action::Restart => shutdown("/r"),
            Action::Sleep => {
                self.sleep();
                None
            }
            Action::SetBrain { name } => {
                self.set_brain(&name);
                None
            }
            Action::Silence { on } => {
                self.set_silent(on);
                None
            }
            Action::Slide { to } => {
                self.slide(&to);
                None
            }
            Action::Remember { fact } => {
                memory::remember(&fact);
                None
            }
            Action::Forget { about, all } => {
                if all {
                    memory::forget_all();
                    None
                } else if memory::forget(&about) == 0 {
                    Some("Je n'avais rien retenu là-dessus.".into())
                } else {
                    None
                }
            }
            Action::PlayYoutube { query } => match youtube::first_video(&query) {
                Ok(url) => {
                    log::line(&format!("youtube : {query} → {url}"));
                    open_url(&url)
                }
                Err(e) => {
                    log::line(&format!("youtube : {e} — liste des résultats"));
                    open_url(&format!(
                        "https://www.youtube.com/results?search_query={}",
                        url_encode(&query)
                    ))
                }
            },
            Action::Weather { city, day } => {
                let city = if city.trim().is_empty() {
                    self.cfg.city.clone()
                } else {
                    city
                };
                self.found
                    .push(match weather::report(&self.cfg, &city, day.min(1)) {
                        Ok(r) => r,
                        Err(e) => format!("Météo impossible : {e}"),
                    });
                None
            }
            Action::Mails { about, unread } => {
                self.show(Look::Thinking, "lit vos mails");
                self.found
                    .push(match mail::mails(&self.cfg, &about, unread) {
                        Ok(r) => r,
                        Err(e) => format!("Mails impossibles à lire : {e:#}"),
                    });
                None
            }
            Action::Agenda { day, days } => {
                self.found
                    .push(match mail::agenda(&self.cfg, day, days.max(1).min(31)) {
                        Ok(r) => r,
                        Err(e) => format!("Agenda impossible à lire : {e:#}"),
                    });
                None
            }
            Action::Unknown => None,
        };
        if let Some(n) = note {
            self.say(&n);
        }
    }
}

const NOT_READY: &str = "Je parcours encore vos disques, redemandez-moi dans une minute.";

fn shutdown(flag: &str) -> Option<String> {
    Command::new("shutdown")
        .args([flag, "/t", "30"])
        .creation_flags_hidden()
        .spawn()
        .err()
        .map(|e| e.to_string())
        .or_else(|| Some("C'est fait dans trente secondes.".into()))
}

fn url_encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn single_instance() -> bool {
    use windows::core::w;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;
    unsafe {
        let h = CreateMutexW(None, true, w!("Local\\OuroAssistant"));
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        std::mem::forget(h);
        !exists
    }
}

/// `ouro --check`: what works on this PC and what is missing.
fn check() {
    let cfg = config::load();
    println!("Configuration : {}", config::path().display());
    match voice::Voice::new(&cfg) {
        Ok(v) => println!("[ok] voix : {}", v.name()),
        Err(e) => println!("[!!] voix : {e}"),
    }
    let w = cfg.whisper();
    if w.key.trim().is_empty() {
        println!(
            "[!!] écoute : Whisper ({}) via Groq — clé d'API Groq manquante",
            w.model
        );
    } else {
        println!(
            "[ok] écoute : Whisper ({}) via Groq, clé renseignée",
            w.model
        );
    }
    {
        use cpal::traits::{DeviceTrait, HostTrait};
        match cpal::default_host().default_input_device() {
            Some(d) => println!(
                "[ok] micro : {}",
                d.description().map(|x| x.to_string()).unwrap_or_default()
            ),
            None => println!("[!!] aucun micro"),
        }
    }
    match cfg.provider() {
        Some((n, p)) => println!(
            "[{}] cerveau : {n}, modèle {} ({})",
            if p.api_key.is_empty() { "!!" } else { "ok" },
            p.model,
            if p.api_key.is_empty() {
                "clé d'API manquante"
            } else {
                "clé renseignée"
            }
        ),
        None => println!("[!!] cerveau : {} inconnu dans la configuration", cfg.brain),
    }
    println!(
        "[ok] {} applications au menu Démarrer",
        apps::catalogue().len()
    );
    println!(
        "[ok] {} projets dans {:?}",
        projects::list(&cfg.project_dirs).len(),
        cfg.project_dirs
    );
    let t = Instant::now();
    files::start_indexing();
    loop {
        if !matches!(
            files::search("x", files::Kind::Any),
            files::Search::NotReady
        ) {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    println!(
        "[ok] index des documents prêt en {} s",
        t.elapsed().as_secs()
    );
}

fn install_dir() -> PathBuf {
    config::home().join("bin")
}

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

fn shortcut(folder: &str, target: Option<&std::path::Path>) {
    let ps = match target {
        Some(t) => format!(
            "$s=(New-Object -ComObject WScript.Shell).CreateShortcut([Environment]::GetFolderPath('{folder}')+'\\Ouro.lnk'); \
             $s.TargetPath='{}'; $s.WorkingDirectory='{}'; $s.Description='Ouro, assistant vocal'; $s.Save()",
            t.display(),
            t.parent().map(|p| p.display().to_string()).unwrap_or_default()
        ),
        None => format!(
            "Remove-Item ([Environment]::GetFolderPath('{folder}')+'\\Ouro.lnk') -ErrorAction SilentlyContinue"
        ),
    };
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-Command", &ps])
        .creation_flags_hidden()
        .status();
}

fn stop_other_copies() {
    let _ = Command::new("taskkill")
        .args([
            "/F",
            "/IM",
            "ouro.exe",
            "/FI",
            &format!("PID ne {}", std::process::id()),
        ])
        .creation_flags_hidden()
        .output();
    std::thread::sleep(Duration::from_millis(800));
}

/// What earlier versions installed: a Run key and %LOCALAPPDATA%\Programs\Ouro.
fn remove_old_install() {
    let _ = Command::new("reg")
        .args(["delete", RUN_KEY, "/v", "Ouro", "/f"])
        .creation_flags_hidden()
        .output();
    if let Some(l) = std::env::var_os("LOCALAPPDATA") {
        let _ = std::fs::remove_dir_all(PathBuf::from(l).join("Programs").join("Ouro"));
    }
}

/// Copy Ouro to %USERPROFILE%\.ouro\bin, start it with Windows (Startup
/// folder), add it to the Start menu, and launch it.
fn install() {
    let me = std::env::current_exe().expect("chemin d'Ouro");
    let dir = install_dir();
    let target = dir.join("ouro.exe");
    let _ = std::fs::create_dir_all(&dir);
    stop_other_copies();
    remove_old_install();
    if me != target {
        if let Err(e) = std::fs::copy(&me, &target) {
            eprintln!("copie impossible vers {} : {e}", target.display());
            std::process::exit(1);
        }
    }
    shortcut("Startup", Some(&target));
    shortcut("Programs", Some(&target));
    let _ = Command::new(&target).spawn();
    println!("Ouro installé dans {}", target.display());
    println!("Démarrage avec Windows : raccourci dans le dossier Démarrage");
    println!("Configuration : {}", config::path().display());
}

fn uninstall() {
    shortcut("Startup", None);
    shortcut("Programs", None);
    remove_old_install();
    stop_other_copies();
    println!(
        "Ouro ne démarre plus avec Windows. Le programme et vos réglages restent dans {}",
        config::home().display()
    );
}

#[cfg(test)]
mod tests {
    #[test]
    fn search_urls_are_encoded() {
        assert_eq!(super::url_encode("météo Paris"), "m%C3%A9t%C3%A9o+Paris");
    }
}
