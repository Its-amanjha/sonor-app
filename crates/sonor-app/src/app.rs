//! The window: named page icons on the far left, the list of days and programs beside
//! them, and one page.

use std::sync::{Arc, mpsc};
use std::time::Duration;

use rune::{AppHandle, Current, Cx, El, Icon, KeyEvent, LiveRegion, Tx, WakeKey, col, el, icon, row, text};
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

const WAVE_BARS: usize = 56;
const COPIED_FOR: Duration = Duration::from_millis(1400);
const NOTICE_FOR: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tab {
    #[default]
    Home,
    Words,
    Notes,
    Settings,
}

impl Tab {
    const ALL: [Self; 4] = [Self::Home, Self::Words, Self::Notes, Self::Settings];

    fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Words => "Words",
            Self::Notes => "Notes",
            Self::Settings => "Settings",
        }
    }

    fn icon(self) -> &'static Icon {
        match self {
            Self::Home => &icons::HOME,
            Self::Words => &icons::SPELLING,
            Self::Notes => &icons::NOTE,
            Self::Settings => &icons::SLIDERS,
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
    /// Words said on each of the last seven days, today last.
    pub week: [u32; 7],
    /// Which "Copy" control says "Copied" now, and until when.
    copied: Option<(String, f64)>,
    /// A problem to show at the top, and until when.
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
            week: store.as_deref().map(Store::words_by_day).unwrap_or_default(),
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
    pub fn open_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.words.settle();
        self.history.forget_delete();
        self.settings.forget_delete();
        if tab == Tab::Settings {
            self.settings.refresh();
        }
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

    /// A problem for pictures.
    pub fn sample_notice(&mut self, message: &str) {
        self.notice = Some((message.into(), f64::MAX));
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

    pub fn hold(&mut self, down: bool, tx: &mut Tx) {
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
        Tab::Home => screens::history::on_key(app, event, tx),
        Tab::Words => screens::words::on_key(app, event, tx),
        Tab::Notes => screens::notes::on_key(app, event, tx),
        Tab::Settings => screens::settings::on_key(app, event, tx),
    }
}

pub fn view(app: &Sonor, _: &mut Cx<Sonor>) -> El {
    let t = Theme::new();
    let page = match app.tab {
        Tab::Home => screens::history::view(app, &t),
        Tab::Words => screens::words::view(app, &t),
        Tab::Notes => screens::notes::view(app, &t),
        Tab::Settings => screens::settings::view(app, &t),
    };
    let inside = row()
        .key("inside")
        .h_full()
        .grow(1.0)
        .min_w(0.0)
        .fill(t.page)
        .corners([12.0, 0.0, 0.0, 0.0])
        .border_sides([1.0, 0.0, 0.0, 1.0], t.edge)
        .child(screens::side::view(app, &t))
        .child(el().w(1.0).h_full().shrink_by(0.0).fill(t.line))
        .child(col().key(app.tab.label().to_lowercase() + "-page").h_full().grow(1.0).min_w(0.0).child(page));
    col()
        .key("window")
        .w_full()
        .h_full()
        .fill(t.frame)
        .child(header(app, &t))
        .child(row().key("body").w_full().grow(1.0).min_h(0.0).child(rail(app, &t)).child(inside))
}

/// One icon for each page, with its name under it.
fn rail(app: &Sonor, t: &Theme) -> El {
    let button = |tab: Tab| {
        let active = tab == app.tab;
        let color = if active { t.ink } else { t.soft };
        let button = parts::button(tab.label(), tab.label(), t)
            .size(60.0, 52.0)
            .radius(10.0)
            .center()
            .on_press(move |app: &mut Sonor| app.open_tab(tab))
            .child(
                col()
                    .center()
                    .gap(3.0)
                    .child(icon(tab.icon(), 21.0).color(color))
                    .child(text(tab.label()).font(theme::NAME).color(color)),
            );
        if active { button.fill(t.selected).border(1.0, t.edge).current(Current::Page) } else { button.hover_fill(t.hover) }
    };
    let [home, words, notes, settings] = Tab::ALL.map(button);
    col()
        .key("rail")
        .w(theme::RAIL)
        .h_full()
        .shrink_by(0.0)
        .pt(6.0)
        .pb(10.0)
        .gap(6.0)
        .items_center()
        .child(home)
        .child(words)
        .child(notes)
        .child(el().grow(1.0))
        .child(settings)
}

fn header(app: &Sonor, t: &Theme) -> El {
    // A problem takes the place of the page's name for a moment.
    let title = match (&app.notice, app.tab) {
        (Some((message, _)), _) => message.clone(),
        (None, Tab::Home) => app.history.title(),
        (None, tab) => tab.label().into(),
    };
    row()
        .key("header")
        .w_full()
        .h(theme::HEADER)
        .shrink_by(0.0)
        .pr(6.0)
        .center_y()
        .window_drag()
        .child(row().w(theme::RAIL).shrink_by(0.0).center().child(icon(&icons::LOGO, 22.0).color(t.ink)))
        .child(row().w(theme::SIDE).shrink_by(0.0).pl(17.0).child(text("Sonor").font(theme::TITLE).color(t.ink)))
        .child(
            col()
                .key("title")
                .grow(1.0)
                .min_w(0.0)
                .pl(theme::PAD + 2.0)
                .pr(12.0)
                .child(text(title).role("heading").font(theme::TITLE).color(t.ink).truncate()),
        )
        .child(window_button("minimize", "Minimize", &icons::MINIMIZE, t).on_press(|_: &mut Sonor, tx: &mut Tx| tx.minimize()))
        .child(window_button("close", "Close", &icons::CLOSE, t).on_press(|_: &mut Sonor, tx: &mut Tx| tx.close_window()))
}

fn window_button(key: &'static str, label: &'static str, image: &'static Icon, t: &Theme) -> El {
    parts::button(key, label, t)
        .size(38.0, 32.0)
        .radius(8.0)
        .center()
        .no_window_drag()
        .hover_fill(t.selected)
        .child(icon(image, 17.0).color(t.soft))
}

#[cfg(test)]
mod tests;
