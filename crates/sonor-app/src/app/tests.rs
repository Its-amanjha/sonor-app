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
    app.history.set((0..300).map(|_| item(&long, 0)).collect());
    let rt = window(app);
    let [_, feed, _, tall] = rt.presented("feed-Today").unwrap().0;
    let [_, box_top, _, h] = rt.presented("talk-box").unwrap().0;
    assert!(feed + tall <= box_top + 0.5 && box_top + h <= theme::WINDOW.1, "the list ends above the talk box");
    let [x, y, w, h] = rt.presented("said-0").unwrap().0;
    assert!(x + w <= theme::WINDOW.0 - theme::PAD + 0.5 && h > 100.0, "the text wraps inside the page");
    assert!(y + h <= box_top && y + h > box_top - 40.0, "it opens at the newest one");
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
    app.history.set(vec![item("Hello there", 0)]);
    let mut rt = window(app);
    press(&mut rt, "copy-0");
    assert!(rt.state.is_copied("said-0"));
    let until = rt.state.copied.as_ref().unwrap().1;
    assert!(!rt.state.expire(until - 0.1));
    assert!(rt.state.expire(until));
    assert!(!rt.state.is_copied("said-0"));
}

#[test]
fn delete_asks_first() {
    let mut app = Sonor::new(None);
    app.history.set(vec![item("First", 0), item("Second", 0)]);
    let mut rt = window(app);
    press(&mut rt, "delete");
    assert!(rt.find("said-1").is_some(), "one press deletes nothing");
    press(&mut rt, "delete");
    assert!(rt.find("said-0").is_some() && rt.find("said-1").is_none(), "the second press deletes one");
}

#[test]
fn the_keyboard_moves_copies_and_deletes() {
    let mut app = Sonor::new(None);
    app.history.set(vec![item("First", 0), item("Second", 0), item("Third", 0)]);
    let mut rt = window(app);
    // The newest is at the bottom, so Up goes to the one before it.
    key(&mut rt, rune::Key::Up);
    key(&mut rt, rune::Key::Enter);
    assert!(rt.state.is_copied("said-1"), "Enter copies");
    key(&mut rt, rune::Key::Delete);
    key(&mut rt, rune::Key::Delete);
    assert!(rt.find("said-1").is_some() && rt.find("said-2").is_none(), "Delete twice removes one");

    // A clicked card must not take Enter or the arrows for itself.
    press(&mut rt, "said-0");
    key(&mut rt, rune::Key::Up);
    key(&mut rt, rune::Key::Delete);
    key(&mut rt, rune::Key::Delete);
    assert!(rt.find("said-0").is_some() && rt.find("said-1").is_none(), "Third is gone");
    assert_eq!(rt.state.history.shown(), Some("First"));

    // The arrows also work while the search field has the keyboard.
    rt.state.history.set(vec![item("Fish", 0), item("Lunch", 0), item("Fork", 0)]);
    rt.frame(1.0 / 60.0);
    press(&mut rt, "search-field");
    key(&mut rt, rune::Key::Text("f".into()));
    assert!(rt.find("said-1").is_none(), "Lunch has no f");
    key(&mut rt, rune::Key::Up);
    assert_eq!(rt.state.history.shown(), Some("Fork"));
}

#[test]
fn a_waiting_delete_is_forgotten_on_another_page() {
    let mut app = Sonor::new(None);
    app.history.set(vec![item("First", 0), item("Second", 0)]);
    let mut rt = window(app);
    for (page, delete) in [("Home", "delete"), ("Settings", "delete-history")] {
        press(&mut rt, page);
        press(&mut rt, delete);
        press(&mut rt, "Notes");
        press(&mut rt, page);
        press(&mut rt, delete);
        assert_eq!(rt.state.history.shown(), Some("First"), "{page}: this press only asks");
    }
}

#[test]
fn the_side_list_opens_a_program_from_every_page() {
    let mut app = Sonor::new(None);
    let mut other = item("In Slack", 0);
    other.app = Some("Slack".into());
    app.history.set(vec![item("In Notepad", 0), other]);
    let mut rt = window(app);
    press(&mut rt, "Settings");
    press(&mut rt, "app-Slack");
    assert_eq!((rt.state.tab, rt.state.history.shown()), (Tab::Home, Some("In Slack")));
    assert_eq!(rt.state.history.title(), "Slack");
}

#[test]
fn every_page_icon_has_its_name() {
    let rt = window(Sonor::new(None));
    for tab in Tab::ALL {
        let [x, y, w, h] = rt.presented(tab.label()).unwrap().0;
        assert!(x >= 0.0 && x + w <= theme::RAIL && y + h <= theme::WINDOW.1, "{} is on screen", tab.label());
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
