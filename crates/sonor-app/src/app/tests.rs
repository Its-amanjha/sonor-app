use super::*;
use rune::{Env, Runtime};
use sonor_core::HistoryItem;

fn item(text: &str, minutes_ago: u64) -> HistoryItem {
    HistoryItem {
        ts_unix: crate::backend::unix_now() - minutes_ago * 60,
        text: text.into(),
        app: Some("Notepad".into()),
        words: 3,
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

fn key(rt: &mut Runtime<Sonor>, key: rune::Key) {
    rt.key(rune::KeyEvent { key, mods: rune::Mods::default() });
    rt.frame(1.0 / 60.0);
}

#[test]
fn a_long_history_scrolls_inside_the_window() {
    let long = "A very long dictation that goes on and on. ".repeat(60);
    let mut app = Sonor::new(None);
    app.history.set((0..300).map(|i| item(&long, i)).collect());
    let rt = window(app);
    let [_, y, _, h] = rt.presented("dock").unwrap().0;
    assert_eq!((y + h, h), (theme::WINDOW.1, theme::DOCK));
    let [_, y, w, h] = rt.presented("list").unwrap().0;
    assert!(w <= theme::LIST && y + h <= theme::WINDOW.1 - theme::DOCK, "the list ends above the bar");
    let [x, _, w, h] = rt.presented("said-text").unwrap().0;
    assert!(x + w <= theme::WINDOW.0 - theme::PAD + 0.5 && h > 100.0, "the text wraps inside the window");
}

#[test]
fn every_tab_opens() {
    let mut rt = window(Sonor::new(None));
    for tab in Tab::ALL {
        press(&mut rt, tab.label());
        assert_eq!(rt.state.tab, tab);
    }
}

#[test]
fn copy_says_so_for_a_moment() {
    let mut app = Sonor::new(None);
    app.history.set(vec![item("Hello there", 1)]);
    let mut rt = window(app);
    press(&mut rt, "copy");
    assert!(rt.state.is_copied("history"));
    let until = rt.state.copied.as_ref().unwrap().1;
    assert!(!rt.state.expire(until - 0.1));
    assert!(rt.state.expire(until));
    assert!(!rt.state.is_copied("history"));
}

#[test]
fn delete_asks_first() {
    let mut app = Sonor::new(None);
    app.history.set(vec![item("First", 1), item("Second", 2)]);
    let mut rt = window(app);
    press(&mut rt, "delete");
    assert!(rt.find("said-1").is_some(), "one press deletes nothing");
    press(&mut rt, "delete");
    assert!(rt.find("said-0").is_some() && rt.find("said-1").is_none(), "the second press deletes one");
}

#[test]
fn the_keyboard_moves_copies_and_deletes() {
    let mut app = Sonor::new(None);
    app.history.set(vec![item("First", 1), item("Second", 2), item("Third", 3)]);
    let mut rt = window(app);
    let shown = |rt: &mut Runtime<Sonor>| rt.state.is_copied("history");
    key(&mut rt, rune::Key::Down);
    key(&mut rt, rune::Key::Enter);
    assert!(shown(&mut rt), "Enter copies");
    key(&mut rt, rune::Key::Delete);
    key(&mut rt, rune::Key::Delete);
    assert!(rt.find("said-1").is_some() && rt.find("said-2").is_none(), "Delete twice removes one");

    // A clicked row must not take Enter or the arrows for itself.
    press(&mut rt, "said-0");
    key(&mut rt, rune::Key::Down);
    key(&mut rt, rune::Key::Enter);
    key(&mut rt, rune::Key::Delete);
    key(&mut rt, rune::Key::Delete);
    assert!(rt.find("said-0").is_some() && rt.find("said-1").is_none(), "Third is gone");
    assert_eq!(rt.state.history.shown(), Some("First"));

    // The arrows also work while the search field has the keyboard.
    press(&mut rt, "search-field");
    rt.state.history.set(vec![item("Fish", 1), item("Lunch", 2), item("Fork", 3)]);
    key(&mut rt, rune::Key::Text("f".into()));
    assert!(rt.find("said-1").is_none(), "Lunch has no f");
    key(&mut rt, rune::Key::Down);
    assert_eq!(rt.state.history.shown(), Some("Fork"));
}

#[test]
fn a_waiting_delete_is_forgotten_on_another_page() {
    let mut app = Sonor::new(None);
    app.history.set(vec![item("First", 1), item("Second", 2)]);
    let mut rt = window(app);
    for (page, delete) in [("History", "delete"), ("Settings", "delete-history")] {
        press(&mut rt, page);
        if page == "Settings" {
            press(&mut rt, "category-general");
        }
        press(&mut rt, delete);
        press(&mut rt, "Notes");
        press(&mut rt, page);
        press(&mut rt, delete);
        assert_eq!(rt.state.history.shown(), Some("First"), "{page}: this press only asks");
    }
}

#[test]
fn saves_land_in_the_order_they_were_made() {
    let dir = std::env::temp_dir().join(format!("sonor-save-order-{}", std::process::id()));
    let app = Sonor::new(Some(Arc::new(Store::load_from(dir.clone()).unwrap())));
    let order = Arc::new(std::sync::Mutex::new(Vec::new()));
    let (done, finished) = mpsc::channel();
    for i in 0..20u64 {
        let (order, done) = (order.clone(), done.clone());
        app.save("", move |_| {
            std::thread::sleep(Duration::from_millis(20 - i));
            order.lock().unwrap().push(i);
            done.send(()).map_err(|error| error.to_string())
        });
    }
    (0..20).for_each(|_| finished.recv_timeout(Duration::from_secs(5)).unwrap());
    assert_eq!(*order.lock().unwrap(), (0..20).collect::<Vec<_>>());
    std::fs::remove_dir_all(dir).unwrap();
}
