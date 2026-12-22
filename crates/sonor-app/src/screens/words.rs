//! Words: spellings Sonor should get right, and shortcuts for text you send often.
//! Every row is edited in place, always by its own position in the list.

use rune::{El, Key, KeyEvent, LiveRegion, OverscrollBehavior, ScrollSpec, TextEdit, Tx, col, icon, row, text, text_input};
use sonor_core::{DictSource, DictionaryEntry, Snippet};

use crate::app::Sonor;
use crate::backend::{Store, lock, unix_now};
use crate::icons;
use crate::parts;
use crate::theme::{self, Theme};

/// Rows drawn at once. Search still looks through everything.
const SHOWN: usize = 200;
/// Room for "Delete?" at the end of a row.
const DELETE: f32 = 72.0;
const SWITCH: f32 = 40.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum WordsTab {
    #[default]
    Spelling,
    Shortcuts,
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    /// What Sonor hears.
    Heard,
    /// What it writes.
    Written,
}

#[derive(Default)]
pub struct Words {
    tab: WordsTab,
    spells: Vec<Spell>,
    snips: Vec<Snip>,
    /// The two fields of the box at the bottom, for each list.
    fresh: [[TextEdit; 2]; 2],
    /// The row whose delete button was pressed once.
    confirming: Option<usize>,
    /// The row being typed in. It stays on screen even when it no longer matches the search.
    editing: Option<usize>,
    next_new: u64,
}

#[derive(Clone)]
struct Spell {
    mishears: TextEdit,
    correct: TextEdit,
    source: DictSource,
    saved: Option<DictionaryEntry>,
}

#[derive(Clone)]
struct Snip {
    id: String,
    trigger: TextEdit,
    expansion: TextEdit,
    enabled: bool,
    created_at: u64,
    saved: Option<Snippet>,
}

impl Spell {
    fn from_store(entry: DictionaryEntry) -> Self {
        Self {
            mishears: TextEdit::new(entry.mishears.join(", ")),
            correct: TextEdit::new(entry.correct.clone()),
            source: entry.source,
            saved: Some(entry),
        }
    }

    fn mishears(&self) -> Vec<String> {
        parse_mishears(&self.mishears.text)
    }

    fn folded(&self) -> String {
        format!("{}\n{}", self.correct.text, self.mishears().join(" ")).to_lowercase()
    }
}

impl Snip {
    fn from_store(snippet: Snippet) -> Self {
        Self {
            id: snippet.id.clone(),
            trigger: TextEdit::new(snippet.trigger.clone()),
            expansion: TextEdit::new(snippet.expansion.clone()),
            enabled: snippet.enabled,
            created_at: snippet.created_at,
            saved: Some(snippet),
        }
    }

    fn folded(&self) -> String {
        format!("{}\n{}", self.trigger.text, self.expansion.text).to_lowercase()
    }
}

fn parse_mishears(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|part| !part.is_empty()).map(str::to_string).collect()
}

fn row_key(index: usize) -> String {
    format!("word-{index}")
}

impl Words {
    /// `store` is `None` in tests and pictures.
    pub fn new(store: Option<&Store>) -> Self {
        let mut words = Self::default();
        if let Some(store) = store {
            words.spells = lock(&store.dictionary).entries.iter().cloned().map(Spell::from_store).collect();
            words.snips = lock(&store.snippets).snippets.iter().cloned().map(Snip::from_store).collect();
        }
        words
    }

    /// The search text or the page changed.
    pub fn settle(&mut self) {
        self.confirming = None;
        self.editing = None;
    }

    fn matches(&self, query: &str) -> Vec<usize> {
        let query = query.trim().to_lowercase();
        let folded: Vec<String> = match self.tab {
            WordsTab::Spelling => self.spells.iter().map(Spell::folded).collect(),
            WordsTab::Shortcuts => self.snips.iter().map(Snip::folded).collect(),
        };
        (0..folded.len()).filter(|i| self.editing == Some(*i) || folded[*i].contains(&query)).collect()
    }

