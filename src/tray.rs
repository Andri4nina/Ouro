//! The coloured dot next to the clock, with Ouro's menu.

use crate::Event;
use std::sync::mpsc::Sender;
use tao::event::{Event as TaoEvent, StartCause};
use tao::event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Look {
    Dormant,
    Listening,
    Thinking,
    Speaking,
    Problem,
}

impl Look {
    fn color(self) -> [u8; 3] {
        match self {
            Look::Dormant => [120, 120, 130],
            Look::Listening => [40, 200, 90],
            Look::Thinking => [150, 80, 230],
            Look::Speaking => [40, 140, 240],
            Look::Problem => [235, 70, 50],
        }
    }
}

pub enum Ui {
    Show(Look, String),
    Quit,
}

#[derive(Debug, Clone, Copy)]
pub enum Cmd {
    Wake,
    Sleep,
    Config,
    Memory,
    Log,
    Quit,
}

fn icon(look: Look) -> Icon {
    let n = 32u32;
    let [r, g, b] = look.color();
    let mut px = Vec::with_capacity((n * n * 4) as usize);
    let c = (n as f32 - 1.0) / 2.0;
    for y in 0..n {
        for x in 0..n {
            let d = ((x as f32 - c).powi(2) + (y as f32 - c).powi(2)).sqrt();
            // A ring (the "O" of Ouro) around a solid dot, anti-aliased.
            let ring = (1.5 - (d - 13.5).abs()).clamp(0.0, 1.0);
            let dot = (8.5 - d).clamp(0.0, 1.0);
            let a = ring.max(dot);
            px.extend([r, g, b, (a * 255.0) as u8]);
        }
    }
    Icon::from_rgba(px, n, n).expect("icône")
}

/// Run the tray on the main thread until Quit. `ready` receives the proxy the
/// rest of Ouro uses to change the dot.
pub fn run(tx: Sender<Event>, ready: impl FnOnce(EventLoopProxy<Ui>) + 'static) -> ! {
    let event_loop = EventLoopBuilder::<Ui>::with_user_event().build();
    let proxy = event_loop.create_proxy();

    let wake = MenuItem::new("Réveiller Ouro", true, None);
    let sleep = MenuItem::new("Mettre en veille", true, None);
    let config = MenuItem::new("Configuration (IA, clés, voix)…", true, None);
    let memory = MenuItem::new("Mémoire d'Ouro…", true, None);
    let log = MenuItem::new("Journal", true, None);
    let quit = MenuItem::new("Quitter Ouro", true, None);
    let menu = Menu::new();
    let _ = menu.append_items(&[
        &wake,
        &sleep,
        &PredefinedMenuItem::separator(),
        &config,
        &memory,
        &log,
        &PredefinedMenuItem::separator(),
        &quit,
    ]);
    let ids = [
        (wake.id().clone(), Cmd::Wake),
        (sleep.id().clone(), Cmd::Sleep),
        (config.id().clone(), Cmd::Config),
        (memory.id().clone(), Cmd::Memory),
        (log.id().clone(), Cmd::Log),
        (quit.id().clone(), Cmd::Quit),
    ];
    let menu_tx = tx.clone();
    MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |e: MenuEvent| {
        if let Some((_, c)) = ids.iter().find(|(id, _)| id == e.id()) {
            let _ = menu_tx.send(Event::Menu(*c));
        }
    })));

    let mut ready = Some(ready);
    let mut tray = None;
    event_loop.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        match event {
            TaoEvent::NewEvents(StartCause::Init) => {
                tray = TrayIconBuilder::new()
                    .with_menu(Box::new(menu.clone()))
                    .with_tooltip("Ouro — en veille")
                    .with_icon(icon(Look::Dormant))
                    .build()
                    .ok();
                if let Some(f) = ready.take() {
                    f(proxy.clone());
                }
            }
            TaoEvent::UserEvent(Ui::Show(look, tip)) => {
                if let Some(t) = &tray {
                    let _ = t.set_icon(Some(icon(look)));
                    let _ = t.set_tooltip(Some(format!("Ouro — {tip}")));
                }
            }
            TaoEvent::UserEvent(Ui::Quit) => {
                tray.take();
                *flow = ControlFlow::Exit;
            }
            _ => {}
        }
    })
}
