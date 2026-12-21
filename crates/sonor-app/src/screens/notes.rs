//! Notes: one full-width writing area. Dictation lands at the cursor. The note
//! is saved half a second after the last change, and again when you leave.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rune::{El, Key, KeyEvent, OverscrollBehavior, ScrollSpec, TextEdit, Tx, col, text, text_input};
use sonor_core::stats::count_words;

use crate::app::{Phase, Sonor};
use crate::backend::{Store, lock};
use crate::parts;
use crate::theme::{self, Theme};

/// Save this long after the last change.
const SAVE_AFTER: Duration = Duration::from_millis(500);

pub struct Notes {
    text: TextEdit,
    /// Goes up with every change. The newest change wins.
    edit: Arc<AtomicU64>,
    /// The newest change that waits to be saved.
    newest: Arc<AtomicU64>,
    /// The change that is on disk now.
    written: Arc<Mutex<u64>>,
    /// "Clear" was pressed once and waits for the second press.
    confirming: bool,
}

impl Notes {
    /// `store` is `None` in tests and pictures.
    pub fn new(store: Option<&Store>) -> Self {
        let saved = store.map(Store::note).unwrap_or_default();
        let mut text = TextEdit::new(saved.clone());
        text.set_caret(saved.len());
        Self {
            text,
            edit: Arc::new(AtomicU64::new(0)),
            newest: Arc::new(AtomicU64::new(0)),
            written: Arc::new(Mutex::new(0)),
            confirming: false,
        }
    }

    /// Text for pictures: shown as the saved note.
    pub fn preload(&mut self, text: &str) {
        self.text = TextEdit::new(text);
        self.text.set_caret(text.len());
    }

    /// "Clear" was pressed once.
    pub fn ask_clear(&mut self) {
        self.confirming = true;
    }

    pub fn words(&self) -> u32 {
        count_words(&self.text.text)
    }

    /// Put dictated `spoken` text at the cursor with sensible spaces around it.
    pub fn insert(&mut self, spoken: &str) {
        let spoken = spoken.trim();
        if spoken.is_empty() {
            return;
        }
        let (start, end) = self.text.range();
        let before = self.text.text[..start].chars().next_back();
        let after = self.text.text[end..].chars().next();
        let mut add = String::new();
        if before.is_some_and(|c| !c.is_whitespace()) {
            add.push(' ');
        }
        add.push_str(spoken);
        if after.is_some_and(|c| !c.is_whitespace() && !matches!(c, '.' | ',' | '!' | '?' | ';' | ':' | ')')) {
            add.push(' ');
        }
        self.text.insert(&add);
    }

    /// Count a change and return its stamp. Further changes get higher stamps.
    fn touch(&mut self) -> u64 {
        let stamp = self.edit.fetch_add(1, Ordering::SeqCst) + 1;
        self.newest.store(stamp, Ordering::SeqCst);
        self.confirming = false;
        stamp
    }

    /// Save the note now, as change `stamp`.
    fn save(&self, app: &Sonor, stamp: u64) {
        let text = self.text.text.clone();
        let written = self.written.clone();
        app.save("Couldn't save your note.", move |store| save_if_newer(store, &text, stamp, &written));
    }

    /// Save half a second after the last change. A newer change cancels this save.
    fn save_later(&self, app: &Sonor, stamp: u64) {
        if app.store.is_none() {
            return;
        }
        let Some(handle) = app.handle.clone() else {
            // No window handle (tests, pictures): save at once.
            self.save(app, stamp);
            return;
        };
        let newest = self.newest.clone();
        std::thread::spawn(move || {
            std::thread::sleep(SAVE_AFTER);
            if newest.load(Ordering::SeqCst) == stamp {
                handle.update(move |app, _| app.notes.save(app, stamp));
            }
        });
    }
}

/// Save `text` as the note when `stamp` is not older than the saved one.
/// An older save must never overwrite a newer one.
fn save_if_newer(store: &Store, text: &str, stamp: u64, written: &Mutex<u64>) -> std::io::Result<()> {
    let mut written = lock(written);
    if stamp < *written {
        return Ok(());
    }
    store.save_note(text)?;
    *written = stamp;
    Ok(())
}