    fn switch_tab(&mut self, tab: WordsTab) {
        self.tab = tab;
        self.settle();
    }

    /// The text of one field. `None` when the row was deleted a moment ago.
    fn field(&mut self, index: usize, side: Side) -> Option<&mut TextEdit> {
        match (self.tab, side) {
            (WordsTab::Spelling, Side::Heard) => self.spells.get_mut(index).map(|spell| &mut spell.mishears),
            (WordsTab::Spelling, Side::Written) => self.spells.get_mut(index).map(|spell| &mut spell.correct),
            (WordsTab::Shortcuts, Side::Heard) => self.snips.get_mut(index).map(|snip| &mut snip.trigger),
            (WordsTab::Shortcuts, Side::Written) => self.snips.get_mut(index).map(|snip| &mut snip.expansion),
        }
    }

    /// Put the box at the bottom on top of the list. Says which field is still missing.
    fn add(&mut self) -> Result<(), Side> {
        let [heard, written] = &self.fresh[self.tab as usize];
        let (heard, written) = (heard.text.trim().to_string(), written.text.trim().to_string());
        // A spelling without a mishearing still fixes capital letters.
        if heard.is_empty() && (self.tab == WordsTab::Shortcuts || written.is_empty()) {
            return Err(Side::Heard);
        }
        if written.is_empty() {
            return Err(Side::Written);
        }
        let (heard, written) = (TextEdit::new(heard), TextEdit::new(written));
        match self.tab {
            WordsTab::Spelling => {
                self.spells.insert(0, Spell { mishears: heard, correct: written, source: DictSource::Manual, saved: None });
            }
            WordsTab::Shortcuts => {
                let id = self.new_snippet_id();
                let snip = Snip { id, trigger: heard, expansion: written, enabled: true, created_at: unix_now(), saved: None };
                self.snips.insert(0, snip);
            }
        }
        self.fresh[self.tab as usize] = Default::default();
        self.settle();
        Ok(())
    }

    fn new_snippet_id(&mut self) -> String {
        loop {
            self.next_new += 1;
            let id = format!("snip_{}_{}", unix_now(), self.next_new);
            if !self.snips.iter().any(|snip| snip.id == id) {
                return id;
            }
        }
    }

    fn dictionary_snapshot(&mut self) -> Vec<DictionaryEntry> {
        let mut entries = Vec::new();
        for spell in &mut self.spells {
            let correct = spell.correct.text.trim();
            if correct.is_empty() {
                if let Some(saved) = &spell.saved {
                    entries.push(saved.clone());
                }
                continue;
            }
            let entry = DictionaryEntry { correct: correct.to_string(), mishears: spell.mishears(), source: spell.source };
            spell.saved = Some(entry.clone());
            entries.push(entry);
        }
        entries
    }

    fn snippet_snapshot(&mut self) -> Vec<Snippet> {
        let mut snippets = Vec::new();
        for snip in &mut self.snips {
            let trigger = snip.trigger.text.trim();
            let expansion = snip.expansion.text.trim();
            if trigger.is_empty() || expansion.is_empty() {
                if let Some(saved) = &snip.saved {
                    snippets.push(saved.clone());
                }
                continue;
            }
            let snippet = Snippet {
                id: snip.id.clone(),
                trigger: trigger.to_string(),
                expansion: expansion.to_string(),
                enabled: snip.enabled,
                created_at: snip.created_at,
            };
            snip.saved = Some(snippet.clone());
            snippets.push(snippet);
        }
        snippets
    }

    /// Fill the page with a few made-up entries for pictures.
    pub fn sample_spelling(&mut self) {
        self.tab = WordsTab::Spelling;
        self.spells = vec![
            Spell::from_store(DictionaryEntry {
                correct: "PyTorch".into(),
                mishears: vec!["pie torch".into()],
                source: DictSource::Manual,
            }),
            Spell::from_store(DictionaryEntry {
                correct: "Sonor".into(),
                mishears: vec!["sonar app".into()],
                source: DictSource::Manual,
            }),
            Spell::from_store(DictionaryEntry {
                correct: "GitHub".into(),
                mishears: vec!["git hub".into(), "get hub".into()],
                source: DictSource::Manual,
            }),
            Spell::from_store(DictionaryEntry {
                correct: "UI".into(),
                mishears: vec!["you eye".into()],
                source: DictSource::Manual,
            }),
        ];
    }

