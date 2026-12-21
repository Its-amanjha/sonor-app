//! Settings: one category on the left, its pane on the right.

use rune::{Color, El, Key, KeyEvent, LocalTime, OverscrollBehavior, ScrollSpec, Tx, col, el, row, text};
use sonor_core::cleanup::CleanupLevel;
use sonor_core::{CleanupMode, Settings};

use crate::app::Sonor;
use crate::backend::{Store, lock};
use crate::icons::{self, tile};
use crate::parts;
use crate::theme::{self, Theme};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Category {
    #[default]
    Talking,
    Cleanup,
    Week,
    General,
}

impl Category {
    const ALL: [Self; 4] = [Self::Talking, Self::Cleanup, Self::Week, Self::General];

    fn label(self) -> &'static str {
        match self {
            Self::Talking => "Talking",
            Self::Cleanup => "Cleanup",
            Self::Week => "Your week",
            Self::General => "General",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Talking => "talking",
            Self::Cleanup => "cleanup",
            Self::Week => "week",
            Self::General => "general",
        }
    }

    fn tile(self) -> El {
        match self {
            Self::Talking => tile(&icons::MIC, icons::RED),
            Self::Cleanup => tile(&icons::WAND, icons::PURPLE),
            Self::Week => tile(&icons::CHART, icons::ORANGE),
            Self::General => tile(&icons::SLIDERS, icons::GREY),
        }
    }
}

/// The four cleanup choices, what each one does, and its setting values.
const LEVELS: [(&str, &str, CleanupLevel, &str); 4] = [
    ("off", "Off", CleanupLevel::None, "Types what you said, with no tidy-up."),
    ("light", "Light", CleanupLevel::Light, "Removes \"um\" and \"uh\" and fixes small mistakes. Keeps your words."),
    ("medium", "Balanced", CleanupLevel::Medium, "Also tidies the wording to make it clear. Keeps the meaning."),
    ("high", "High", CleanupLevel::High, "Rewrites for shorter, smoother text. Keeps every fact and name."),
];

const SHORT_DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const FULL_DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

pub struct SettingsPage {
    cat: Category,
    settings: Settings,
    /// The cleanup level shown as chosen. See [`chosen_level`].
    cleanup: CleanupLevel,
    /// Words said on each of the last seven days. Today is last.
    week: [u32; 7],
    /// "Delete all history" was pressed once.
    confirming: bool,
}

impl SettingsPage {
    /// `store` is `None` in tests and pictures.
    pub fn new(store: Option<&Store>) -> Self {
        let settings = store.map(|store| lock(&store.settings).clone()).unwrap_or_default();
        let cleanup = chosen_level(&settings);
        let week = store.map(Store::words_by_day).unwrap_or([0; 7]);
        Self { cat: Category::default(), settings, cleanup, week, confirming: false }
    }

    pub fn open(&mut self, cat: Category) {
        self.cat = cat;
        self.confirming = false;
    }

    pub fn forget_delete(&mut self) {
        self.confirming = false;
    }

    /// Words said on each of the last seven days, today last.
    pub fn set_week(&mut self, week: [u32; 7]) {
        self.week = week;
    }

    /// "Delete all history" was pressed once.
    pub fn ask_delete(&mut self) {
        self.confirming = true;
    }
}

/// Off means the raw text, so a raw cleanup mode shows as Off whatever the
/// level says.
fn chosen_level(settings: &Settings) -> CleanupLevel {
    if settings.cleanup_mode == CleanupMode::Raw {
        CleanupLevel::None
    } else {
        settings.cleanup_level
    }
}

fn explain(level: CleanupLevel) -> &'static str {
    LEVELS
        .iter()
        .find(|(_, _, chosen, _)| *chosen == level)
        .map_or("", |(_, _, _, line)| *line)
}

pub fn view(app: &Sonor, t: &Theme) -> El {
    let page = &app.settings;
    let rows = Category::ALL.into_iter().map(|cat| {
        let selected = cat == page.cat;
        parts::list_row(
            format!("category-{}", cat.id()),
            selected,
            cat.tile(),
            cat.label().to_string(),
            String::new(),
            t,
        )
        .on_press(move |app: &mut Sonor| app.settings.open(cat))
    });
    let left = col().key("left").child(parts::list(rows.collect()));
    let pane = col()
        .key("pane")
        .px(theme::PAD)
        .pt(22.0)
        .pb(18.0)
        .scroll(ScrollSpec::default())
        .overscroll_behavior(OverscrollBehavior::None)
        .child(text(page.cat.label()).role("heading").font(theme::TITLE).color(t.ink).pb(8.0))
        .child(match page.cat {
            Category::Talking => talking(t),
            Category::Cleanup => cleanup(app, t),
            Category::Week => week(app, t),
            Category::General => general(app, t),
        });
    parts::split(left, pane, t)
}

fn talking(t: &Theme) -> El {
    col()
        .key("talking")
        .w_full()
        .child(parts::setting(
            "Hold to talk",
            None,
            row().gap(4.0).center_y().child(parts::keycap("Ctrl", t)).child(parts::keycap("Alt", t)),
            t,
        ))
}

fn cleanup(app: &Sonor, t: &Theme) -> El {
    let page = &app.settings;
    let items = LEVELS
        .iter()
        .map(|&(key, label, level, _)| {
            parts::choice(key, label, page.cleanup == level, t).on_press(move |app: &mut Sonor| choose_level(app, level))
        })
        .collect();
    col()
        .key("cleanup")
        .w_full()
        .child(parts::setting("How much to tidy", None, parts::choices("cleanup-levels", items, t), t))
        .child(text(explain(page.cleanup)).key("cleanup-help").font(theme::BODY).color(t.soft).pt(14.0).wrap())
}

