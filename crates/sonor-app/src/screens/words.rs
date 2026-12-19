use rune::{El, col, text};

use crate::app::Sonor;
use crate::theme::{self, Theme};

pub fn view(_: &Sonor, t: &Theme) -> El {
    col().w_full().px(theme::SIDE).pt(12.0).child(text("Your words").font(theme::H1).color(t.ink))
}
