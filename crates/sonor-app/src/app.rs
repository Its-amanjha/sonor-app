//! The window: pages at the top, one page in the middle, and the bar at the bottom.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use rune::{AppHandle, Color, Current, Cx, El, Icon, KeyEvent, LiveRegion, Tx, WakeKey, col, icon, row, text};
use sonor_platform::EngineControls;

use crate::backend::Store;
use crate::screens::history::History;
use crate::screens::notes::Notes;
use crate::screens::settings::SettingsPage;
use crate::screens::words::Words;
use crate::screens;
use crate::{icons, parts};
use crate::theme::{self, Theme};
use crate::wave::Wave;

const WAVE_BARS: usize = 46;
const COPIED_FOR: Duration = Duration::from_millis(1400);
const NOTICE_FOR: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tab {
    #[default]
    History,
    Words,
    Notes,
    Settings,
}

impl Tab {
    const ALL: [Self; 4] = [Self::History, Self::Words, Self::Notes, Self::Settings];

    fn label(self) -> &'static str {
        match self {
            Self::History => "History",
            Self::Words => "Words",
            Self::Notes => "Notes",
            Self::Settings => "Settings",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Phase {
    #[default]
    Idle,
    Listening,
    Writing,
}

type Save = Box<dyn FnOnce(&Store) + Send>;

pub struct Sonor {
    pub tab: Tab,
    pub phase: Phase,
    pub history: History,
    pub words: Words,
    pub notes: Notes,
    pub settings: SettingsPage,
    /// Which "Copy" control says "Copied" now, and until when.
    copied: Option<(String, f64)>,
    /// A problem to show in the bar at the bottom, and until when.
    notice: Option<(String, f64)>,
    pub wave: Wave,
    /// `None` in tests and pictures.
    pub store: Option<Arc<Store>>,
    /// Saves run one after another on their own thread, so the last change always wins.
    saves: Option<mpsc::Sender<Save>>,
    pub controls: Option<EngineControls>,
    /// Reaches this window from a thread. `None` in tests and pictures.
    pub handle: Option<AppHandle<Self>>,
}

impl Sonor {
    pub fn new(store: Option<Arc<Store>>) -> Self {
        let mut app = Self {
            tab: Tab::default(),
            phase: Phase::default(),
            history: History::default(),
            words: Words::new(store.as_deref()),
            notes: Notes::new(store.as_deref()),
            settings: SettingsPage::new(store.as_deref()),
            copied: None,
            notice: None,
            wave: Wave::new(WAVE_BARS),
            saves: store.clone().map(save_thread),
            store,
            controls: None,
            handle: None,
        };
        if let Some(store) = &app.store {
            app.history.set(store.history());
        }
        app
    }

    /// Change saved data away from the window's thread. `problem` is shown if it fails.
    pub fn save<E: std::fmt::Display>(
        &self,
        problem: &'static str,
        change: impl FnOnce(&Store) -> Result<(), E> + Send + 'static,
    ) {
        let (Some(saves), handle) = (&self.saves, self.handle.clone()) else { return };
        let save = move |store: &Store| {
            if let Err(error) = change(store) {
                eprintln!("[sonor] {problem} {error}");
                if let Some(handle) = handle {
                    handle.update(move |app, tx| app.show_notice(problem.into(), tx));
                }
            }
        };
        if saves.send(Box::new(save)).is_err() {
            eprintln!("[sonor] the save thread has stopped");
        }
    }

    /// Open a page. A "Press again to delete" left on another page is forgotten.
    fn open_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.history.forget_delete();
        self.settings.forget_delete();
    }

    /// Copy `text` and let the control named `id` say so for a moment.
    pub fn copy(&mut self, id: &str, text: String, tx: &mut Tx) {
        tx.copy(text);
        tx.announce("Copied", LiveRegion::Polite);
        let until = tx.clock() + COPIED_FOR.as_secs_f64();
        self.copied = Some((id.to_string(), until));
        tx.wake_at_key(WakeKey::new(1), until);
    }

    pub fn is_copied(&self, id: &str) -> bool {
        self.copied.as_ref().is_some_and(|(copied, _)| copied == id)
    }

    pub fn show_notice(&mut self, message: String, tx: &mut Tx) {
        tx.announce(message.clone(), LiveRegion::Assertive);
        let until = tx.clock() + NOTICE_FOR.as_secs_f64();
        self.notice = Some((message, until));
        tx.wake_at_key(WakeKey::new(2), until);
    }

    /// Clears "Copied" and the notice when their time is over. True when something changed.
    fn expire(&mut self, clock: f64) -> bool {
        let mut changed = false;
        for timed in [&mut self.copied, &mut self.notice] {
            if timed.as_ref().is_some_and(|(_, until)| clock >= *until) {
                *timed = None;
                changed = true;
            }
        }
        changed
    }

    fn hold(&mut self, down: bool, tx: &mut Tx) {
        let Some(controls) = &self.controls else { return };
        let sent = if down { controls.start_recording() } else { controls.stop_recording() };
        if sent.is_err() {
            self.show_notice("Sonor stopped listening. Close it from the tray and open it again.".into(), tx);
        }
    }
}

fn save_thread(store: Arc<Store>) -> mpsc::Sender<Save> {
    let (send, receive) = mpsc::channel::<Save>();
    std::thread::spawn(move || receive.into_iter().for_each(|save| save(&store)));
    send
}

pub fn poll(app: &mut Sonor, clock: f64, _: &mut Tx) -> bool {
    app.expire(clock)
}

/// Keys no field or button used.
pub fn on_key(app: &mut Sonor, event: &KeyEvent, tx: &mut Tx) -> bool {
    match app.tab {
        Tab::History => screens::history::on_key(app, event, tx),
        Tab::Words => screens::words::on_key(app, event, tx),
        Tab::Notes => screens::notes::on_key(app, event, tx),
        Tab::Settings => screens::settings::on_key(app, event, tx),
    }
}

pub fn view(app: &Sonor, cx: &mut Cx<Sonor>) -> El {
    let t = Theme::of(cx);
    let (screen, actions) = match app.tab {
        Tab::History => (screens::history::view(app, &t), screens::history::actions(app, &t)),
        Tab::Words => (screens::words::view(app, &t), screens::words::actions(app, &t)),
        Tab::Notes => (screens::notes::view(app, &t), screens::notes::actions(app, &t)),
        Tab::Settings => (screens::settings::view(app, &t), screens::settings::actions(app, &t)),
    };
    let sheen = Color::WHITE;
    col()
        .key("window")
        .w_full()
        .h_full()
        .fill(t.glass)
        // Light that falls on the glass from the top left.
        .linear_gradient(2.45, [(0.0, sheen.alpha(0.085)), (0.42, sheen.alpha(0.0)), (1.0, sheen.alpha(0.03))])
        .child(header(app, &t))
        .child(parts::line(&t))
        .child(col().key(app.tab.label()).w_full().grow(1.0).min_h(0.0).child(screen))
        .child(parts::line(&t))
        .child(dock(app, actions, &t))
}

fn header(app: &Sonor, t: &Theme) -> El {
    let tabs = Tab::ALL.into_iter().map(|tab| {
        let active = tab == app.tab;
        let button = parts::button(tab.label(), tab.label(), t)
            .h(32.0)
            .px(12.0)
            .radius(8.0)
            .center()
            .no_window_drag()
            .on_press(move |app: &mut Sonor| app.open_tab(tab))
            .child(text(tab.label()).font(theme::MEDIUM).color(if active { t.ink } else { t.soft }));
        if active { button.fill(t.selected).current(Current::Page) } else { button.hover_fill(t.hover) }
    });
    row()
        .key("header")
        .w_full()
        .h(theme::HEADER)
        .shrink_by(0.0)
        .pl(16.0)
        .pr(8.0)
        .gap(18.0)
        .center_y()
        .window_drag()
        .child(icon(&icons::LOGO, 22.0).color(t.ink).label("Sonor"))
        .child(row().key("tabs").gap(2.0).grow(1.0).children(tabs))
        .child(window_button("minimize", "Minimize", &icons::MINIMIZE, t).on_press(|_: &mut Sonor, tx: &mut Tx| tx.minimize()))
        .child(window_button("close", "Close", &icons::CLOSE, t).on_press(|_: &mut Sonor, tx: &mut Tx| tx.close_window()))
}

fn window_button(key: &'static str, label: &'static str, image: &'static Icon, t: &Theme) -> El {
    parts::button(key, label, t)
        .size(38.0, 32.0)
        .ml(-16.0)
        .radius(8.0)
        .center()
        .no_window_drag()
        .hover_fill(t.selected)
        .child(icon(image, 17.0).color(t.soft))
}

/// How to talk on the left, what you can do on this page on the right.
fn dock(app: &Sonor, actions: Vec<El>, t: &Theme) -> El {
    let say = |words: &str, color| text(words.to_string()).font(theme::BODY).color(color).truncate();
    let hint = match (&app.notice, app.phase) {
        (_, Phase::Listening) => vec![app.wave.view(20.0, 12, t.live), say("Let go to finish", t.ink)],
        (_, Phase::Writing) => vec![say("Writing it down", t.ink)],
        (Some((message, _)), Phase::Idle) => vec![say(message, t.ink)],
        (None, Phase::Idle) => vec![
            icon(&icons::MIC, 17.0).color(t.soft),
            say("Hold", t.soft),
            row().gap(4.0).child(parts::keycap("Ctrl", t)).child(parts::keycap("Alt", t)),
            say("and talk", t.soft),
        ],
    };
    let talk = parts::button("talk", "Hold to talk", t)
        .shrink()
        .min_w(0.0)
        .h(34.0)
        .px(8.0)
        .gap(9.0)
        .radius(8.0)
        .center_y()
        .hover_fill(t.hover)
        .on_press(|_: &mut Sonor| {})
        .on_pressing_change(|app: &mut Sonor, down, tx: &mut Tx| app.hold(down, tx))
        .children(hint);
    let actions = if app.phase == Phase::Listening { Vec::new() } else { actions };
    row()
        .key("dock")
        .w_full()
        .h(theme::DOCK)
        .shrink_by(0.0)
        .px(8.0)
        .gap(16.0)
        .center_y()
        .justify_between()
        .fill(Color::WHITE.alpha(0.03))
        .child(talk)
        .child(row().key("actions").shrink_by(0.0).gap(4.0).center_y().children(actions))
}

#[cfg(test)]
mod tests;
