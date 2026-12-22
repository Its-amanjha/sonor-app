//! Home: what you said, oldest at the top and newest above the talk box, like a chat.

use rune::{El, Key, KeyEvent, LocalTime, OverscrollBehavior, ScrollSpec, TextEdit, TextWrap, Tx, col, row, text};
use sonor_core::HistoryItem;

use crate::app::{Phase, Sonor};
use crate::icons::{app_name, app_tile_sized};
use crate::parts;
use crate::screens::settings;
use crate::theme::{self, Theme};

/// Dictations drawn at once. Search still looks through everything.
const SHOWN: usize = 200;
/// Days in the side list.
const DAYS: usize = 30;

/// Which dictations are on the page.
#[derive(Clone, Debug, PartialEq)]
pub enum Filter {
    Day(i64),
    Program(String),
}

pub struct History {
    /// Newest first.
    items: Vec<Said>,
    /// The search field in the side list. While it has text, `filter` is ignored.
    pub query: TextEdit,
    pub filter: Filter,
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
    day: i64,
    date: String,
}

impl Default for History {
    fn default() -> Self {
        Self { items: Vec::new(), query: TextEdit::new(""), filter: Filter::Day(today()), selected: 0, confirming: false }
    }
}

impl History {
    /// New text arrived, so its day is shown and it is selected.
    pub fn set(&mut self, items: Vec<HistoryItem>) {
        self.items = items.into_iter().map(Said::new).collect();
        self.show(Filter::Day(self.items.first().map_or_else(today, |said| said.day)));
    }

    /// Show a day or a program instead of search results.
    pub fn show(&mut self, filter: Filter) {
        self.filter = filter;
        self.query = TextEdit::new("");
        self.select(0);
    }

    fn select(&mut self, index: usize) {
        self.selected = index;
        self.confirming = false;
    }

    fn searching(&self) -> bool {
        !self.query.text.trim().is_empty()
    }

    /// Positions of the dictations on the page, newest first.
    fn matches(&self) -> Vec<usize> {
        let query = self.query.text.trim().to_lowercase();
        let on_page = |said: &Said| match &self.filter {
            _ if !query.is_empty() => said.folded.contains(&query),
            Filter::Day(day) => said.day == *day,
            Filter::Program(name) => said.app.as_ref() == Some(name),
        };
        (0..self.items.len()).filter(|i| on_page(&self.items[*i])).collect()
    }

    /// The selected dictation, or the newest one on the page.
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

    /// Down goes to the next newer dictation.
    fn step(&mut self, down: bool) -> Option<usize> {
        let found: Vec<usize> = self.matches().into_iter().take(SHOWN).collect();
        let at = found.iter().position(|i| Some(*i) == self.current())?;
        let next = if down { at.saturating_sub(1) } else { (at + 1).min(found.len() - 1) };
        self.select(found[next]);
        Some(found[next])
    }

    /// Days with dictations, newest first, with today always there: day, name and count.
    pub fn days(&self, today: i64) -> Vec<(i64, String, usize)> {
        let mut days = vec![(today, "Today".to_string(), 0)];
        for said in &self.items {
            if let Some((_, _, count)) = days.iter_mut().find(|(day, ..)| *day == said.day) {
                *count += 1;
            } else if days.len() < DAYS {
                days.push((said.day, said.day_title(today), 1));
            }
        }
        days
    }

    /// The programs you talked into, most used first.
    pub fn programs(&self) -> Vec<(String, usize)> {
        let mut programs: Vec<(String, usize)> = Vec::new();
        for name in self.items.iter().filter_map(|said| said.app.as_ref()) {
            match programs.iter_mut().find(|(known, _)| known == name) {
                Some((_, count)) => *count += 1,
                None => programs.push((name.clone(), 1)),
            }
        }
        programs.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        programs
    }

