use super::*;
use crate::app::{Tab, on_key, view};
use rune::{Env, Key, KeyEvent, Mods, Runtime};
use sonor_core::StatsStore;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "sonor-settings-page-test-{}-{}",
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
    let mut rt = Runtime::new(app, view, crate::theme::WINDOW, Env { system_dark: false, scale: 1.0 });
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

fn settings_app(path: &std::path::Path) -> Sonor {
    let store = Arc::new(Store::load_from(path.to_path_buf()).unwrap());
    let mut app = Sonor::new(Some(store));
    app.tab = Tab::Settings;
    app
}

#[test]
fn every_setting_is_saved_and_loads_again() {
    let dir = TempDir::new();
    let file = dir.path.join("settings.json");
    let mut rt = window(settings_app(&dir.path));

    assert!(rt.state.settings.tidy, "starts on");
    for (on, mode) in [(false, CleanupMode::Raw), (true, CleanupMode::RulesOnly)] {
        press(&mut rt, "tidy");
        assert_eq!(rt.state.settings.tidy, on);
        assert!(wait_until(|| Settings::load(&file).cleanup_mode == mode), "{mode:?} was not saved");
    }

    // "Keep history" starts on. Turn it off, then on again.
    assert!(rt.state.settings.settings.keep_history);
    press(&mut rt, "keep-history");
    assert!(!rt.state.settings.settings.keep_history);
    assert!(wait_until(|| !Settings::load(&file).keep_history));
    press(&mut rt, "keep-history");
    assert!(rt.state.settings.settings.keep_history);
    assert!(wait_until(|| Settings::load(&file).keep_history));

    // The saved file loads into a new page with the same choices.
    let store = Store::load_from(dir.path.clone()).unwrap();
    let page = SettingsPage::new(Some(&store));
    assert!(page.tidy);
    assert!(page.settings.keep_history);
}

#[test]
fn an_old_raw_setting_shows_as_off() {
    let dir = TempDir::new();
    let mut settings = Settings::default();
    settings.cleanup_mode = CleanupMode::Raw;
    settings.save(&dir.path.join("settings.json")).unwrap();

    let store = Store::load_from(dir.path.clone()).unwrap();
    let page = SettingsPage::new(Some(&store));
    assert!(!page.tidy);

    let rt = window(settings_app(&dir.path));
    assert!(!rt.state.settings.tidy);
}

#[test]
fn delete_all_history_asks_twice_and_empties_history_and_store() {
    let dir = TempDir::new();
    let now = crate::backend::unix_now();
    let stats = format!(
        r#"{{"sessions":[{{"ts_unix":{now},"words":3,"duration_ms":1500,"chars":11,"text":"Hello there","app":"Notepad.exe"}}]}}"#
    );
    std::fs::write(dir.path.join("stats.json"), stats).unwrap();

    let mut app = settings_app(&dir.path);
    let store = app.store.clone().unwrap();
    app.history.set(store.history());
    assert_eq!(app.history.shown(), Some("Hello there"));
    let mut rt = window(app);

    // First press asks. Nothing is deleted.
    press(&mut rt, "delete-history");
    assert!(rt.state.settings.confirming);
    assert_eq!(rt.state.history.shown(), Some("Hello there"));
    assert!(StatsStore::load(&dir.path.join("stats.json")).has_history());

    // Second press deletes everything and empties the History page.
    press(&mut rt, "delete-history");
    assert!(!rt.state.settings.confirming);
    assert_eq!(rt.state.history.shown(), None);
    let stats_file = dir.path.join("stats.json");
    assert!(
        wait_until(|| !StatsStore::load(&stats_file).has_history()),
        "the history was not deleted"
    );
    let raw = std::fs::read_to_string(&stats_file).unwrap();
    assert!(!raw.contains("Hello there"));

    let reopened = Store::load_from(dir.path.clone()).unwrap();
    assert!(reopened.history().is_empty());
    // The word count stays in the stats.
    assert_eq!(reopened.words_by_day().iter().sum::<u32>(), 3);
}

#[test]
fn escape_cancels_delete_all_history() {
    let dir = TempDir::new();
    let app = settings_app(&dir.path);
    let mut rt = window(app);
    press(&mut rt, "delete-history");
    assert!(rt.state.settings.confirming);
    key(&mut rt, Key::Escape);
    assert!(!rt.state.settings.confirming);
}

#[test]
fn the_week_comes_from_the_stats() {
    let dir = TempDir::new();
    let now = crate::backend::unix_now();
    let stats = format!(
        r#"{{"sessions":[{{"ts_unix":{now},"words":7,"duration_ms":1000,"chars":10,"text":"","app":null}}]}}"#
    );
    std::fs::write(dir.path.join("stats.json"), stats).unwrap();

    let app = settings_app(&dir.path);
    assert_eq!(app.week[6], 7, "today is the last day");
    assert_eq!(app.week.iter().sum::<u32>(), 7);
}

#[test]
fn a_microphone_is_chosen_saved_and_shown_when_it_is_missing() {
    let dir = TempDir::new();
    let file = dir.path.join("settings.json");
    let mut app = settings_app(&dir.path);
    app.settings.show_microphones(vec!["Desk".into(), "Headset".into()]);
    let mut rt = window(app);
    press(&mut rt, "microphone-2");
    assert!(rt.find("microphones").is_none(), "the list closes");
    assert!(wait_until(|| Settings::load(&file).microphone.as_deref() == Some("Headset")));

    // The headset was unplugged. It stays the choice for when it comes back.
    let mut app = settings_app(&dir.path);
    app.settings.show_microphones(vec!["Desk".into()]);
    let mut rt = window(app);
    assert!(rt.find(&format!("microphone-{}", usize::MAX)).is_some());
    press(&mut rt, "microphone-0");
    assert!(wait_until(|| Settings::load(&file).microphone.is_none()));
}

#[test]
fn the_start_sound_can_be_turned_off() {
    let dir = TempDir::new();
    let file = dir.path.join("settings.json");
    let mut rt = window(settings_app(&dir.path));
    assert!(rt.state.settings.settings.sound_on_start);
    press(&mut rt, "start-sound");
    assert!(wait_until(|| file.exists() && !Settings::load(&file).sound_on_start));
}

#[test]
fn start_with_windows_follows_the_windows_list() {
    let list = crate::autostart::tests::TestList::new("page");
    let mut app = Sonor::new(None);
    app.tab = Tab::Settings;
    app.settings.use_autostart(Some(list.autostart()));
    let mut rt = window(app);
    press(&mut rt, "autostart");
    assert!(rt.state.settings.starts_with_windows && list.autostart().is_on());

    // Switched off somewhere else while another page was open.
    press(&mut rt, "Notes");
    list.autostart().set(false).unwrap();
    press(&mut rt, "Settings");
    assert!(!rt.state.settings.starts_with_windows);
}
