//! What you said. The latest dictation is the largest thing in the window, and
//! only the list under it scrolls.

use rune::{El, Icon, LocalTime, OverscrollBehavior, ScrollSpec, TextEdit, TextWrap, Tx, col, icon, row, text, text_input};
use sonor_core::HistoryItem;

use crate::app::Sonor;
use crate::theme::{self, Theme};

/// Rows drawn at once. Search still looks through everything.
const SHOWN: usize = 200;
/// Longest text that fits on two lines at the largest size.
const HEADLINE_CHARS: usize = 100;

static SEARCH: Icon = Icon {
    name: "sonor-search", view: 16.0,
    body: r#"<circle cx="7" cy="7" r="4.5" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M10.5 10.5L14 14" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>"#,
};

pub struct History {
    /// Newest first.
    items: Vec<Said>,
    query: TextEdit,
}

struct Said {
    id: String,
    text: String,
    /// Lower case, for search.
    folded: String,
    time: String,
    app: Option<String>,
    day: i64,
    date: String,
}

impl Default for History {
    fn default() -> Self {
        Self { items: Vec::new(), query: TextEdit::new("") }
    }
}

impl History {
    pub fn set(&mut self, items: Vec<HistoryItem>) {
        // Two dictations can share a second, so the position from the oldest is part of the name.
        let count = items.len();
        self.items = items.into_iter().enumerate().map(|(i, item)| Said::new(count - i, item)).collect();
    }

    /// The rows under the headline that match the search.
    fn matches(&self) -> Vec<&Said> {
        let query = self.query.text.trim().to_lowercase();
        self.items.iter().skip(1).filter(|said| said.folded.contains(&query)).collect()
    }
}

impl Said {
    fn new(number: usize, item: HistoryItem) -> Self {
        let at = LocalTime::at(item.ts_unix as i64 * 1000);
        Self {
            id: format!("said-{number}"),
            folded: item.text.to_lowercase(),
            text: item.text,
            time: clock_time(at.hour, at.minute),
            app: item.app.filter(|app| !app.trim().is_empty()),
            day: day_number(&at, item.ts_unix),
            date: format!("{} {}", at.day, MONTHS[(at.month as usize).clamp(1, 12) - 1]),
        }
    }

