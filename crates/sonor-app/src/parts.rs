//! The building blocks every page shares.

use rune::{Color, El, col, el, row, text};

use crate::app::{Phase, Sonor};
use crate::icons;
use crate::theme::{self, Theme};

pub fn line(t: &Theme) -> El {
    el().w_full().h(1.0).shrink_by(0.0).fill(t.line)
}

/// A page's content with the usual space on both sides.
pub fn page(key: &'static str) -> El {
    col().key(key).w_full().h_full().px(theme::PAD).pb(16.0)
}

/// One setting: its name, a short explanation, and its control.
pub fn setting(title: &'static str, help: &'static str, control: El, t: &Theme) -> El {
    setting_with(title, help, control, None, t)
}

/// Like [`setting`], with something below it, such as a list to choose from.
pub fn setting_with(title: &'static str, help: &'static str, control: El, below: Option<El>, t: &Theme) -> El {
    col()
        .key(title)
        .w_full()
        .shrink_by(0.0)
        .child(
            row()
                .w_full()
                .py(14.0)
                .gap(20.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(text(title).font(theme::BODY).color(t.ink))
                        .child(text(help).font(theme::SMALL).color(t.soft).wrap()),
                )
                .child(control),
        )
        .children(below)
        .child(line(t))
}

/// An on/off switch. Add `on_press`.
pub fn switch(key: impl Into<String>, label: &'static str, on: bool, t: &Theme) -> El {
    button(key, label, t)
        .role("switch")
        .checked(on)
        .size(40.0, 24.0)
        .radius(12.0)
        .padding(3.0)
        .fill(if on { t.on } else { t.off })
        .child(el().size(18.0, 18.0).radius(9.0).fill(Color::WHITE).offset(if on { 16.0 } else { 0.0 }, 0.0))
}

/// A button with a quiet background.
pub fn small_button(key: &'static str, label: &'static str, t: &Theme) -> El {
    button(key, label, t)
        .h(34.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(t.selected)
        .hover_fill(t.edge)
        .child(text(label).font(theme::MEDIUM).color(t.ink))
}

/// A text button without a background.
pub fn quiet(key: impl Into<String>, label: &'static str, strong: bool, t: &Theme) -> El {
    button(key, label, t)
        .h(28.0)
        .px(9.0)
        .radius(7.0)
        .center()
        .hover_fill(t.selected)
        .child(text(label).font(theme::SMALL_MEDIUM).color(if strong { t.ink } else { t.soft }))
}

pub fn keycap(label: &'static str, t: &Theme) -> El {
    row()
        .h(24.0)
        .px(7.0)
        .shrink_by(0.0)
        .radius(6.0)
        .center()
        .fill(t.selected)
        .child(text(label).font(theme::KEYCAP).color(t.ink))
}

/// The box at the bottom of Home and Notes: how to talk, and a button that listens
/// while it is held. `tail` ends the sentence "Hold Ctrl Alt ...".
pub fn talk_box(app: &Sonor, tail: &'static str, extras: Vec<El>, t: &Theme) -> El {
    let live = app.phase == Phase::Listening;
    let say = |words: &'static str, color| text(words).font(theme::INPUT).color(color);
    let hint = match app.phase {
        Phase::Listening => vec![say("Listening. Let go when you are done.", t.ink)],
        Phase::Writing => vec![say("Writing it down", t.ink)],
        Phase::Idle => vec![say("Hold", t.soft), keycap("Ctrl", t), keycap("Alt", t), say(tail, t.soft)],
    };
    let left = if live { vec![app.wave.view(28.0, 56, t.live)] } else { extras };
    let (fill, ink) = if live { (t.live, Color::WHITE) } else { (t.ink, t.dark) };
    let mic = button("talk", "Hold to talk", t)
        .size(40.0, 36.0)
        .radius(10.0)
        .center()
        .fill(fill)
        .on_press(|_: &mut Sonor| {})
        .on_pressing_change(|app: &mut Sonor, down, tx: &mut rune::Tx| app.hold(down, tx))
        .child(rune::icon(&icons::MIC, 20.0).color(ink));
    col()
        .key("talk-box")
        .w_full()
        .h(100.0)
        .shrink_by(0.0)
        .pl(16.0)
        .pr(10.0)
        .pt(13.0)
        .pb(10.0)
        .justify_between()
        .radius(14.0)
        .fill(t.card)
        .border(1.0, if live { t.live } else { t.edge })
        .child(row().key("hint").h(26.0).gap(6.0).center_y().children(hint))
        .child(
            row()
                .key("talk-row")
                .w_full()
                .center_y()
                .justify_between()
                .child(row().key("extras").gap(2.0).ml(if live { 0.0 } else { -9.0 }).center_y().children(left))
                .child(mic),
        )
}

/// What every control shares: name, role, keyboard focus and its ring.
pub fn button(key: impl Into<String>, label: impl Into<String>, t: &Theme) -> El {
    row()
        .key(key.into())
        .shrink_by(0.0)
        .role("button")
        .label(label.into())
        .focusable(true)
        .press_on_return()
        .focus_ring(2.0, 1.0, t.ink)
}