/// A change happened: save it soon.
fn changed(app: &mut Sonor) {
    let stamp = app.notes.touch();
    app.notes.save_later(app, stamp);
}

/// Save now when something is not saved yet, for example when the user leaves the page.
fn flush(app: &mut Sonor) {
    app.notes.confirming = false;
    let stamp = app.notes.newest.load(Ordering::SeqCst);
    if stamp > *lock(&app.notes.written) {
        app.notes.save(app, stamp);
    }
}

fn listening(app: &Sonor, t: &Theme) -> El {
    col()
        .key("listening")
        .w_full()
        .h_full()
        .center()
        .gap(20.0)
        .child(app.wave.view(100.0, 46, t.live))
        .child(text("Listening. Let go when you are done.").font(theme::INPUT).color(t.ink))
}

pub fn view(app: &Sonor, t: &Theme) -> El {
    if app.phase == Phase::Listening {
        return listening(app, t);
    }
    let field = text_input(&app.notes.text, theme::NOTE)
        .key("note")
        .label("Notes")
        .w_full()
        .shrink_by(0.0)
        .px(theme::PAD)
        .py(24.0)
        .color(t.ink)
        .placeholder("Hold Ctrl + Alt and talk, or type here.", t.soft)
        .return_inserts_newline(true)
        .reveal_caret_on_focus(true)
        .focus_ring(2.0, 1.0, t.ink)
        .on_edit(|app: &mut Sonor| &mut app.notes.text)
        .on_input_change(|app: &mut Sonor, _: &mut Tx| changed(app))
        .on_focus_change(|app: &mut Sonor, focused: bool, _: &mut Tx| {
            if !focused {
                flush(app);
            }
        })
        .on_unmount(|app: &mut Sonor, _: &mut Tx| flush(app));
    col()
        .key("note-page")
        .w_full()
        .h_full()
        .child(
            col()
                .key("note-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .overscroll_behavior(OverscrollBehavior::None)
                .on_press(|_: &mut Sonor, tx: &mut Tx| tx.focus("note", false))
                .child(field),
        )
}

/// Buttons for the right end of the bar at the bottom.
pub fn actions(app: &Sonor, t: &Theme) -> Vec<El> {
    if app.phase == Phase::Listening {
        return Vec::new();
    }
    let words = app.notes.words();
    let unit = if words == 1 { "word" } else { "words" };
    let count = text(format!("{words} {unit}")).font(theme::BODY).color(t.soft).pr(8.0);
    let clear = if app.notes.confirming { "Press again to clear" } else { "Clear" };
    let copy = if app.is_copied("notes") { "Copied" } else { "Copy all" };
    vec![
        count,
        parts::action("clear", clear, None, app.notes.confirming, t).on_press(clear_note),
        parts::action("copy", copy, None, true, t).on_press(copy_all),
    ]
}

/// The first press asks, the second clears the note.
fn clear_note(app: &mut Sonor) {
    if !app.notes.confirming {
        app.notes.ask_clear();
        return;
    }
    // Ctrl + Z brings the note back.
    app.notes.text.replace_text_recorded("");
    changed(app);
}

fn copy_all(app: &mut Sonor, tx: &mut Tx) {
    let note = app.notes.text.text.clone();
    app.copy("notes", note, tx);
}

/// Keys no field used. True when this page used the key.
pub fn on_key(app: &mut Sonor, event: &KeyEvent, _: &mut Tx) -> bool {
    match event.key {
        Key::Escape if app.notes.confirming => {
            app.notes.confirming = false;
            true
        }
        _ => false,
    }
}

/// Text dictated while this page was in front.
pub fn dictated(app: &mut Sonor, text: &str) {
    if text.trim().is_empty() {
        return;
    }
    app.notes.insert(text);
    changed(app);
}

#[cfg(test)]
#[path = "notes/tests.rs"]
mod tests;
