//! The list that stays on the left of every page: search, your days, the programs
//! you talked into, and this week.

use rune::{Current, El, Key, KeyEvent, OverscrollBehavior, ScrollSpec, Tx, col, el, icon, row, text, text_input};

use crate::app::{Sonor, Tab};
use crate::icons::{self, app_tile_sized};
use crate::parts;
use crate::screens::history::{Filter, today};
use crate::theme::{self, Theme};

pub fn view(app: &Sonor, t: &Theme) -> El {
    let title = |key: &'static str, title: &'static str| {
        row().key(key).shrink_by(0.0).px(9.0).pt(14.0).pb(5.0).child(text(title).role("heading").font(theme::SMALL).color(t.soft))
    };
    let mut rows = vec![title("days", "Days")];
    rows.extend(app.history.days(today()).into_iter().map(|(day, name, count)| {
        let image = icon(&icons::DAY, 18.0).color(t.ink);
        entry(app, format!("day-{day}"), image, name, count, Filter::Day(day), t)
    }));
    let programs = app.history.programs();
    if !programs.is_empty() {
        rows.push(title("apps", "Apps"));
    }
    rows.extend(programs.into_iter().map(|(name, count)| {
        entry(app, format!("app-{name}"), app_tile_sized(&name, 20.0), name.clone(), count, Filter::Program(name), t)
    }));
    col()
        .key("side")
        .w(theme::SIDE)
        .h_full()
        .shrink_by(0.0)
        .child(search(app, t))
        .child(
            col()
                .key("side-list")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .px(8.0)
                .pb(8.0)
                .scroll(ScrollSpec::default())
                .overscroll_behavior(OverscrollBehavior::None)
                .children(rows),
        )
        .child(parts::line(t))
        .child(week(app, t))
}

fn search(app: &Sonor, t: &Theme) -> El {
    row()
        .key("search")
        .shrink_by(0.0)
        .h(34.0)
        .mt(8.0)
        .px(17.0)
        .gap(10.0)
        .center_y()
        // The field would use the arrows for its own caret, so the page gets them first.
        .on_key_preview(|app: &mut Sonor, event: &KeyEvent, tx: &mut Tx| {
            matches!(event.key, Key::Up | Key::Down) && crate::app::on_key(app, event, tx)
        })
        .child(icon(&icons::SEARCH, 18.0).color(t.soft))
        .child(
            text_input(&app.history.query, theme::BODY)
                .key("search-field")
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .color(t.ink)
                .placeholder("Search", t.soft)
                .label("Search")
                .on_edit(|app: &mut Sonor| &mut app.history.query)
                // Words has its own list to search. Everywhere else this looks through what you said.
                .on_input_change(|app: &mut Sonor, _: &mut Tx| {
                    app.words.settle();
                    if app.tab != Tab::Words {
                        app.open_tab(Tab::Home);
                    }
                }),
        )
}

fn entry(app: &Sonor, key: String, image: El, name: String, count: usize, filter: Filter, t: &Theme) -> El {
    let active = app.tab == Tab::Home && app.history.query.text.trim().is_empty() && app.history.filter == filter;
    let row = parts::button(key, name.clone(), t)
        .w_full()
        .h(34.0)
        .px(9.0)
        .gap(10.0)
        .radius(8.0)
        .center_y()
        .on_press(move |app: &mut Sonor| {
            app.open_tab(Tab::Home);
            app.history.show(filter.clone());
        })
        .child(image)
        .child(el().grow(1.0).min_w(0.0).child(text(name).font(theme::BODY).color(t.ink).truncate()))
        .child(text(count.to_string()).font(theme::SMALL).color(t.soft));
    if active { row.fill(t.selected).border(1.0, t.edge).current(Current::True) } else { row.hover_fill(t.hover) }
}

/// Words since Monday, and which days had any.
fn week(app: &Sonor, t: &Theme) -> El {
    let days = this_week(app.week, today());
    let words: u32 = days.iter().flatten().sum();
    let unit = if words == 1 { "word" } else { "words" };
    let letters = ["M", "T", "W", "T", "F", "S", "S"].into_iter().zip(days).enumerate().map(|(i, (letter, words))| {
        let used = words.is_some_and(|words| words > 0);
        let is_today = words.is_some() && days.get(i + 1).copied().flatten().is_none();
        let square = row()
            .key(format!("weekday-{i}"))
            .size(24.0, 24.0)
            .radius(7.0)
            .center()
            .fill(if used { t.sun } else { t.selected })
            .child(text(letter).font(theme::LETTER).color(if used { t.on_sun } else { t.soft }));
        if is_today { square.border(2.0, if used { rune::Color::WHITE } else { t.soft }) } else { square }
    });
    col()
        .key("week")
        .w_full()
        .shrink_by(0.0)
        .px(16.0)
        .pt(12.0)
        .pb(14.0)
        .gap(10.0)
        .child(
            row()
                .gap(4.0)
                .child(text(format!("{} {unit}", with_commas(words))).font(theme::STRONG).color(t.ink))
                .child(text("this week").font(theme::BODY).color(t.soft)),
        )
        .child(row().key("weekdays").w_full().justify_between().children(letters))
}

/// Monday to Sunday from the last seven days (today last). Days to come are `None`.
fn this_week(last_seven: [u32; 7], today: i64) -> [Option<u32>; 7] {
    // Day 0, 1 January 1970, was a Thursday.
    let weekday = (today + 3).rem_euclid(7) as usize;
    std::array::from_fn(|i| (i <= weekday).then(|| last_seven[6 - weekday + i]))
}

fn with_commas(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_week_starts_on_monday() {
        // 30 December 2026 is a Wednesday.
        let wednesday = 20_817;
        let days = this_week([1, 2, 3, 4, 5, 6, 7], wednesday);
        assert_eq!(days, [Some(5), Some(6), Some(7), None, None, None, None]);
        assert_eq!(this_week([1, 2, 3, 4, 5, 6, 7], wednesday + 4), [1, 2, 3, 4, 5, 6, 7].map(Some));
    }

    #[test]
    fn large_counts_are_easy_to_read() {
        assert_eq!([7, 1284, 1_000_000].map(with_commas), ["7", "1,284", "1,000,000"]);
    }
}
