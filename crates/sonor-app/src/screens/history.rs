//! What you said: every dictation on the left, the chosen one in full on the right.

use rune::{El, Key, KeyEvent, LocalTime, OverscrollBehavior, ScrollSpec, TextEdit, TextWrap, Tx, col, row, text};
use sonor_core::HistoryItem;

use crate::app::{Phase, Sonor};
use crate::icons::{self, app_name, app_tile, tile};
use crate::parts;
use crate::theme::{self, Theme};

/// Rows drawn at once. Search still looks through everything.
const SHOWN: usize = 200;

pub struct History {
    /// Newest first.
    items: Vec<Said>,
    query: TextEdit,
    /// Position in `items`. Read it through [`History::current`].
    selected: usize,
    /// "Delete" was pressed once and waits for the second press.
    confirming: bool,
}

struct Said {
    text: String,
    /// Lower case, with the program's name, for search.
    folded: String,
    ts_unix: u64,
    time: String,
    app: Option<String>,
    words: u32,
    day: i64,
    date: String,
}

impl Default for History {
    fn default() -> Self {
        Self { items: Vec::new(), query: TextEdit::new(""), selected: 0, confirming: false }
    }
}

impl History {
    /// New text arrived, so the newest dictation is selected.
    pub fn set(&mut self, items: Vec<HistoryItem>) {
        self.items = items.into_iter().map(Said::new).collect();
        self.select(0);
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        self.confirming = false;
    }

    /// Positions of the dictations that match the search.
    fn matches(&self) -> Vec<usize> {
        let query = self.query.text.trim().to_lowercase();
        (0..self.items.len()).filter(|i| self.items[*i].folded.contains(&query)).collect()
    }

    /// The dictation shown on the right: the selected one, or the first match.
    fn current(&self) -> Option<usize> {
        let found = self.matches();
        found.iter().find(|i| **i == self.selected).or(found.first()).copied()
    }

    pub fn forget_delete(&mut self) {
        self.confirming = false;
    }

    #[cfg(test)]
    pub fn shown(&self) -> Option<&str> {
        self.current().map(|i| self.items[i].text.as_str())
    }

    fn step(&mut self, down: bool) -> Option<usize> {
        let found: Vec<usize> = self.matches().into_iter().take(SHOWN).collect();
        let at = found.iter().position(|i| Some(*i) == self.current())?;
        let next = if down { (at + 1).min(found.len() - 1) } else { at.saturating_sub(1) };
        self.select(found[next]);
        Some(found[next])
    }
}

impl Said {
    fn new(item: HistoryItem) -> Self {
        let at = LocalTime::at(item.ts_unix as i64 * 1000);
        let app = item.app.as_deref().map(app_name).filter(|app| !app.is_empty());
        Self {
            folded: format!("{}\n{}", item.text, app.as_deref().unwrap_or_default()).to_lowercase(),
            text: item.text,
            ts_unix: item.ts_unix,
            time: clock_time(at.hour, at.minute),
            app,
            words: item.words,
            day: day_number(&at, item.ts_unix),
            date: format!("{} {}", at.day, MONTHS[(at.month as usize).clamp(1, 12) - 1]),
        }
    }

    fn tile(&self) -> El {
        self.app.as_deref().map_or_else(|| tile(&icons::MIC, icons::GREY), app_tile)
    }

    fn day_title(&self, today: i64) -> String {
        match today - self.day {
            0 => "Today".into(),
            1 => "Yesterday".into(),
            _ => self.date.clone(),
        }
    }
}

const MONTHS: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November",
    "December",
];

/// Days since 1970 on this PC's clock.
fn day_number(at: &LocalTime, ts_unix: u64) -> i64 {
    (ts_unix as i64 + i64::from(at.offset)).div_euclid(86_400)
}

fn today() -> i64 {
    let now = crate::backend::unix_now();
    day_number(&LocalTime::at(now as i64 * 1000), now)
}

fn clock_time(hour: u32, minute: u32) -> String {
    let half = if hour < 12 { "am" } else { "pm" };
    let hour = if hour % 12 == 0 { 12 } else { hour % 12 };
    format!("{hour}:{minute:02} {half}")
}

fn row_key(index: usize) -> String {
    format!("said-{index}")
}

pub fn view(app: &Sonor, t: &Theme) -> El {
    if app.history.items.is_empty() && app.phase == Phase::Idle {
        return empty(t);
    }
    let today = today();
    let left = col()
        .key("left")
        .child(parts::search(&app.history.query, "Search what you said", |app| &mut app.history.query, t))
        .child(parts::line(t))
        .child(parts::list(rows(app, today, t)));
    let right = match app.phase {
        Phase::Listening => listening(app, t),
        _ => app.history.current().map_or_else(col, |i| detail(&app.history.items[i], today, t)),
    };
    parts::split(left, right.key("right"), t)
}

fn empty(t: &Theme) -> El {
    col()
        .key("empty")
        .w_full()
        .h_full()
        .center()
        .gap(8.0)
        .child(text("Hold Ctrl + Alt, say something, and let go.").role("heading").font(theme::READING).color(t.ink))
        .child(text("Sonor types it where your cursor is and keeps a copy here.").font(theme::BODY).color(t.soft))
}

