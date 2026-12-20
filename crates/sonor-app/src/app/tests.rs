use super::*;
use rune::{Env, Runtime};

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
    rt.frame(0.0);
    rt
}

fn press(rt: &mut Runtime<Sonor>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is on screen"));
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

#[test]
fn the_dock_stays_at_the_bottom_however_long_the_history_is() {
    let long = "A very long dictation that goes on and on. ".repeat(60);
    let items = (0..300).map(|i| item(&long, i)).collect();
    let mut app = Sonor::new(None);
    app.set_history(items, 1284);
    let rt = window(app);
    let [_, y, _, h] = rt.presented("dock").unwrap().0;
    assert_eq!((y + h, h), (theme::WINDOW.1, 76.0));
    let [_, _, _, list] = rt.presented("list").unwrap().0;
    assert!(list > 100.0, "the list keeps room under a long headline, got {list}");
    for key in ["latest-text", "said"] {
        let [x, _, w, h] = rt.presented(key).unwrap().0;
        assert!(x + w <= theme::WINDOW.0 - theme::SIDE + 0.5, "{key} stays inside the window");
        assert!(h > 60.0, "{key} wraps, got {h} high");
    }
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
    app.set_history(vec![item("Hello there", 1)], 2);
    let mut rt = window(app);
    press(&mut rt, "copy-latest");
    assert!(rt.state.is_copied("latest"));
    let until = rt.state.copied.as_ref().unwrap().1;
    assert!(!rt.state.expire(until - 0.1));
    assert!(rt.state.expire(until));
    assert!(!rt.state.is_copied("latest"));
}

#[test]
fn large_numbers_get_commas() {
    assert_eq!([0, 999, 1284, 1_234_567].map(thousands), ["0", "999", "1,284", "1,234,567"]);
}