    /// Fill the shortcuts list for pictures. `off` switches the last one off.
    pub fn sample_shortcuts(&mut self, off: bool) {
        self.tab = WordsTab::Shortcuts;
        self.snips = vec![
            Snip::from_store(Snippet {
                id: "sample-email".into(),
                trigger: "my email".into(),
                expansion: "me@example.com".into(),
                enabled: true,
                created_at: 1,
            }),
            Snip::from_store(Snippet {
                id: "sample-sign".into(),
                trigger: "sign off".into(),
                expansion: "Thanks, talk soon.".into(),
                enabled: true,
                created_at: 2,
            }),
            Snip::from_store(Snippet {
                id: "sample-meet".into(),
                trigger: "meeting link".into(),
                expansion: "https://example.com/meet".into(),
                enabled: !off,
                created_at: 3,
            }),
        ];
    }
}

fn save(app: &mut Sonor) {
    match app.words.tab {
        WordsTab::Spelling => {
            let entries = app.words.dictionary_snapshot();
            app.save("Couldn't save your words.", move |store| store.edit_dictionary(move |saved| saved.entries = entries));
        }
        WordsTab::Shortcuts => {
            let snippets = app.words.snippet_snapshot();
            app.save("Couldn't save your shortcuts.", move |store| store.edit_snippets(move |saved| saved.snippets = snippets));
        }
    }
}

fn add(app: &mut Sonor, tx: &mut Tx) {
    match app.words.add() {
        Ok(()) => {
            save(app);
            // A search could hide the new row.
            app.history.query = TextEdit::new("");
            tx.announce("Added", LiveRegion::Polite);
            tx.scroll_into_view(row_key(0));
            tx.focus("new-heard", false);
        }
        Err(Side::Heard) => tx.focus("new-heard", true),
        Err(Side::Written) => tx.focus("new-written", true),
    }
}

/// The first press asks, the second deletes.
fn delete(app: &mut Sonor, index: usize) {
    let words = &mut app.words;
    if words.confirming != Some(index) {
        words.confirming = Some(index);
        return;
    }
    match words.tab {
        WordsTab::Spelling if index < words.spells.len() => drop(words.spells.remove(index)),
        WordsTab::Shortcuts if index < words.snips.len() => drop(words.snips.remove(index)),
        _ => return,
    }
    words.settle();
    save(app);
}

fn toggle_shortcut(app: &mut Sonor, index: usize) {
    if let Some(snip) = app.words.snips.get_mut(index) {
        snip.enabled = !snip.enabled;
        save(app);
    }
}

/// What the two columns are called.
fn names(tab: WordsTab) -> [&'static str; 2] {
    match tab {
        WordsTab::Spelling => ["Sonor hears", "It writes"],
        WordsTab::Shortcuts => ["You say", "It pastes"],
    }
}