    /// The name of what is on the page.
    pub fn title(&self) -> String {
        match &self.filter {
            _ if self.searching() => "Search".into(),
            Filter::Program(name) => name.clone(),
            Filter::Day(day) => {
                self.days(today()).into_iter().find(|(known, ..)| known == day).map_or_else(|| "Today".into(), |(_, name, _)| name)
            }
        }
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
            day: day_number(&at, item.ts_unix),
            date: format!("{} {}", at.day, MONTHS[(at.month as usize).clamp(1, 12) - 1]),
        }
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

pub fn today() -> i64 {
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
    let on = app.settings.tidy;
    let tidy = parts::quiet("tidy-chip", if on { "Tidy up: on" } else { "Tidy up: off" }, false, t)
        .on_press(|app: &mut Sonor| settings::set_tidy(app, !app.settings.tidy));
    let found = app.history.matches();
    let feed = if found.is_empty() {
        let (title, help) = if app.history.searching() {
            ("Nothing matches", "Try a shorter word.")
        } else {
            ("Nothing here yet", "What you say shows up here, and Sonor types it where your cursor is.")
        };
        col()
            .key("empty")
            .w_full()
            .grow(1.0)
            .center()
            .gap(4.0)
            .child(text(title).role("heading").font(theme::TITLE).color(t.ink))
            .child(text(help).font(theme::BODY).color(t.soft))
    } else {
        let current = app.history.current();
        // A different day starts at its newest dictation again.
        col()
            .key(format!("feed-{}", app.history.title()))
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(8.0)
            .py(16.0)
            .scroll(ScrollSpec { stick_bottom: true, ..ScrollSpec::default() })
            .overscroll_behavior(OverscrollBehavior::None)
            .child(col().grow(1.0))
            .children(found.iter().take(SHOWN).rev().map(|i| card(app, *i, current == Some(*i), t)))
    };
    parts::page("home").child(feed).child(parts::talk_box(app, "in any app and talk", vec![tidy], t))
}

fn card(app: &Sonor, i: usize, selected: bool, t: &Theme) -> El {
    let said = &app.history.items[i];
    let program = said.app.clone().unwrap_or_default();
    let place = if program.is_empty() { "Unknown app" } else { &program };
    let one_day = matches!(app.history.filter, Filter::Day(_)) && !app.history.searching();
    let when = if one_day { said.time.clone() } else { format!("{} {}", said.day_title(today()), said.time) };
    let copy = if app.is_copied(&row_key(i)) { "Copied" } else { "Copy" };
    let mut buttons = Vec::new();
    if selected {
        let confirming = app.history.confirming;
        let label = if confirming { "Press again to delete" } else { "Delete" };
        buttons.push(parts::quiet("delete", label, confirming, t).on_press(|app: &mut Sonor| delete_current(app)));
    }
    buttons.push(parts::quiet(format!("copy-{i}"), copy, true, t).on_press(move |app: &mut Sonor, tx: &mut Tx| copy_one(app, i, tx)));
    row()
        .key(row_key(i))
        .w_full()
        .shrink_by(0.0)
        .gap(13.0)
        .pl(15.0)
        .pr(8.0)
        .pt(12.0)
        .pb(7.0)
        .radius(12.0)
        .fill(t.card)
        .border(1.0, if selected { t.edge } else { t.card_edge })
        .role("option")
        .checked(selected)
        .label(said.text.clone())
        .on_press(move |app: &mut Sonor, tx: &mut Tx| copy_one(app, i, tx))
        .child(app_tile_sized(&program, 26.0))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(text(said.text.clone()).font(theme::READING).color(t.ink).wrap().text_wrap(TextWrap::Pretty).pr(8.0))
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(el_grow(text(format!("{place}, {when}")).font(theme::SMALL).color(t.soft).truncate()))
                        .children(buttons),
                ),
        )
}

fn el_grow(child: El) -> El {
    col().grow(1.0).min_w(0.0).child(child)
}

fn copy_one(app: &mut Sonor, i: usize, tx: &mut Tx) {
    if let Some(text) = app.history.items.get(i).map(|said| said.text.clone()) {
        app.history.select(i);
        app.copy(&row_key(i), text, tx);
    }
}

/// The first press asks, the second deletes. The word count stays in your stats.
fn delete_current(app: &mut Sonor) {
    let Some(i) = app.history.current() else { return };
    if !app.history.confirming {
        app.history.select(i);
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
                tx.scroll_into_view(row_key(i));
            }
            true
        }
        Key::Enter => {
            if let Some(i) = app.history.current() {
                copy_one(app, i, tx);
            }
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
    fn days_and_programs_are_counted() {
        let item = |ts_unix, app: &str| HistoryItem { ts_unix, text: "Hi".into(), app: Some(app.into()), words: 1 };
        let mut history = History::default();
        let (now, day) = (1_700_050_000, 86_400);
        history.set(vec![item(now, "Slack"), item(now - day, "Code.exe"), item(now - day, "Code.exe")]);
        let newest = history.items[0].day;
        let days: Vec<_> = history.days(newest).into_iter().map(|(_, name, count)| (name, count)).collect();
        assert_eq!(days, [("Today".to_string(), 1), ("Yesterday".to_string(), 2)]);
        assert_eq!(history.programs(), [("VS Code".to_string(), 2), ("Slack".to_string(), 1)]);

        assert_eq!(history.matches(), [0], "a new dictation shows its own day");
        history.show(Filter::Program("VS Code".into()));
        assert_eq!(history.matches(), [1, 2]);
    }

    #[test]
    fn arrows_stop_at_both_ends() {
        let mut history = history(&["a", "b"]);
        // The newest is at the bottom, so Up goes to the older one.
        let steps = [false, false, true, true].map(|down| history.step(down));
        assert_eq!(steps, [Some(1), Some(1), Some(0), Some(0)]);
    }
}
