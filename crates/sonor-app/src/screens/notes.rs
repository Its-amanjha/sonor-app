use rune::{El, KeyEvent, Tx, row, text};

use crate::app::Sonor;
use crate::backend::Store;
use crate::theme::{self, Theme};

#[derive(Default)]
pub struct Notes;

impl Notes {
    /// `store` is `None` in tests and pictures.
    pub fn new(_store: Option<&Store>) -> Self {
        Self
    }
}

pub fn view(_: &Sonor, t: &Theme) -> El {
    row().w_full().h_full().center().child(text("This page is being built.").font(theme::BODY).color(t.soft))
}

/// Buttons for the right end of the bar at the bottom.
pub fn actions(_: &Sonor, _: &Theme) -> Vec<El> {
    Vec::new()
}

/// Keys no field used. True when this page used the key.
pub fn on_key(_: &mut Sonor, _: &KeyEvent, _: &mut Tx) -> bool {
    false
}

/// Text dictated while this page was in front.
pub fn dictated(_: &mut Sonor, _text: &str) {}
