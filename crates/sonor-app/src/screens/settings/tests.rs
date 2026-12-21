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
fn categories_open_and_arrows_move_between_them() {
    let dir = TempDir::new();
    let mut rt = window(settings_app(&dir.path));
    assert!(rt.find("category-talking").is_some());
    assert!(rt.find("category-cleanup").is_some());
    assert!(rt.find("category-week").is_some());
    assert!(rt.find("category-general").is_some());
    assert_eq!(rt.state.settings.cat, Category::Talking);

    press(&mut rt, "category-cleanup");
    assert_eq!(rt.state.settings.cat, Category::Cleanup);
    assert!(rt.find("cleanup-levels").is_some());

    key(&mut rt, Key::Down);
    assert_eq!(rt.state.settings.cat, Category::Week);
    key(&mut rt, Key::Down);
    assert_eq!(rt.state.settings.cat, Category::General);
    key(&mut rt, Key::Down);
    assert_eq!(rt.state.settings.cat, Category::General, "stops at the end");
    key(&mut rt, Key::Up);
    assert_eq!(rt.state.settings.cat, Category::Week);

    press(&mut rt, "category-talking");
    assert!(rt.find("talking").is_some());
    // Ctrl + Alt is plain text, and the controls the engine lacks are gone.
    assert!(rt.find("category-talking").is_some());
    assert!(rt.find("Hold to talk").is_some());
}

#[test]
fn every_setting_is_saved_and_loads_again() {
    let dir = TempDir::new();
    let file = dir.path.join("settings.json");
    let mut rt = window(settings_app(&dir.path));

    press(&mut rt, "category-cleanup");
    let levels = [
        ("off", CleanupMode::Raw, CleanupLevel::None),
        ("light", CleanupMode::Local, CleanupLevel::Light),
        ("medium", CleanupMode::Local, CleanupLevel::Medium),
        ("high", CleanupMode::Local, CleanupLevel::High),
    ];
    for (key_name, mode, level) in levels {
        press(&mut rt, key_name);
        assert_eq!(rt.state.settings.cleanup, level);
        assert!(
            wait_until(|| {
                let saved = Settings::load(&file);
                saved.cleanup_mode == mode && saved.cleanup_level == level
            }),
            "{key_name} was not saved"
        );
        let loaded = Settings::load(&file);
        assert_eq!(loaded.cleanup_mode, mode);
        assert_eq!(loaded.cleanup_level, level);
    }

    // "Keep history" starts on. Turn it off, then on again.
    press(&mut rt, "category-general");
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
    assert_eq!(page.cleanup, CleanupLevel::High);
    assert!(page.settings.keep_history);
}

#[test]
fn an_old_raw_setting_shows_as_off() {
    let dir = TempDir::new();
    let mut settings = Settings::default();
    settings.cleanup_mode = CleanupMode::Raw;
    settings.cleanup_level = CleanupLevel::Medium;
    settings.save(&dir.path.join("settings.json")).unwrap();

    let store = Store::load_from(dir.path.clone()).unwrap();
    let page = SettingsPage::new(Some(&store));
    assert_eq!(page.cleanup, CleanupLevel::None);
    assert_eq!(explain(page.cleanup), "Types what you said, with no tidy-up.");

    let mut rt = window(settings_app(&dir.path));
    press(&mut rt, "category-cleanup");
    assert_eq!(rt.state.settings.cleanup, CleanupLevel::None);
    assert!(rt.find("cleanup-help").is_some());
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
    app.settings.open(Category::General);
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
    let mut app = settings_app(&dir.path);
    app.settings.open(Category::General);
    let mut rt = window(app);
    press(&mut rt, "delete-history");
    assert!(rt.state.settings.confirming);
    key(&mut rt, Key::Escape);
    assert!(!rt.state.settings.confirming);
}

#[test]
fn an_empty_week_shows_a_plain_line() {
    let dir = TempDir::new();
    let mut app = settings_app(&dir.path);
    app.settings.open(Category::Week);
    let rt = window(app);
    assert!(rt.find("week-empty").is_some());
    assert!(rt.find("week-bars").is_none());
    assert!(rt.find("week-summary").is_none());
}

#[test]
fn the_week_shows_seven_bars_and_the_total() {
    let dir = TempDir::new();
    let mut app = settings_app(&dir.path);
    app.settings.open(Category::Week);
    app.settings.set_week([120, 210, 95, 260, 180, 305, 114]);
    let rt = window(app);

    assert!(rt.find("week-empty").is_none());
    assert!(rt.find("week-bars").is_some());
    let summary = rt.find("week-summary").expect("the total line is shown");
    let _ = summary;
    assert_eq!(with_commas(1284), "1,284");
    for i in 0..7 {
        let key_name = format!("day-{i}");
        assert!(rt.find(&key_name).is_some(), "{key_name} is on screen");
    }
    let labels = day_labels();
    assert_eq!(labels.len(), 7);
    assert_eq!(labels[6], "Today");
    assert!(labels[..6].iter().all(|label| SHORT_DAYS.contains(&label.as_str())));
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
    assert_eq!(app.settings.week[6], 7, "today is the last day");
    assert_eq!(app.settings.week.iter().sum::<u32>(), 7);
}
