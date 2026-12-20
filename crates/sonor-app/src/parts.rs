//! The building blocks every page shares: a list on the left, details on the
//! right, and the controls that go in them.
#![allow(dead_code)] // The Words, Notes and Settings screens use the rest.

use rune::{El, Key, KeyEvent, OverscrollBehavior, ScrollSpec, TextEdit, Tx, col, el, icon, row, text, text_input};

use crate::app::Sonor;
use crate::icons::SEARCH;
use crate::theme::{self, Theme};

/// A page with a list on the left and details on the right.
pub fn split(left: El, right: El, t: &Theme) -> El {
    row()
        .key("split")
        .w_full()
        .h_full()
        .child(left.w(theme::LIST).h_full().shrink_by(0.0))
        .child(el().w(1.0).h_full().shrink_by(0.0).fill(t.line))
        .child(right.grow(1.0).min_w(0.0).h_full())
}

pub fn line(t: &Theme) -> El {
    el().w_full().h(1.0).shrink_by(0.0).fill(t.line)
}

/// The search field on top of a list.
pub fn search(
    query: &TextEdit,
    hint: &'static str,
    field: impl for<'a> Fn(&'a mut Sonor) -> &'a mut TextEdit + 'static,
    t: &Theme,
) -> El {
    row()
        .key("search")
        .w_full()
        .h(50.0)
        .shrink_by(0.0)
        .px(18.0)
        .gap(10.0)
        .center_y()
        // The field would use the arrows for its own caret, so the list gets them first.
        .on_key_preview(|app: &mut Sonor, event: &KeyEvent, tx: &mut Tx| {
            matches!(event.key, Key::Up | Key::Down) && crate::app::on_key(app, event, tx)
        })
        .child(icon(&SEARCH, 18.0).color(t.soft))
        .child(
            text_input(query, theme::INPUT)
                .key("search-field")
                .single_line()
                .grow(1.0)
                .min_w(0.0)
                .color(t.ink)
                .placeholder(hint, t.soft)
                .label(hint)
                .on_edit(field),
        )
}

/// The part of the left side that scrolls. It stops at its last row.
pub fn list(rows: Vec<El>) -> El {
    col()
        .key("list")
        .role("listbox")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(8.0)
        .pt(6.0)
        .pb(10.0)
        .scroll(ScrollSpec::default())
        .overscroll_behavior(OverscrollBehavior::None)
        .children(rows)
}

pub fn list_title(key: String, title: String, t: &Theme) -> El {
    row().key(key).shrink_by(0.0).px(10.0).pt(12.0).pb(5.0).child(text(title).role("heading").font(theme::SMALL).color(t.soft))
}

/// One row of a list. Add `on_press` to select it. Arrow keys work through the
/// screen's `on_key`, so rows are not separate Tab stops.
pub fn list_row(key: impl Into<String>, selected: bool, tile: El, title: String, meta: String, t: &Theme) -> El {
    let row = row()
        .key(key.into())
        .w_full()
        .h(42.0)
        .shrink_by(0.0)
        .px(10.0)
        .gap(12.0)
        .radius(9.0)
        .center_y()
        .role("option")
        .label(title.clone())
        .checked(selected)
        .child(tile)
        .child(el().grow(1.0).min_w(0.0).child(text(title).font(theme::BODY).color(t.ink).truncate()))
        .child(text(meta).font(theme::SMALL).color(t.soft).truncate().max_w(130.0));
    if selected { row.fill(t.selected) } else { row.hover_fill(t.hover) }
}

/// "Typed in ........ Notepad"
pub fn info(label: &'static str, value: El, t: &Theme) -> El {
    col().key(label).w_full().child(line(t)).child(
        row()
            .w_full()
            .h(38.0)
            .center_y()
            .justify_between()
            .child(text(label).font(theme::BODY).color(t.soft))
            .child(value),
    )
}

/// One setting: its name, an optional short explanation, and its control.
pub fn setting(title: &'static str, help: Option<&'static str>, control: El, t: &Theme) -> El {
    col()
        .key(title)
        .w_full()
        .child(
            row()
                .w_full()
                .min_h(60.0)
                .gap(16.0)
                .center_y()
                .justify_between()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(title).font(theme::BODY).color(t.ink))
                        .children(help.map(|help| text(help).font(theme::SMALL).color(t.soft).wrap())),
                )
                .child(control),
        )
        .child(line(t))
}

/// An on/off switch. Add `on_press`.
pub fn switch(key: &'static str, label: &'static str, on: bool, t: &Theme) -> El {
    button(key, label, t)
        .role("switch")
        .checked(on)
        .size(40.0, 24.0)
        .radius(12.0)
        .padding(3.0)
        .fill(if on { t.on } else { t.selected })
        .child(el().size(18.0, 18.0).radius(9.0).fill(rune::Color::WHITE).offset(if on { 16.0 } else { 0.0 }, 0.0))
}

/// The box around a few choices. Fill it with [`choice`].
pub fn choices(key: &'static str, items: Vec<El>, t: &Theme) -> El {
    row().key(key).shrink_by(0.0).padding(3.0).gap(2.0).radius(9.0).fill(t.field).children(items)
}

/// One choice in [`choices`]. Add `on_press`.
pub fn choice(key: &'static str, label: &'static str, selected: bool, t: &Theme) -> El {
    let (fill, ink) = if selected { (t.selected, t.ink) } else { (rune::Color::TRANSPARENT, t.soft) };
    button(key, label, t)
        .checked(selected)
        .h(28.0)
        .px(11.0)
        .radius(6.5)
        .center()
        .fill(fill)
        .child(text(label).font(theme::MEDIUM).color(ink))
}

/// A button with a quiet background, for the right side of a setting.
pub fn small_button(key: &'static str, label: &'static str, t: &Theme) -> El {
    button(key, label, t)
        .h(32.0)
        .px(12.0)
        .radius(8.0)
        .center()
        .fill(t.field)
        .hover_fill(t.selected)
        .child(text(label).font(theme::BODY).color(t.ink))
}

/// A button in the bar at the bottom. The main one of a page is `strong`.
pub fn action(key: &'static str, label: &'static str, shortcut: Option<&'static str>, strong: bool, t: &Theme) -> El {
    button(key, label, t)
        .h(32.0)
        .pl(11.0)
        .pr(8.0)
        .gap(9.0)
        .radius(8.0)
        .center_y()
        .hover_fill(t.selected)
        .child(text(label).font(theme::MEDIUM).color(if strong { t.ink } else { t.soft }))
        .children(shortcut.map(|shortcut| keycap(shortcut, t)))
}

pub fn keycap(label: &'static str, t: &Theme) -> El {
    row().h(22.0).min_w(22.0).px(6.0).radius(5.5).center().fill(t.selected).child(text(label).font(theme::KEYCAP).color(t.ink))
}

/// What every control shares: name, role, keyboard focus and its ring.
pub fn button(key: &'static str, label: &'static str, t: &Theme) -> El {
    row()
        .key(key)
        .shrink_by(0.0)
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 1.0, t.ink)
}