pub fn view(app: &Sonor, t: &Theme) -> El {
    let words = &app.words;
    let tab = |key: &'static str, label: &'static str, tab: WordsTab| {
        let active = words.tab == tab;
        let button = parts::button(key, label, t)
            .h(30.0)
            .px(13.0)
            .radius(8.0)
            .center()
            .checked(active)
            .on_press(move |app: &mut Sonor| app.words.switch_tab(tab))
            .child(text(label).font(theme::MEDIUM).color(if active { t.ink } else { t.soft }));
        if active { button.fill(t.selected) } else { button.hover_fill(t.hover) }
    };
    let found = words.matches(&app.history.query.text);
    let [heard, written] = names(words.tab);
    let heading = |label: &'static str| col().grow(1.0).w(0.0).px(11.0).child(text(label).font(theme::SMALL).color(t.soft));
    let mut headings = row().key("headings").w_full().shrink_by(0.0).pt(14.0).pb(4.0).gap(8.0).child(heading(heard)).child(heading(written));
    if words.tab == WordsTab::Shortcuts {
        headings = headings.child(col().w(SWITCH));
    }
    let list = if found.is_empty() {
        let empty = match words.tab {
            WordsTab::Spelling if words.spells.is_empty() => "Add names and terms Sonor gets wrong.",
            WordsTab::Shortcuts if words.snips.is_empty() => "Say a short name and Sonor pastes the whole text.",
            _ => "Nothing matches. Try a shorter word.",
        };
        col().key("words-empty").w_full().grow(1.0).center().child(text(empty).font(theme::BODY).color(t.soft))
    } else {
        col()
            .key(if words.tab == WordsTab::Spelling { "spellings" } else { "shortcut-list" })
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(6.0)
            .pb(12.0)
            .scroll(ScrollSpec::default())
            .overscroll_behavior(OverscrollBehavior::None)
            .children(found.into_iter().take(SHOWN).map(|i| entry(words, i, t)))
    };
    parts::page("words")
        .child(
            row()
                .key("words-tabs")
                .shrink_by(0.0)
                .pt(14.0)
                .gap(2.0)
                .child(tab("spelling", "Spellings", WordsTab::Spelling))
                .child(tab("shortcuts", "Shortcuts", WordsTab::Shortcuts)),
        )
        .child(headings.child(col().w(DELETE)))
        .child(list)
        .child(add_box(words, t))
}

fn field(edit: &TextEdit, key: String, label: &'static str, t: &Theme) -> El {
    text_input(edit, theme::BODY)
        .key(key)
        .label(label)
        .grow(1.0)
        .w(0.0)
        .min_h(38.0)
        .px(11.0)
        .py(9.0)
        .radius(9.0)
        .color(t.ink)
        .focus_ring(2.0, 0.0, t.edge)
}

fn entry(words: &Words, i: usize, t: &Theme) -> El {
    let [heard_name, written_name] = names(words.tab);
    let (heard, written, enabled) = match words.tab {
        WordsTab::Spelling => (&words.spells[i].mishears, &words.spells[i].correct, None),
        WordsTab::Shortcuts => (&words.snips[i].trigger, &words.snips[i].expansion, Some(words.snips[i].enabled)),
    };
    let cell = |edit: &TextEdit, key: &str, label, side| {
        field(edit, format!("{key}-{i}"), label, t)
            .fill(t.card)
            .border(1.0, t.card_edge)
            .on_edit(move |app: &mut Sonor| {
                // The spare field only takes a key press that arrives after its row was deleted.
                let spare = app.words.tab as usize;
                if app.words.field(i, side).is_none() {
                    return &mut app.words.fresh[spare][0];
                }
                app.words.field(i, side).expect("checked above")
            })
            .on_input_change(move |app: &mut Sonor, _: &mut Tx| {
                app.words.editing = Some(i);
                app.words.confirming = None;
                save(app);
            })
    };
    let written = cell(written, "written", written_name, Side::Written);
    let mut line = row()
        .key(row_key(i))
        .w_full()
        .shrink_by(0.0)
        .gap(8.0)
        .center_y()
        .child(cell(heard, "heard", heard_name, Side::Heard).single_line())
        // A shortcut's text may have several lines.
        .child(if enabled.is_some() { written.return_inserts_newline(true) } else { written.single_line() });
    if let Some(on) = enabled {
        line = line.child(
            parts::switch(format!("on-{i}"), "Use this shortcut", on, t)
                .on_press(move |app: &mut Sonor| toggle_shortcut(app, i)),
        );
    }
    let delete_button = if words.confirming == Some(i) {
        parts::quiet(format!("delete-{i}"), "Delete?", true, t)
    } else {
        parts::button(format!("delete-{i}"), "Delete", t)
            .size(32.0, 32.0)
            .radius(8.0)
            .center()
            .hover_fill(t.selected)
            .child(icon(&icons::CLOSE, 16.0).color(t.soft))
    };
    line.child(row().w(DELETE).shrink_by(0.0).justify_end().child(delete_button.on_press(move |app: &mut Sonor| delete(app, i))))
}