    fn meta(&self) -> String {
        match &self.app {
            Some(app) => format!("{}, {app}", self.time),
            None => self.time.clone(),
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

fn day_title(said: &Said, today: i64) -> String {
    match today - said.day {
        0 => "Earlier today".into(),
        1 => "Yesterday".into(),
        _ => said.date.clone(),
    }
}

pub fn view(app: &Sonor, t: &Theme) -> El {
    let Some(latest) = app.history.items.first() else {
        return empty(t);
    };
    let today = today();
    let found = app.history.matches();
    let first_title = found.first().map_or_else(|| "Earlier".to_string(), |said| day_title(said, today));

    col()
        .key("history")
        .w_full()
        .h_full()
        .child(headline(app, latest, today, t))
        .child(
            row()
                .key("list-head")
                .w_full()
                .px(theme::SIDE)
                .pt(26.0)
                .pb(8.0)
                .gap(24.0)
                .center_y()
                .justify_between()
                .child(text(first_title.clone()).role("heading").font(theme::BODY_STRONG).color(t.ink))
                .child(search(app, t)),
        )
        .child(list(app, &found, first_title, today, t))
}

fn empty(t: &Theme) -> El {
    col()
        .key("empty")
        .w_full()
        .px(theme::SIDE)
        .pt(12.0)
        .gap(14.0)
        .child(text("Hold Ctrl + Alt, say something, and let go.").role("heading").font(theme::H1).color(t.ink).wrap())
        .child(
            text("Sonor types it where your cursor is, and keeps a copy here.").font(theme::ROW).color(t.soft).wrap(),
        )
}

fn headline(app: &Sonor, latest: &Said, today: i64, t: &Theme) -> El {
    let short = latest.text.chars().count() <= HEADLINE_CHARS && !latest.text.contains('\n');
    let (font, lines) = if short { (theme::H1, 3) } else { (theme::H1_LONG, 5) };
    let when = if latest.day == today { latest.time.clone() } else { format!("{}, {}", latest.date, latest.time) };
    let place = match &latest.app {
        Some(app) => format!("{when}, in {app}"),
        None => when,
    };
    let label = if app.is_copied("latest") { "Copied" } else { "Copy" };
    col()
        .key("latest")
        .w_full()
        .px(theme::SIDE)
        .pt(12.0)
        .gap(14.0)
        .child(
            col().key(latest.id.as_str()).w_full().min_h(80.0).max_w(780.0).child(
                text(latest.text.clone())
                    .key("latest-text")
                    .role("heading")
                    .font(font)
                    .color(t.ink)
                    .wrap()
                    .text_wrap(TextWrap::Pretty)
                    .max_lines(lines)
                    .selectable(true),
            ),
        )
        .child(
            row()
                .key("latest-actions")
                .gap(16.0)
                .center_y()
                .child(
                    t.solid_button("copy-latest", label, |app: &mut Sonor, tx: &mut Tx| {
                        if let Some(latest) = app.history.items.first() {
                            let text = latest.text.clone();
                            app.copy("latest", text, tx);
                        }
                    })
                    .min_w(86.0),
                )
                .child(text(place).key("latest-place").font(theme::BODY).color(t.soft)),
        )
}

fn search(app: &Sonor, t: &Theme) -> El {
    row()
        .key("search")
        .w(260.0)
        .h(40.0)
        .px(12.0)
        .gap(8.0)
        .radius(8.0)
        .center_y()
        .fill(t.field)
        .child(icon(&SEARCH, 16.0).color(t.soft))
        .child(
            text_input(&app.history.query, theme::BODY)
                .key("search-field")
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .color(t.ink)
                .placeholder("Search what you said", t.soft)
                .label("Search what you said")
                .on_edit(|app: &mut Sonor| &mut app.history.query),
        )
}

fn list(app: &Sonor, found: &[&Said], first_title: String, today: i64, t: &Theme) -> El {
    let mut rows = Vec::new();
    let mut title = first_title;
    for said in found.iter().take(SHOWN) {
        let day = day_title(said, today);
        if day != title {
            rows.push(
                row().key(format!("day-{}", said.day)).px(12.0).pt(20.0).pb(8.0)
                    .child(text(day.clone()).role("heading").font(theme::BODY_STRONG).color(t.ink)),
            );
            title = day;
        }
        rows.push(said_row(app, said, t));
    }
    let note = if app.history.items.len() > 1 && found.is_empty() {
        Some("Nothing you said contains that. Try a shorter word.")
    } else if found.len() > SHOWN {
        Some("Search to find older ones.")
    } else {
        None
    };
    rows.extend(note.map(|note| text(note).key("note").font(theme::BODY).color(t.soft).px(12.0).py(16.0)));

    col()
        .key("list")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(theme::SIDE - 12.0)
        .pb(12.0)
        .scroll(ScrollSpec::default())
        .overscroll_behavior(OverscrollBehavior::None)
        .children(rows)
}

fn said_row(app: &Sonor, said: &Said, t: &Theme) -> El {
    let id = said.id.clone();
    let meta = if app.is_copied(&said.id) { "Copied".to_string() } else { said.meta() };
    row()
        .key(said.id.as_str())
        .w_full()
        .px(12.0)
        .py(11.0)
        .gap(28.0)
        .radius(8.0)
        .items_baseline()
        .role("button")
        .label(format!("Copy: {}", said.text))
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, -2.0, t.signal)
        .hover_fill(t.side)
        .on_press(move |app: &mut Sonor, tx: &mut Tx| {
            if let Some(said) = app.history.items.iter().find(|said| said.id == id) {
                let text = said.text.clone();
                app.copy(&id, text, tx);
            }
        })
        .child(
            col().grow(1.0).min_w(0.0).child(
                text(said.text.clone()).key("said").font(theme::ROW).color(t.ink).wrap().max_lines(3),
            ),
        )
        .child(row().w(150.0).justify_end().child(text(meta).font(theme::SMALL).color(t.soft).truncate()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_like_a_clock() {
        assert_eq!(clock_time(0, 5), "12:05 am");
        assert_eq!(clock_time(12, 0), "12:00 pm");
        assert_eq!(clock_time(14, 14), "2:14 pm");
    }

    #[test]
    fn search_ignores_case_and_skips_the_headline() {
        let item = |text: &str| HistoryItem { ts_unix: 1_700_000_000, text: text.into(), app: None, words: 1 };
        let mut history = History::default();
        history.set(vec![item("Fix the paste bug"), item("The PASTE key"), item("Lunch")]);
        history.query = TextEdit::new(" paste ");
        let found: Vec<_> = history.matches().into_iter().map(|said| said.text.as_str()).collect();
        assert_eq!(found, ["The PASTE key"]);
    }
}
