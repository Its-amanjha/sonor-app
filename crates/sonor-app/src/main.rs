#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod autostart;
mod backend;
mod bar;
mod chime;
mod icons;
mod parts;
mod screens;
mod theme;
mod wave;

use std::sync::Arc;

use rune::{App, AppHandle, AppSpec, ColorScheme, CpuFirst, Titlebar, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, WindowOptions};
use sonor_core::HistoryItem;

use app::{Phase, Sonor, Tab};
use autostart::Autostart;
use backend::{Backend, Store, Ui};
use bar::{Bar, BarView};

const APP_ID: &str = "com.sonor.app";

fn spec() -> AppSpec<Sonor> {
    AppSpec {
        scenes: &[
            ("home", sample),
            ("long", |s| {
                sample(s);
                let long = "So the plan is to finish the window first, then the floating bar, and after that the settings. ".repeat(12);
                s.history.set(vec![said(&long, 1, "WINWORD.EXE"), said("Thanks, I will check it tonight.", 3, "olk.exe")]);
            }),
            ("empty", |_| {}),
            ("app", |s| {
                sample(s);
                s.history.show(screens::history::Filter::Program("Slack".into()));
            }),
            ("search-nothing", |s| {
                sample(s);
                s.history.query = rune::TextEdit::new("zebra");
            }),
            ("listening", |s| {
                sample(s);
                listen(s);
            }),
            ("writing", |s| {
                sample(s);
                s.phase = Phase::Writing;
            }),
            ("problem", |s| {
                sample(s);
                s.sample_notice("No microphone found. Plug one in and try again.");
            }),
            ("words", |s| {
                sample(s);
                s.tab = Tab::Words;
                s.words.sample_spelling();
            }),
            ("words-empty", |s| s.tab = Tab::Words),
            ("words-shortcuts", |s| {
                sample(s);
                s.tab = Tab::Words;
                s.words.sample_shortcuts(true);
            }),
            ("notes", sample_note),
            ("notes-empty", |s| s.tab = Tab::Notes),
            ("notes-listening", |s| {
                sample_note(s);
                listen(s);
            }),
            ("notes-clear", |s| {
                sample_note(s);
                s.notes.ask_clear();
            }),
            ("settings", |s| {
                sample(s);
                s.tab = Tab::Settings;
            }),
            ("settings-microphone", |s| {
                sample(s);
                s.tab = Tab::Settings;
                s.settings.show_microphones(vec!["Microphone Array (Realtek Audio)".into(), "Headset (WH-1000XM4)".into()]);
            }),
            ("settings-delete", |s| {
                sample(s);
                s.tab = Tab::Settings;
                s.settings.ask_delete();
            }),
        ],
        fonts: &[include_bytes!("../fonts/Geist.ttf")],
        families: ("Geist", "ui-monospace"),
        poll: Some(app::poll),
        on_key: Some(app::on_key),
        ..AppSpec::new("Sonor", theme::WINDOW, || Sonor::new(None), app::view)
    }
}

/// Made-up dictations for pictures and layout checks.
fn sample(s: &mut Sonor) {
    s.week = [120, 210, 95, 260, 180, 305, 114];
    s.history.set(vec![
            said("Please send the document to my number before 7:30.", 1, "Notepad"),
            said("Open the settings file and change the hotkey to F8.", 25, "VS Code"),
            said("The meeting moved to Thursday at 11, so we have two more days for the slides.", 43, "Slack"),
            said("Thanks, I will check it tonight and reply tomorrow.", 77, "Outlook"),
            said("Fix the paste bug first, then look at the slow clips.", 1500, "VS Code"),
            said("Book a table for four on Saturday evening.", 1535, "Chrome"),
            said("Can you share the notes from the design call?", 4400, "Slack"),
    ]);
}

fn sample_note(s: &mut Sonor) {
    sample(s);
    s.tab = Tab::Notes;
    s.notes.preload(
        "Things to say in the call\n\nThe new speech model is faster and makes fewer mistakes.\nAsk who can test it with a different microphone.",
    );
}

fn listen(s: &mut Sonor) {
    s.phase = Phase::Listening;
    (0..56).for_each(|i| s.wave.push((i as f32 * 0.9).sin().abs() * (i as f32 * 0.23).sin().abs()));
}

fn said(text: &str, minutes_ago: u64, app: &str) -> HistoryItem {
    HistoryItem {
        ts_unix: backend::unix_now() - minutes_ago * 60,
        text: text.into(),
        app: Some(app.into()),
        words: sonor_core::stats::count_words(text),
    }
}

/// Rune's own picture and inspection commands must not start the microphone.
fn is_headless() -> bool {
    std::env::args().skip(1).any(|arg| arg.starts_with("--"))
}

