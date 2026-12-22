use super::*;
use crate::app::{Phase, Tab, on_key, view};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "sonor-notes-test-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).expect("temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn window(app: Sonor) -> Runtime<Sonor> {
    let mut rt = Runtime::new(app, view, theme::WINDOW, Env { system_dark: false, scale: 1.0 });
    rt.on_key = Some(on_key);
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<Sonor>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

fn key(rt: &mut Runtime<Sonor>, key: Key) {
    rt.key(KeyEvent { key, mods: Mods::default() });
    rt.frame(1.0 / 60.0);
}

fn typed(rt: &mut Runtime<Sonor>, text: &str) {
    for ch in text.chars() {
        key(rt, Key::Text(ch.to_string()));
    }
}

/// Wait for a background save to land.
fn wait_until(done: impl Fn() -> bool) -> bool {
    for _ in 0..200 {
        if done() {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

fn notes_app(path: &std::path::Path) -> Sonor {
    let store = Arc::new(Store::load_from(path.to_path_buf()).unwrap());
    let mut app = Sonor::new(Some(store));
    app.tab = Tab::Notes;
    app
}

#[test]
fn a_note_is_saved_and_loaded_again() {
    let dir = TempDir::new();
    let mut rt = window(notes_app(&dir.path));

    press(&mut rt, "note");
    typed(&mut rt, "Hello world");
    assert_eq!(rt.state.notes.words(), 2);

    let note_file = dir.path.join("note.txt");
    assert!(
        wait_until(|| std::fs::read_to_string(&note_file).ok().as_deref() == Some("Hello world")),
        "the note was not saved"
    );
    let reopened = Store::load_from(dir.path.clone()).unwrap();
    assert_eq!(reopened.note(), "Hello world");

    // A fresh page shows the saved note.
    rt.state.notes = Notes::new(Some(&reopened));
    assert_eq!(rt.state.notes.text.text, "Hello world");
    assert_eq!(rt.state.notes.text.focus, "Hello world".len());
}

#[test]
fn an_older_save_never_overwrites_a_newer_one() {
    let dir = TempDir::new();
    let store = Store::load_from(dir.path.clone()).unwrap();
    let written = Mutex::new(0);

    save_if_newer(&store, "newer", 5, &written).unwrap();
    save_if_newer(&store, "older", 3, &written).unwrap();
    assert_eq!(store.note(), "newer");
    save_if_newer(&store, "newest", 6, &written).unwrap();
    assert_eq!(store.note(), "newest");
    // The same stamp may save again, for example after a flush.
    save_if_newer(&store, "again", 6, &written).unwrap();
    assert_eq!(store.note(), "again");
}

#[test]
fn changes_take_higher_stamps() {
    let mut notes = Notes::new(None);
    let first = notes.touch();
    notes.confirming = true;
    let second = notes.touch();
    assert!(second > first);
    assert!(!notes.confirming);
    assert_eq!(notes.newest.load(Ordering::SeqCst), second);
}

#[test]
fn dictation_goes_in_at_the_cursor_with_spaces() {
    let mut notes = Notes::new(None);
    notes.preload("Hello world");

    // Between two words.
    notes.text.set_caret(5);
    notes.insert("big");
    assert_eq!(notes.text.text, "Hello big world");
    assert_eq!(notes.text.focus, 9);

    // At the end, no space needed before the full stop.
    notes.text.set_caret(notes.text.text.len());
    notes.insert("today");
    assert_eq!(notes.text.text, "Hello big world today");
    assert_eq!(notes.text.focus, notes.text.text.len());

    // A selection is replaced.
    notes.text.set_caret(0);
    notes.insert("Say");
    assert_eq!(notes.text.text, "Say Hello big world today");

    // Empty text stays empty. Nothing to add.
    notes.insert("   ");
    assert_eq!(notes.text.text, "Say Hello big world today");

    // Before punctuation no space is added.
    let mut notes = Notes::new(None);
    notes.preload("Ready.");
    notes.text.set_caret(5);
    notes.insert("now");
    assert_eq!(notes.text.text, "Ready now.");
}

#[test]
fn dictated_text_lands_on_the_page_and_is_saved() {
    let dir = TempDir::new();
    let mut rt = window(notes_app(&dir.path));
    rt.state.notes.preload("One two");
    rt.state.notes.text.set_caret(3);
    dictated(&mut rt.state, "and more");
    assert_eq!(rt.state.notes.text.text, "One and more two");

    let note_file = dir.path.join("note.txt");
    assert!(wait_until(|| std::fs::read_to_string(&note_file).ok().as_deref() == Some("One and more two")));
}

#[test]
fn clear_asks_twice_and_saves_an_empty_note() {
    let dir = TempDir::new();
    let store = Arc::new(Store::load_from(dir.path.clone()).unwrap());
    store.save_note("Old words").unwrap();
    let mut app = Sonor::new(Some(store));
    app.tab = Tab::Notes;
    let mut rt = window(app);
    assert_eq!(rt.state.notes.text.text, "Old words");

    press(&mut rt, "clear");
    assert_eq!(rt.state.notes.text.text, "Old words", "one press clears nothing");
    press(&mut rt, "clear");
    assert_eq!(rt.state.notes.text.text, "");

    let note_file = dir.path.join("note.txt");
    assert!(wait_until(|| std::fs::read_to_string(&note_file).ok().as_deref() == Some("")));
}

#[test]
fn leaving_the_page_flushes() {
    let dir = TempDir::new();
    let mut rt = window(notes_app(&dir.path));
    press(&mut rt, "note");
    typed(&mut rt, "Bye");
    press(&mut rt, "clear");
    assert!(rt.state.notes.confirming);

    // Going to another page unmounts the note and flushes it.
    press(&mut rt, "Home");
    assert_eq!(rt.state.tab, Tab::Home);
    assert!(!rt.state.notes.confirming);
    let note_file = dir.path.join("note.txt");
    assert!(wait_until(|| std::fs::read_to_string(&note_file).ok().as_deref() == Some("Bye")));
}

#[test]
fn copy_all_copies_and_escape_cancels_clear() {
    let dir = TempDir::new();
    let mut rt = window(notes_app(&dir.path));
    rt.state.notes.preload("Copy me");
    let frame = rt.frame(0.0);
    let _ = frame;
    press(&mut rt, "copy");
    assert!(rt.state.is_copied("notes"));
    press(&mut rt, "clear");
    assert!(rt.state.notes.confirming);
    key(&mut rt, Key::Escape);
    assert!(!rt.state.notes.confirming);
}

#[test]
fn while_listening_the_wave_shows() {
    let dir = TempDir::new();
    let mut app = notes_app(&dir.path);
    app.notes.preload("Still here");
    app.phase = Phase::Listening;
    for i in 0..46 {
        app.wave.push((i as f32 * 0.9).sin().abs());
    }
    let rt = window(app);
    assert!(rt.find("wave").is_some());
    assert!(rt.find("note").is_some(), "the note stays on screen");
    assert!(rt.find("clear").is_none());
}

#[test]
fn looking_at_a_note_never_writes_it_and_clear_can_be_undone() {
    let dir = TempDir::new();
    let mut rt = window(notes_app(&dir.path));
    press(&mut rt, "note");
    // Something else wrote the file. Leaving without typing must not replace it.
    std::fs::write(dir.path.join("note.txt"), "kept").unwrap();
    press(&mut rt, "Home");
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert_eq!(std::fs::read_to_string(dir.path.join("note.txt")).unwrap(), "kept");

    press(&mut rt, "Notes");
    press(&mut rt, "note");
    typed(&mut rt, "Bye");
    press(&mut rt, "clear");
    press(&mut rt, "clear");
    assert_eq!(rt.state.notes.text.text, "");
    rt.state.notes.text.undo();
    assert_eq!(rt.state.notes.text.text, "Bye");
}