fn choose_level(app: &mut Sonor, level: CleanupLevel) {
    let mode = if level == CleanupLevel::None { CleanupMode::Raw } else { CleanupMode::Local };
    app.settings.cleanup = level;
    app.settings.settings.cleanup_mode = mode;
    app.settings.settings.cleanup_level = level;
    app.save("Couldn't save the tidy level.", move |store| {
        store.edit_settings(move |settings| {
            settings.cleanup_mode = mode;
            settings.cleanup_level = level;
        })
    });
}

/// Today's day number and the day number of `day` on this PC's clock.
fn today() -> i64 {
    let now = crate::backend::unix_now() as i64;
    (now + i64::from(LocalTime::at(now * 1000).offset)).div_euclid(86_400)
}

/// Short day names for the last seven days, today last.
fn day_labels() -> Vec<String> {
    let today = today();
    (0..7)
        .map(|i| {
            let ago = 6 - i as i64;
            if ago == 0 {
                "Today".to_string()
            } else {
                SHORT_DAYS[(today - ago + 4).rem_euclid(7) as usize].to_string()
            }
        })
        .collect()
}

fn full_day(ago_days: i64) -> String {
    if ago_days == 0 {
        "Today".to_string()
    } else {
        FULL_DAYS[(today() - ago_days + 4).rem_euclid(7) as usize].to_string()
    }
}

fn with_commas(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn week(app: &Sonor, t: &Theme) -> El {
    let days = app.settings.week;
    let total: u32 = days.iter().sum();
    if total == 0 {
        return col().key("week").w_full().child(
            text("No words in the last 7 days yet. Hold Ctrl + Alt and talk to start.")
                .key("week-empty")
                .font(theme::BODY)
                .color(t.soft)
                .wrap(),
        );
    }
    let labels = day_labels();
    let max = days.iter().copied().max().unwrap_or(0).max(1);
    // The busiest day; on a tie, the later day wins.
    let busiest = days
        .iter()
        .enumerate()
        .max_by_key(|(i, n)| (**n, *i))
        .map_or(6, |(i, _)| 6 - i as i64);
    let unit = if total == 1 { "word" } else { "words" };
    let summary = format!("You said {} {unit}. {} was your busiest day.", with_commas(total), full_day(busiest));
    let bars = days.iter().enumerate().map(|(i, n)| {
        let height = if *n == 0 { 0.0 } else { ((*n as f32 / max as f32) * 130.0).max(4.0) };
        let fill = if i == 6 { t.ink } else { Color::WHITE.alpha(0.17) };
        col()
            .key(format!("day-{i}"))
            .grow(1.0)
            .min_w(0.0)
            .gap(7.0)
            .items_center()
            .child(text(n.to_string()).font(theme::SMALL).color(t.soft))
            .child(el().w_full().h(height).radius(5.0).fill(fill))
            .child(text(labels[i].clone()).font(theme::SMALL).color(t.soft))
    });
    col()
        .key("week")
        .w_full()
        .gap(10.0)
        .child(text(summary).key("week-summary").font(theme::BODY).color(t.soft).wrap())
        .child(row().key("week-bars").w_full().h(190.0).gap(9.0).items_end().children(bars))
}

fn general(app: &Sonor, t: &Theme) -> El {
    let page = &app.settings;
    let keep = page.settings.keep_history;
    let switch = parts::switch("keep-history", "Keep history", keep, t).on_press(toggle_keep);
    let delete_label = if page.confirming { "Press again to delete" } else { "Delete..." };
    let delete = parts::small_button("delete-history", delete_label, t).on_press(delete_history);
    col()
        .key("general")
        .w_full()
        .child(parts::setting(
            "Keep history",
            Some("Saved only on this PC. Turn it off to keep counts without the text."),
            switch,
            t,
        ))
        .child(parts::setting(
            "Delete all history",
            Some("Removes what you said from History and from this PC. Word counts stay."),
            delete,
            t,
        ))
}

fn toggle_keep(app: &mut Sonor) {
    let keep = !app.settings.settings.keep_history;
    app.settings.settings.keep_history = keep;
    app.save("Couldn't save that setting.", move |store| {
        store.edit_settings(move |settings| settings.keep_history = keep)
    });
}

/// The first press asks, the second deletes the history and empties the
/// History page. Word counts stay.
fn delete_history(app: &mut Sonor) {
    if !app.settings.confirming {
        app.settings.ask_delete();
        return;
    }
    app.settings.confirming = false;
    app.history.set(Vec::new());
    app.save("Couldn't delete your history.", |store| store.clear_history());
}

/// Buttons for the right end of the bar at the bottom.
pub fn actions(_: &Sonor, _: &Theme) -> Vec<El> {
    Vec::new()
}

/// Keys no field used. True when this page used the key.
pub fn on_key(app: &mut Sonor, event: &KeyEvent, _: &mut Tx) -> bool {
    match event.key {
        Key::Up | Key::Down => {
            let at = Category::ALL.iter().position(|cat| *cat == app.settings.cat).unwrap_or(0);
            let next = if event.key == Key::Down { (at + 1).min(Category::ALL.len() - 1) } else { at.saturating_sub(1) };
            app.settings.open(Category::ALL[next]);
            true
        }
        Key::Escape if app.settings.confirming => {
            app.settings.confirming = false;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
#[path = "settings/tests.rs"]
mod tests;
