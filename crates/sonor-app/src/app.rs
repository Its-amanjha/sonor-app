//! The window: header, one of four screens, and the dock at the bottom.

use std::sync::Arc;
use std::time::Duration;

use rune::{Color, Current, Cx, El, Icon, LiveRegion, Tx, WakeKey, col, el, icon, row, text};
use sonor_core::HistoryItem;
use sonor_platform::EngineControls;

use crate::backend::Store;
use crate::screens::history::History;
use crate::theme::{self, Theme};
use crate::wave::Wave;

const DOCK_BARS: usize = 56;
const COPIED_FOR: Duration = Duration::from_millis(1400);
const NOTICE_FOR: Duration = Duration::from_secs(5);

static MINIMIZE: Icon = Icon {
    name: "sonor-minimize", view: 12.0,
    body: r#"<path d="M1 6h10" fill="none" stroke="currentColor" stroke-width="1.4"/>"#,
};
static CLOSE: Icon = Icon {
    name: "sonor-close", view: 12.0,
    body: r#"<path d="M1.5 1.5l9 9M10.5 1.5l-9 9" fill="none" stroke="currentColor" stroke-width="1.4"/>"#,
};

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

pub struct Sonor {
    pub tab: Tab,
    pub phase: Phase,
    pub history: History,
    pub words_this_week: u64,
    /// Which "Copy" control says "Copied" now, and until when.
    copied: Option<(String, f64)>,
    /// A problem to show in the dock, and until when.
    notice: Option<(String, f64)>,
    pub wave: Wave,
    /// `None` in tests and pictures.
    pub store: Option<Arc<Store>>,
    pub controls: Option<EngineControls>,
}

impl Sonor {
    pub fn new(store: Option<Arc<Store>>) -> Self {
        let mut app = Self {
            tab: Tab::default(),
            phase: Phase::default(),
            history: History::default(),
            words_this_week: 0,
            copied: None,
            notice: None,
            wave: Wave::new(DOCK_BARS),
            store,
            controls: None,
        };
        if let Some(store) = &app.store {
            let (items, words) = (store.history(), store.words_this_week());
            app.set_history(items, words);
        }
        app
    }

    pub fn set_history(&mut self, items: Vec<HistoryItem>, words_this_week: u64) {
        self.history.set(items);
        self.words_this_week = words_this_week;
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

pub fn poll(app: &mut Sonor, clock: f64, _: &mut Tx) -> bool {
    app.expire(clock)
}

pub fn view(app: &Sonor, cx: &mut Cx<Sonor>) -> El {
    let t = Theme::of(cx);
    let screen = match app.tab {
        Tab::History => crate::screens::history::view(app, &t),
        Tab::Words => crate::screens::words::view(app, &t),
        Tab::Notes => crate::screens::notes::view(app, &t),
        Tab::Settings => crate::screens::settings::view(app, &t),
    };
    col()
        .key("window")
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(header(app, &t))
        .child(col().key(app.tab.label()).w_full().grow(1.0).min_h(0.0).child(screen))
        .child(dock(app, &t))
}

fn header(app: &Sonor, t: &Theme) -> El {
    let tabs = Tab::ALL.into_iter().map(|tab| {
        let active = tab == app.tab;
        let (font, color) = if active { (theme::TAB_ACTIVE, t.ink) } else { (theme::BODY_MEDIUM, t.soft) };
        let button = row()
            .key(tab.label())
            .h(40.0)
            .px(12.0)
            .radius(6.0)
            .center()
            .no_window_drag()
            .role("button")
            .label(tab.label())
            .focusable(true)
            .press_on_return()
            .focus_ring(2.0, 0.0, t.signal)
            .hover_fill(t.field)
            .on_press(move |app: &mut Sonor| app.tab = tab)
            .child(text(tab.label()).font(font).color(color));
        if active { button.current(Current::Page) } else { button }
    });
    row()
        .key("header")
        .w_full()
        .h(56.0)
        .pl(28.0)
        .pr(8.0)
        .gap(28.0)
        .center_y()
        .window_drag()
        .child(text("Sonor").font(theme::BRAND).color(t.ink))
        .child(row().key("tabs").gap(4.0).grow(1.0).children(tabs))
        .child(
            row()
                .key("controls")
                .child(window_button("minimize", "Minimize", &MINIMIZE, t).on_press(|_: &mut Sonor, tx: &mut Tx| tx.minimize()))
                .child(window_button("close", "Close", &CLOSE, t).on_press(|_: &mut Sonor, tx: &mut Tx| tx.close_window())),
        )
}

fn window_button(key: &'static str, label: &'static str, image: &'static Icon, t: &Theme) -> El {
    row()
        .key(key)
        .size(44.0, 40.0)
        .radius(6.0)
        .center()
        .no_window_drag()
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 0.0, t.signal)
        .hover_fill(t.field)
        .child(icon(image, 12.0).color(t.ink))
}

fn dock(app: &Sonor, t: &Theme) -> El {
    let listening = app.phase == Phase::Listening;
    let (fill, ink): (Color, Color) = if listening { (t.signal, t.on_signal) } else { (t.side, t.ink) };
    let label = match (&app.notice, app.phase) {
        (_, Phase::Listening) => "Listening. Let go to finish.",
        (_, Phase::Writing) => "Writing it down",
        (Some((message, _)), Phase::Idle) => message,
        (None, Phase::Idle) => "Hold Ctrl + Alt and talk",
    };
    let side = if listening {
        app.wave.view(48.0, ink)
    } else {
        let words = app.words_this_week;
        let unit = if words == 1 { "word" } else { "words" };
        text(format!("{} {unit} this week", thousands(words))).key("week").font(theme::BODY).color(t.soft)
    };
    row()
        .key("dock")
        .w_full()
        .h(76.0)
        .px(theme::SIDE)
        .gap(32.0)
        .center_y()
        .fill(fill)
        .role("button")
        .label("Hold to talk")
        .focusable(true)
        .focus_ring(2.0, -4.0, t.ink)
        .on_press(|_: &mut Sonor| {})
        .on_pressing_change(|app: &mut Sonor, down, tx: &mut Tx| app.hold(down, tx))
        .child(el().grow(1.0).min_w(0.0).child(text(label).key("dock-label").font(theme::LEAD).color(ink).truncate()))
        .child(side)
}

/// 1284 becomes "1,284".
fn thousands(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests;