fn rows(app: &Sonor, today: i64, t: &Theme) -> Vec<El> {
    let history = &app.history;
    let (found, current) = (history.matches(), history.current());
    let listening = app.phase == Phase::Listening;
    let mut rows = Vec::new();
    if listening {
        rows.push(parts::list_title("day-now".into(), "Now".into(), t));
        rows.push(parts::list_row("now", true, tile(&icons::MIC, icons::RED), "Listening".into(), String::new(), t));
    }
    let mut day = None;
    for i in found.iter().copied().take(SHOWN) {
        let said = &history.items[i];
        if day != Some(said.day) {
            day = Some(said.day);
            rows.push(parts::list_title(format!("day-{}", said.day), said.day_title(today), t));
        }
        let line = said.text.split_whitespace().take(24).collect::<Vec<_>>().join(" ");
        let selected = !listening && current == Some(i);
        rows.push(
            parts::list_row(row_key(i), selected, said.tile(), line, said.time.clone(), t)
                .on_press(move |app: &mut Sonor| app.history.select(i)),
        );
    }
    let note = match found.len() {
        0 if !history.items.is_empty() => Some("Nothing matches. Try a shorter word."),
        n if n > SHOWN => Some("Search to find older ones."),
        _ => None,
    };
    rows.extend(note.map(|note| parts::list_title("note".into(), note.into(), t)));
    rows
}

fn listening(app: &Sonor, t: &Theme) -> El {
    col()
        .center()
        .gap(20.0)
        .child(app.wave.view(100.0, 46, t.live))
        .child(text("Listening. Let go when you are done.").font(theme::INPUT).color(t.ink))
}

fn detail(said: &Said, today: i64, t: &Theme) -> El {
    let value = |value: String| text(value).font(theme::BODY).color(t.ink);
    let app = said.app.clone().unwrap_or_else(|| "Unknown app".into());
    let unit = if said.words == 1 { "word" } else { "words" };
    col()
        .child(
            col()
                .key(format!("reading-{}", said.ts_unix))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(theme::PAD)
                .py(26.0)
                .scroll(ScrollSpec::default())
                .overscroll_behavior(OverscrollBehavior::None)
                .child(
                    text(said.text.clone())
                        .key("said-text")
                        .font(theme::READING)
                        .color(t.ink)
                        .wrap()
                        .text_wrap(TextWrap::Pretty)
                        .selectable(true),
                ),
        )
        .child(
            col()
                .key("info")
                .w_full()
                .shrink_by(0.0)
                .px(theme::PAD)
                .pb(14.0)
                .child(parts::info("Typed in", row().gap(8.0).center_y().child(said.tile()).child(value(app)), t))
                .child(parts::info("When", value(format!("{}, {}", said.day_title(today), said.time)), t))
                .child(parts::info("Length", value(format!("{} {unit}", said.words)), t)),
        )
}

pub fn actions(app: &Sonor, t: &Theme) -> Vec<El> {
    if app.history.current().is_none() {
        return Vec::new();
    }
    let delete = if app.history.confirming { "Press again to delete" } else { "Delete" };
    let copy = if app.is_copied("history") { "Copied" } else { "Copy" };
    vec![
        parts::action("delete", delete, Some("Del"), app.history.confirming, t).on_press(|app: &mut Sonor| delete_current(app)),
        parts::action("copy", copy, Some("Enter"), true, t).on_press(copy_current),
    ]
}

fn copy_current(app: &mut Sonor, tx: &mut Tx) {
    if let Some(i) = app.history.current() {
        let text = app.history.items[i].text.clone();
        app.copy("history", text, tx);
    }
}

/// The first press asks, the second deletes. The word count stays in your stats.
fn delete_current(app: &mut Sonor) {
    let Some(i) = app.history.current() else { return };
    if !app.history.confirming {
        app.history.confirming = true;
        return;
    }
    let said = app.history.items.remove(i);
    app.history.select(i.min(app.history.items.len().saturating_sub(1)));
    app.save("Couldn't delete that from your history.", move |store| store.delete_history(said.ts_unix, &said.text));
}

pub fn on_key(app: &mut Sonor, event: &KeyEvent, tx: &mut Tx) -> bool {
    if app.phase == Phase::Listening {
        return false;
    }
    let searching = tx.focused() == Some("search-field");
    match event.key {
        Key::Up | Key::Down => {
            if let Some(i) = app.history.step(event.key == Key::Down) {
                tx.scroll_into_view_in("list", row_key(i));
            }
            true
        }
        Key::Enter => {
            copy_current(app, tx);
            true
        }
        Key::Delete if !searching => {
            delete_current(app);
            true
        }
        Key::Escape if app.history.confirming => {
            app.history.confirming = false;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn history(texts: &[&str]) -> History {
        let item = |text: &&str| HistoryItem { ts_unix: 1_700_000_000, text: text.to_string(), app: Some("Code.exe".into()), words: 1 };
        let mut history = History::default();
        history.set(texts.iter().map(item).collect());
        history
    }

    #[test]
    fn times_read_like_a_clock() {
        assert_eq!([(0, 5), (12, 0), (14, 14)].map(|(h, m)| clock_time(h, m)), ["12:05 am", "12:00 pm", "2:14 pm"]);
    }

    #[test]
    fn search_ignores_case_and_finds_the_app() {
        let mut history = history(&["Lunch", "Fix the paste bug", "The PASTE key"]);
        history.query = TextEdit::new(" paste ");
        assert_eq!((history.matches(), history.current()), (vec![1, 2], Some(1)));
        history.query = TextEdit::new("vs code");
        assert_eq!(history.matches().len(), 3);
        history.query = TextEdit::new("zzz");
        assert_eq!((history.current(), history.step(true)), (None, None));
    }

    #[test]
    fn arrows_stop_at_both_ends() {
        let mut history = history(&["a", "b"]);
        let steps = [true, true, false, false].map(|down| history.step(down));
        assert_eq!(steps, [Some(1), Some(1), Some(0), Some(0)]);
    }
}
