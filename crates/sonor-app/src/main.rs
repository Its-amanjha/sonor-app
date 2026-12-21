#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod backend;
mod bar;
mod icons;
mod parts;
mod screens;
mod theme;
mod wave;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use rune::{App, AppHandle, AppSpec, ColorScheme, OverlayHandle, Titlebar, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, WindowBackdrop, WindowOptions};
use sonor_core::HistoryItem;

use app::{Phase, Sonor, Tab};
use backend::{Backend, Store, Ui};
use bar::{Bar, BarView};
use wave::Wave;

const APP_ID: &str = "com.sonor.app";

fn spec() -> AppSpec<Sonor> {
    AppSpec {
        scenes: &[
            ("history", |s| sample(s)),
            ("long", |s| {
                sample(s);
                let long = "So the plan is to finish the window first, then the floating bar, and after that the settings. ".repeat(12);
                s.history.set(vec![said(&long, 1, "WINWORD.EXE"), said("Thanks, I will check it tonight.", 3, "olk.exe")]);
            }),
            ("empty", |_| {}),
            ("listening", |s| {
                sample(s);
                s.phase = Phase::Listening;
                (0..46).for_each(|i| s.wave.push((i as f32 * 0.9).sin().abs() * (i as f32 * 0.23).sin().abs()));
            }),
            ("writing", |s| {
                sample(s);
                s.phase = Phase::Writing;
            }),
            ("words", |s| s.tab = Tab::Words),
            ("notes", |s| {
                s.tab = Tab::Notes;
                s.notes.preload(
                    "Things to say in the call\n\nThe new speech model is faster and makes fewer mistakes.\nAsk who can test it with a different microphone.",
                );
            }),
            ("notes-empty", |s| s.tab = Tab::Notes),
            ("notes-listening", |s| {
                s.tab = Tab::Notes;
                s.notes.preload(
                    "Things to say in the call\n\nThe new speech model is faster and makes fewer mistakes.\nAsk who can test it with a different microphone.",
                );
                s.phase = Phase::Listening;
                (0..46).for_each(|i| s.wave.push((i as f32 * 0.9).sin().abs() * (i as f32 * 0.23).sin().abs()));
            }),
            ("notes-clear", |s| {
                s.tab = Tab::Notes;
                s.notes.preload(
                    "Things to say in the call\n\nThe new speech model is faster and makes fewer mistakes.\nAsk who can test it with a different microphone.",
                );
                s.notes.ask_clear();
            }),
            ("settings", |s| s.tab = Tab::Settings),
            ("settings-cleanup", |s| {
                s.tab = Tab::Settings;
                s.settings.open(screens::settings::Category::Cleanup);
            }),
            ("settings-week", |s| {
                s.tab = Tab::Settings;
                s.settings.open(screens::settings::Category::Week);
                s.settings.set_week([120, 210, 95, 260, 180, 305, 114]);
            }),
            ("settings-week-empty", |s| {
                s.tab = Tab::Settings;
                s.settings.open(screens::settings::Category::Week);
            }),
            ("settings-general", |s| {
                s.tab = Tab::Settings;
                s.settings.open(screens::settings::Category::General);
            }),
            ("settings-delete", |s| {
                s.tab = Tab::Settings;
                s.settings.open(screens::settings::Category::General);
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
        #[cfg(debug_assertions)]
        if std::env::var_os("SONOR_BAR").is_some() {
            return rune::run(bar::pictures());
        }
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
        .init(move || Sonor::new(Some(state)))
        .titlebar(Titlebar::new(theme::HEADER).controls(false))
        .window_options(WindowOptions::default().resizable(false).transparent(true))
        .centered()
        .window_backdrop(WindowBackdrop::Acrylic)
        .color_scheme(ColorScheme::Dark)
        .keep_running();
    let (bar, wave) = bar::install(&mut app);
    let handle = app.handle();
    let running: Arc<Mutex<Option<(Backend, Option<Tray>)>>> = Arc::default();
    let started = running.clone();

    app.on_ready(move |_| {
        // The window can be made again after it was closed. The engine starts once.
        let mut started = started.lock().unwrap_or_else(|error| error.into_inner());
        if started.is_some() {
            return;
        }
        bar.show();
        let screen = Screen { app: handle.clone(), bar: bar.clone(), wave: wave.clone(), store: store.clone(), version: Arc::default() };
        match Backend::start(store.clone(), screen.clone()) {
            Ok(backend) => {
                let controls = backend.controls();
                let window = handle.clone();
                handle.update(move |s, _| {
                    s.controls = Some(controls);
                    s.handle = Some(window);
                });
                *started = Some((backend, tray(&handle)));
            }
            Err(error) => {
                eprintln!("[sonor] could not start dictation: {error:#}");
                screen.failed("Couldn't start dictation. Close Sonor and open it again.".into());
            }
        }
    })
    .run();
    // Releases the keyboard hook and stops the cleanup worker.
    drop(running.lock().unwrap_or_else(|error| error.into_inner()).take());
}

/// Passes engine news to the window and the floating bar.
#[derive(Clone)]
struct Screen {
    app: AppHandle<Sonor>,
    bar: OverlayHandle<Bar>,
    wave: Wave,
    store: Arc<Store>,
    /// Counts bar changes, so an old timer can't hide a newer message.
    version: Arc<AtomicU64>,
}

impl Screen {
    fn show(&self, view: BarView) {
        let version = self.version.fetch_add(1, Ordering::SeqCst) + 1;
        if let Some(delay) = view.lasts() {
            let screen = self.clone();
            std::thread::spawn(move || {
                std::thread::sleep(delay);
                if screen.version.load(Ordering::SeqCst) == version {
                    screen.show(BarView::Ready);
                }
            });
        }
        self.bar.update(move |bar, _| bar.view = view);
    }

    fn phase(&self, phase: Phase) {
        self.app.update(move |s, _| s.phase = phase);
    }
}

impl Ui for Screen {
    fn listening(&self) {
        self.wave.reset();
        self.app.update(|s, _| {
            s.wave.reset();
            s.phase = Phase::Listening;
        });
        self.show(BarView::Listening);
    }

    fn level(&self, level: f32) {
        self.wave.push(level);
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
        // "Pasted" and problems leave on their own timer.
        let version = self.version.clone();
        self.bar.update_if(move |bar, _| {
            if bar.view.lasts().is_some() || bar.view == BarView::Ready {
                return false;
            }
            version.fetch_add(1, Ordering::SeqCst);
            bar.view = BarView::Ready;
            true
        });
    }

    fn completed(&self, words: u32, text: String, app: Option<String>) {
        let (items, week) = (self.store.history(), self.store.words_by_day());
        // Sonor's own window gets no paste, so the open page takes the text itself.
        let here = app.is_some_and(|app| icons::app_name(&app) == "Sonor");
        self.app.update(move |s, tx| {
            s.history.set(items);
            s.settings.set_week(week);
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
