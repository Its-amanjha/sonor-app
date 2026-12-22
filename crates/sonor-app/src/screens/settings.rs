//! Settings: a short list.

use rune::{El, Key, KeyEvent, OverscrollBehavior, ScrollSpec, Tx, col, row, text};
use sonor_core::{CleanupMode, Settings};

use crate::app::Sonor;
use crate::autostart::Autostart;
use crate::backend::{Store, lock};
use crate::parts;
use crate::theme::{self, Theme};

const DEFAULT_MICROPHONE: &str = "Windows default";

pub struct SettingsPage {
    settings: Settings,
    /// Take out "um" and "uh". Off types exactly what was heard.
    pub tidy: bool,
    /// "Delete all history" was pressed once.
    confirming: bool,
    /// The connected microphones, while the list is open.
    microphones: Option<Vec<String>>,
    /// `None` in tests and pictures.
    autostart: Option<Autostart>,
    starts_with_windows: bool,
}

impl SettingsPage {
    /// `store` is `None` in tests and pictures.
    pub fn new(store: Option<&Store>) -> Self {
        let settings = store.map(|store| lock(&store.settings).clone()).unwrap_or_default();
        let tidy = settings.cleanup_mode != CleanupMode::Raw;
        Self { settings, tidy, confirming: false, microphones: None, autostart: None, starts_with_windows: false }
    }

    pub fn use_autostart(&mut self, autostart: Option<Autostart>) {
        self.autostart = autostart;
        self.refresh();
    }

    /// The page opens. Task Manager may have changed "Start with Windows".
    pub fn refresh(&mut self) {
        self.microphones = None;
        self.starts_with_windows = self.autostart.as_ref().is_some_and(Autostart::is_on);
    }

    pub fn show_microphones(&mut self, names: Vec<String>) {
        self.microphones = Some(names);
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
        .child(microphone(page, t))
        .child(parts::setting(
            "Start sound",
            "Two soft notes when Sonor starts to listen.",
            parts::switch("start-sound", "Start sound", page.settings.sound_on_start, t).on_press(toggle_sound),
            t,
        ))
        .child(parts::setting(
            "Start with Windows",
            "Sonor waits next to the clock, without opening its window.",
            parts::switch("autostart", "Start with Windows", page.starts_with_windows, t).on_press(toggle_autostart),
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

/// The microphone in use, and the list to choose another one.
fn microphone(page: &SettingsPage, t: &Theme) -> El {
    let chosen = page.settings.microphone.as_deref();
    let open = page.microphones.is_some();
    let control = parts::button("microphone", "Choose a microphone", t)
        .h(34.0)
        .max_w(300.0)
        .px(14.0)
        .radius(9.0)
        .center()
        .fill(t.selected)
        .hover_fill(t.edge)
        .on_press(toggle_microphones)
        .child(text(if open { "Close" } else { chosen.unwrap_or(DEFAULT_MICROPHONE) }.to_string()).font(theme::MEDIUM).color(t.ink).truncate());
    let list = page.microphones.as_ref().map(|names| {
        let missing = chosen.filter(|name| !names.iter().any(|known| known == name));
        let choice = |i: usize, name: Option<String>, note: &'static str| {
            let selected = name.as_deref() == chosen;
            let label = name.clone().unwrap_or_else(|| DEFAULT_MICROPHONE.into());
            let note = if note.is_empty() && selected { "In use" } else { note };
            let row = parts::button(format!("microphone-{i}"), label.clone(), t)
                .w_full()
                .h(36.0)
                .px(12.0)
                .gap(12.0)
                .radius(8.0)
                .center_y()
                .checked(selected)
                .on_press(move |app: &mut Sonor| choose_microphone(app, name.clone()))
                .child(col().grow(1.0).min_w(0.0).child(text(label).font(theme::BODY).color(t.ink).truncate()))
                .child(text(note).font(theme::SMALL).color(t.soft));
            if selected { row.fill(t.selected) } else { row.hover_fill(t.hover) }
        };
        let names = std::iter::once(None).chain(names.iter().cloned().map(Some)).enumerate();
        col()
            .key("microphones")
            .w_full()
            .pb(12.0)
            .gap(2.0)
            .children(names.map(|(i, name)| choice(i, name, "")))
            .children(missing.map(|name| choice(usize::MAX, Some(name.into()), "Not connected, so Sonor uses the default")))
    });
    parts::setting_with("Microphone", "Used from your next dictation on.", control, list, t)
}

/// Asking Windows for the microphones can take a moment, so the window doesn't wait for it.
fn toggle_microphones(app: &mut Sonor) {
    if app.settings.microphones.take().is_some() {
        return;
    }
    let Some(handle) = app.handle.clone() else { return };
    std::thread::spawn(move || {
        let found = sonor_audio::microphones();
        handle.update(move |app, tx| match found {
            Ok(names) => app.settings.show_microphones(names),
            Err(error) => {
                eprintln!("[sonor] {error:#}");
                app.show_notice("Couldn't find your microphones.".into(), tx);
            }
        });
    });
}

fn choose_microphone(app: &mut Sonor, name: Option<String>) {
    app.settings.microphones = None;
    app.settings.settings.microphone = name.clone();
    if let Some(controls) = &app.controls {
        controls.set_microphone(name.clone());
    }
    app.save("Couldn't save that setting.", move |store| store.edit_settings(move |settings| settings.microphone = name));
}

fn toggle_sound(app: &mut Sonor) {
    let on = !app.settings.settings.sound_on_start;
    app.settings.settings.sound_on_start = on;
    app.save("Couldn't save that setting.", move |store| store.edit_settings(move |settings| settings.sound_on_start = on));
}

fn toggle_autostart(app: &mut Sonor, tx: &mut Tx) {
    let Some(autostart) = &app.settings.autostart else { return };
    let changed = autostart.set(!app.settings.starts_with_windows);
    app.settings.starts_with_windows = autostart.is_on();
    if let Err(error) = changed {
        eprintln!("[sonor] start with Windows: {error}");
        app.show_notice("Windows didn't allow that change.".into(), tx);
    }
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