fn main() {
    if is_headless() {
        rune::run(spec());
        return;
    }
    if !rune::single_instance(APP_ID) {
        return;
    }
    let store = match Store::load() {
        Ok(store) => Arc::new(store),
        Err(error) => {
            eprintln!("[sonor] could not open the data folder: {error:#}");
            return;
        }
    };

    let state = store.clone();
    let mut app = App::new(spec())
        .init(move || {
            let mut sonor = Sonor::new(Some(state));
            sonor.settings.use_autostart(Autostart::new());
            sonor
        })
        // Rune would look for its own options here.
        .args([])
        .titlebar(Titlebar::new(theme::HEADER).controls(false))
        .window_options(WindowOptions::default().resizable(false))
        .centered()
        // A solid window drawn without the graphics chip: its driver alone needs over 100 MB.
        .cpu_first(CpuFirst::Only)
        .color_scheme(ColorScheme::Dark)
        .keep_running();
    if std::env::args().any(|arg| arg == autostart::IN_BACKGROUND) {
        app = app.windowless();
    }

    let handle = app.handle();
    let opener = handle.clone();
    let bar = Bar::start(move || opener.open())
        .inspect_err(|error| eprintln!("[sonor] no floating bar: {error:#}"))
        .ok();
    // Dictation doesn't wait for the window, which may never open.
    let screen = Screen { app: handle.clone(), bar, store: store.clone() };
    let backend = Backend::start(store, screen.clone())
        .inspect_err(|error| {
            eprintln!("[sonor] could not start dictation: {error:#}");
            screen.failed("Couldn't start dictation. Close Sonor and open it again.".into());
        })
        .ok();
    let controls = backend.as_ref().map(Backend::controls);
    let window = handle.clone();
    handle.update(move |s, _| {
        s.controls = controls;
        s.handle = Some(window);
    });
    let tray = tray(&handle);
    app.run();
    // Removes the tray icon and releases the keyboard hook.
    drop((tray, backend));
}

/// Passes engine news to the window and the floating bar.
#[derive(Clone)]
struct Screen {
    app: AppHandle<Sonor>,
    /// `None` if Windows refused to make it. Dictation works without it.
    bar: Option<Bar>,
    store: Arc<Store>,
}

impl Screen {
    fn show(&self, view: BarView) {
        if let Some(bar) = &self.bar {
            bar.show(view);
        }
    }

    fn phase(&self, phase: Phase) {
        self.app.update(move |s, _| s.phase = phase);
    }
}

impl Ui for Screen {
    fn chime(&self) {
        chime::play();
    }

    fn listening(&self) {
        self.app.update(|s, _| {
            s.wave.reset();
            s.phase = Phase::Listening;
        });
        self.show(BarView::Listening);
    }

    fn level(&self, level: f32) {
        if let Some(bar) = &self.bar {
            bar.level(level);
        }
        self.app.update_if(move |s, _| {
            s.wave.push(level);
            false
        });
    }

    fn writing(&self) {
        self.phase(Phase::Writing);
        self.show(BarView::Writing);
    }

    fn idle(&self) {
        self.phase(Phase::Idle);
        if let Some(bar) = &self.bar {
            bar.rest();
        }
    }

    fn completed(&self, words: u32, text: String, app: Option<String>) {
        let (items, week) = (self.store.history(), self.store.words_by_day());
        // Sonor's own window gets no paste, so the open page takes the text itself.
        let here = app.is_some_and(|app| icons::app_name(&app) == "Sonor");
        self.app.update(move |s, tx| {
            s.history.set(items);
            s.week = week;
            if here && s.tab == Tab::Notes {
                screens::notes::dictated(s, &text);
                // The page showed the wave, so the text needs the keyboard back.
                tx.focus_when_shown("note", false);
            }
            s.phase = Phase::Idle;
        });
        if words > 0 {
            self.show(BarView::Done(words));
        }
    }

    fn failed(&self, message: String) {
        eprintln!("[sonor] {message}");
        let notice = message.clone();
        self.app.update(move |s, tx| {
            s.phase = Phase::Idle;
            s.show_notice(notice, tx);
        });
        self.show(BarView::Problem(message));
    }
}

fn tray(handle: &AppHandle<Sonor>) -> Option<Tray> {
    let app = handle.clone();
    let spec = TraySpec::new(APP_ID, "Sonor", tray_icon()).tooltip("Sonor: hold Ctrl + Alt and talk").menu(vec![
        TrayItem::action("open", "Open Sonor"),
        TrayItem::Separator,
        TrayItem::action("quit", "Quit"),
    ]);
    let tray = Tray::new(spec, move |event| match event {
        TrayEvent::Activate { .. } => app.open(),
        TrayEvent::Menu(id) if id == "open" => app.open(),
        TrayEvent::Menu(id) if id == "quit" => app.quit(),
        _ => {}
    });
    tray.inspect_err(|error| eprintln!("[sonor] no tray icon: {error}")).ok()
}

/// Four white sound bars on a dark rounded square.
fn tray_icon() -> TrayIcon {
    const SIZE: i32 = 32;
    const RADIUS: i32 = 8;
    let mut pixels = Vec::with_capacity((SIZE * SIZE * 4) as usize);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let corner = |v: i32| (RADIUS - v).max(v - (SIZE - 1 - RADIUS)).max(0);
            let inside = corner(x).pow(2) + corner(y).pow(2) <= RADIUS * RADIUS;
            let bar = [(6, 5), (12, 10), (18, 7), (24, 3)]
                .iter()
                .any(|(left, half)| (*left..left + 3).contains(&x) && (y - 16).abs() <= *half);
            pixels.extend(match (inside, bar) {
                (_, true) => [255, 255, 255, 255],
                (true, false) => [20, 22, 28, 255],
                (false, false) => [0, 0, 0, 0],
            });
        }
    }
    TrayIcon::rgba(SIZE as u32, SIZE as u32, pixels)
}