fn add_box(words: &Words, t: &Theme) -> El {
    let at = words.tab as usize;
    let [first, second] = match words.tab {
        WordsTab::Spelling => ["When Sonor hears", "It writes"],
        WordsTab::Shortcuts => ["When you say", "It pastes"],
    };
    let cell = |side: usize, key: &str, label: &'static str| {
        field(&words.fresh[at][side], key.into(), label, t)
            .single_line()
            .placeholder(label, t.soft)
            .on_edit(move |app: &mut Sonor| &mut app.words.fresh[app.words.tab as usize][side])
            .on_key_preview(|app: &mut Sonor, event: &KeyEvent, tx: &mut Tx| {
                let enter = event.key == Key::Enter;
                if enter {
                    add(app, tx);
                }
                enter
            })
    };
    row()
        .key("add-box")
        .w_full()
        .shrink_by(0.0)
        .h(56.0)
        .pl(6.0)
        .pr(10.0)
        .gap(6.0)
        .center_y()
        .radius(14.0)
        .fill(t.card)
        .border(1.0, t.edge)
        .child(cell(0, "new-heard", first))
        .child(col().w(1.0).h(24.0).fill(t.edge))
        .child(cell(1, "new-written", second))
        .child(
            parts::button("add", "Add", t)
                .h(36.0)
                .px(16.0)
                .radius(10.0)
                .center()
                .fill(t.ink)
                .on_press(add)
                .child(text("Add").font(theme::STRONG).color(t.dark)),
        )
}

