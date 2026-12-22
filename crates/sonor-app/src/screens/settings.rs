//! Settings: a short list.

use rune::{El, Key, KeyEvent, OverscrollBehavior, ScrollSpec, Tx, row};
use sonor_core::{CleanupMode, Settings};

use crate::app::Sonor;
use crate::backend::{Store, lock};
use crate::parts;
use crate::theme::Theme;

pub struct SettingsPage {
    settings: Settings,
    /// Take out "um" and "uh". Off types exactly what was heard.
    pub tidy: bool,
    /// "Delete all history" was pressed once.
    confirming: bool,
}

impl SettingsPage {
    /// `store` is `None` in tests and pictures.
    pub fn new(store: Option<&Store>) -> Self {
        let settings = store.map(|store| lock(&store.settings).clone()).unwrap_or_default();
        let tidy = settings.cleanup_mode != CleanupMode::Raw;
        Self { settings, tidy, confirming: false }
    }

    pub fn forget_delete(&mut self) {
        self.confirming = false;
    }

    /// "Delete all history" was pressed once.
    pub fn ask_delete(&mut self) {
        self.confirming = true;
    }
}

pub fn view(app: &Sonor, t: &Theme) -> El {
    let page = &app.settings;
    let delete = if page.confirming { "Press again to delete" } else { "Delete" };
    parts::page("settings")
        .pt(4.0)
        .scroll(ScrollSpec::default())
        .overscroll_behavior(OverscrollBehavior::None)
        .child(parts::setting(
            "Hold to talk",
            "Let go and Sonor types it where your cursor is.",
            row().gap(4.0).child(parts::keycap("Ctrl", t)).child(parts::keycap("Alt", t)),
            t,
        ))
        .child(parts::setting(
            "Tidy up what I say",
            "Takes out \"um\" and \"uh\". Your other words stay as you said them.",
            parts::switch("tidy", "Tidy up what I say", page.tidy, t)
                .on_press(|app: &mut Sonor| set_tidy(app, !app.settings.tidy)),
            t,
        ))
        .child(parts::setting(
            "Keep history",
            "Saved only on this PC. Turn it off to keep counts without the text.",
            parts::switch("keep-history", "Keep history", page.settings.keep_history, t).on_press(toggle_keep),
            t,
        ))
        .child(parts::setting(
            "Delete all history",
            "Removes everything you said from this PC. Your word counts stay.",
            parts::small_button("delete-history", delete, t).on_press(delete_history),
            t,
        ))
}

pub fn set_tidy(app: &mut Sonor, on: bool) {
    let mode = if on { CleanupMode::RulesOnly } else { CleanupMode::Raw };
    app.settings.tidy = on;
    app.settings.settings.cleanup_mode = mode;
    app.save("Couldn't save that setting.", move |store| store.edit_settings(move |settings| settings.cleanup_mode = mode));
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

/// Keys no field used. True when this page used the key.
pub fn on_key(app: &mut Sonor, event: &KeyEvent, _: &mut Tx) -> bool {
    let cancel = event.key == Key::Escape && app.settings.confirming;
    app.settings.confirming &= !cancel;
    cancel
}

#[cfg(test)]
#[path = "settings/tests.rs"]
mod tests;