/// Keys no field used. True when this page used the key.
pub fn on_key(app: &mut Sonor, event: &KeyEvent, _: &mut Tx) -> bool {
    event.key == Key::Escape && app.words.confirming.take().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    use crate::app::{Sonor, Tab};

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("sonor-words-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("snippets.json"), r#"{"snippets":[]}"#).unwrap();
        dir
    }

    fn store_in(dir: &Path) -> Arc<Store> {
        Arc::new(Store::load_from(dir.to_path_buf()).unwrap())
    }

    fn window(app: Sonor) -> Runtime<Sonor> {
        let mut rt = Runtime::new(app, crate::app::view, theme::WINDOW, Env { system_dark: false, scale: 1.0 });
        rt.on_key = Some(crate::app::on_key);
        rt.frame(0.0);
        rt
    }

    fn words_window(store: Arc<Store>) -> Runtime<Sonor> {
        let mut app = Sonor::new(Some(store));
        app.tab = Tab::Words;
        window(app)
    }

    fn press(rt: &mut Runtime<Sonor>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("{key} is on screen"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    fn type_into(rt: &mut Runtime<Sonor>, field: &str, text: &str) {
        press(rt, field);
        rt.key(KeyEvent { key: Key::Command('a'), mods: Mods::CMD });
        rt.frame(1.0 / 60.0);
        rt.key(KeyEvent { key: Key::Text(text.into()), mods: Mods::default() });
        rt.frame(1.0 / 60.0);
    }

    fn wait_for(mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(3) {
            if done() {
                return;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        panic!("the save did not appear on disk");
    }

    fn stored_spells(dir: &Path) -> Vec<DictionaryEntry> {
        let store = Store::load_from(dir.to_path_buf()).unwrap();
        lock(&store.dictionary).entries.clone()
    }

    fn stored_snips(dir: &Path) -> Vec<Snippet> {
        let store = Store::load_from(dir.to_path_buf()).unwrap();
        lock(&store.snippets).snippets.clone()
    }

    fn spell(correct: &str, mishears: &[&str]) -> DictionaryEntry {
        DictionaryEntry {
            correct: correct.into(),
            mishears: mishears.iter().map(|part| part.to_string()).collect(),
            source: DictSource::Manual,
        }
    }

    fn snip(id: &str, trigger: &str, expansion: &str, enabled: bool) -> Snippet {
        Snippet { id: id.into(), trigger: trigger.into(), expansion: expansion.into(), enabled, created_at: 1 }
    }

    #[test]
    fn adding_a_word_saves_it_and_loads_again() {
        let dir = temp_dir("add");
        let mut rt = words_window(store_in(&dir));
        type_into(&mut rt, "new-heard", "pie torch");
        press(&mut rt, "add");
        assert!(rt.state.words.spells.is_empty(), "half an entry is not added");
        type_into(&mut rt, "new-written", "PyTorch");
        rt.key(KeyEvent { key: Key::Enter, mods: Mods::default() });
        rt.frame(1.0 / 60.0);
        wait_for(|| stored_spells(&dir) == [spell("PyTorch", &["pie torch"])]);
        assert!(rt.state.words.fresh[0].iter().all(|edit| edit.text.is_empty()), "the box is empty again");

        let reopened = words_window(store_in(&dir));
        assert_eq!(reopened.state.words.spells[0].correct.text, "PyTorch");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn changing_a_found_word_never_touches_another_one() {
        let dir = temp_dir("search-edit");
        let store = store_in(&dir);
        let mut github = spell("GitHub", &["git hub", "get hub"]);
        github.source = DictSource::Auto;
        store.edit_dictionary(|saved| saved.entries = vec![spell("PyTorch", &["pie torch"]), github]).unwrap();
        let mut rt = words_window(store);
        type_into(&mut rt, "search-field", "hub");
        assert_eq!(rt.state.tab, Tab::Words, "searching stays on this page");
        assert!(rt.find("word-1").is_some() && rt.find("word-0").is_none());

        // The new text no longer matches the search in either field.
        type_into(&mut rt, "written-1", "Forge");
        type_into(&mut rt, "heard-1", "forge");
        type_into(&mut rt, "written-1", "Gitea");
        wait_for(|| stored_spells(&dir).get(1).is_some_and(|entry| entry.correct == "Gitea"));
        let saved = stored_spells(&dir);
        assert_eq!(saved[0], spell("PyTorch", &["pie torch"]), "the other word is as it was");
        assert_eq!((saved.len(), saved[1].source), (2, DictSource::Auto));

        type_into(&mut rt, "search-field", "zzz");
        assert!(rt.find("words-empty").is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn delete_asks_twice_and_removes_that_row() {
        let dir = temp_dir("delete");
        let store = store_in(&dir);
        store.edit_dictionary(|saved| saved.entries = ["One", "Two", "Three"].map(|word| spell(word, &[])).into()).unwrap();
        let mut rt = words_window(store);
        press(&mut rt, "delete-0");
        press(&mut rt, "delete-1");
        assert_eq!(rt.state.words.spells.len(), 3, "one press on each row deletes nothing");
        press(&mut rt, "delete-1");
        wait_for(|| stored_spells(&dir) == [spell("One", &[]), spell("Three", &[])]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn switching_lists_keeps_unsaved_typing() {
        let dir = temp_dir("switch");
        let mut rt = words_window(store_in(&dir));
        type_into(&mut rt, "new-heard", "half");
        press(&mut rt, "shortcuts");
        assert_eq!(rt.state.words.fresh[1][0].text, "");
        press(&mut rt, "spelling");
        assert_eq!(rt.state.words.fresh[0][0].text, "half");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn shortcuts_switch_off_and_keep_their_line_breaks() {
        let dir = temp_dir("shortcut");
        let store = store_in(&dir);
        store.edit_snippets(|saved| saved.snippets = vec![snip("one", "sign off", "Thanks,\nSam", true)]).unwrap();
        let mut rt = words_window(store);
        press(&mut rt, "shortcuts");
        press(&mut rt, "on-0");
        wait_for(|| stored_snips(&dir) == [snip("one", "sign off", "Thanks,\nSam", false)]);
        type_into(&mut rt, "heard-0", "my name");
        wait_for(|| stored_snips(&dir) == [snip("one", "my name", "Thanks,\nSam", false)]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
