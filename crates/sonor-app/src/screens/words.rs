//! Words: spelling corrections and text shortcuts, on one page.

use std::sync::{Arc, Mutex};

use rune::{El, Key, KeyEvent, OverscrollBehavior, ScrollSpec, TextEdit, Tx, col, row, text, text_input};
use sonor_core::{DictSource, DictionaryEntry, DictionaryStore, Snippet, SnippetStore};

use crate::app::Sonor;
use crate::backend::{Store, unix_now};
use crate::icons;
use crate::parts;
use crate::theme::{self, Theme};

/// Rows drawn at once. Search still looks through everything.
const SHOWN: usize = 200;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum WordsTab {
    #[default]
    Spelling,
    Shortcuts,
}

pub struct Words {
    tab: WordsTab,
    query: TextEdit,
    spells: Vec<Spell>,
    snips: Vec<Snip>,
    selected: usize,
    confirming: bool,
    next_new: u64,
    dict_version: Arc<Mutex<u64>>,
    snip_version: Arc<Mutex<u64>>,
    dict_seq: u64,
    snip_seq: u64,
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

impl Default for Words {
    fn default() -> Self {
        Self {
            tab: WordsTab::Spelling,
            query: TextEdit::new(""),
            spells: Vec::new(),
            snips: Vec::new(),
            selected: 0,
            confirming: false,
            next_new: 0,
            dict_version: Arc::new(Mutex::new(0)),
            snip_version: Arc::new(Mutex::new(0)),
            dict_seq: 0,
            snip_seq: 0,
        }
    }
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

    fn blank() -> Self {
        Self { mishears: TextEdit::new(""), correct: TextEdit::new(""), source: DictSource::Manual, saved: None }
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

    fn blank(id: String) -> Self {
        Self {
            id,
            trigger: TextEdit::new(""),
            expansion: TextEdit::new(""),
            enabled: true,
            created_at: unix_now(),
            saved: None,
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
            let dictionary = crate::backend::lock(&store.dictionary);
            words.spells = dictionary.entries.iter().cloned().map(Spell::from_store).collect();
            let snippets = crate::backend::lock(&store.snippets);
            words.snips = snippets.snippets.iter().cloned().map(Snip::from_store).collect();
        }
        words.selected = 0;
        words
    }

    fn total(&self) -> usize {
        match self.tab {
            WordsTab::Spelling => self.spells.len(),
            WordsTab::Shortcuts => self.snips.len(),
        }
    }

    fn matches(&self) -> Vec<usize> {
        let query = self.query.text.trim().to_lowercase();
        match self.tab {
            WordsTab::Spelling => (0..self.spells.len()).filter(|i| self.spells[*i].folded().contains(&query)).collect(),
            WordsTab::Shortcuts => (0..self.snips.len()).filter(|i| self.snips[*i].folded().contains(&query)).collect(),
        }
    }

    /// The entry shown on the right: the selected one, or the first match.
    fn current(&self) -> Option<usize> {
        let found = self.matches();
        found.iter().find(|i| **i == self.selected).or(found.first()).copied()
    }

    fn step(&mut self, down: bool) -> Option<usize> {
        let found = self.matches();
        let at = found.iter().position(|i| Some(*i) == self.current())?;
        let next = if down { (at + 1).min(found.len() - 1) } else { at.saturating_sub(1) };
        let index = found[next];
        self.selected = index;
        self.confirming = false;
        Some(index)
    }

    fn switch_tab(&mut self, tab: WordsTab) {
        if self.tab == tab {
            return;
        }
        self.tab = tab;
        self.selected = 0;
        self.confirming = false;
    }

    fn add_new(&mut self) {
        self.confirming = false;
        self.query.replace_text("");
        self.selected = 0;
        match self.tab {
            WordsTab::Spelling => self.spells.insert(0, Spell::blank()),
            WordsTab::Shortcuts => {
                let id = self.new_snippet_id();
                self.snips.insert(0, Snip::blank(id));
            }
        }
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

    fn remove_current(&mut self) -> bool {
        let Some(i) = self.current() else { return false };
        match self.tab {
            WordsTab::Spelling => {
                self.spells.remove(i);
            }
            WordsTab::Shortcuts => {
                self.snips.remove(i);
            }
        }
        let len = self.total();
        self.selected = i.min(len.saturating_sub(1));
        self.confirming = false;
        true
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
        self.query = TextEdit::new("");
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
        self.selected = 0;
        self.confirming = false;
    }

    /// Fill the shortcuts list for pictures. `off` selects a switched-off shortcut.
    pub fn sample_shortcuts(&mut self, off: bool) {
        self.tab = WordsTab::Shortcuts;
        self.query = TextEdit::new("");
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
        self.selected = if off { 2 } else { 0 };
        self.confirming = false;
    }
}

fn first_edit(app: &mut Sonor) -> &mut TextEdit {
    let index = app.words.current().expect("a current entry while the form is open");
    match app.words.tab {
        WordsTab::Spelling => &mut app.words.spells[index].mishears,
        WordsTab::Shortcuts => &mut app.words.snips[index].trigger,
    }
}

fn second_edit(app: &mut Sonor) -> &mut TextEdit {
    let index = app.words.current().expect("a current entry while the form is open");
    match app.words.tab {
        WordsTab::Spelling => &mut app.words.spells[index].correct,
        WordsTab::Shortcuts => &mut app.words.snips[index].expansion,
    }
}

fn save_spells(app: &mut Sonor) {
    let entries = app.words.dictionary_snapshot();
    app.words.dict_seq += 1;
    let seq = app.words.dict_seq;
    let guard = app.words.dict_version.clone();
    app.save("Couldn't save your words.", move |store| {
        store.edit_dictionary(move |dictionary| replace_dictionary(dictionary, guard.as_ref(), seq, entries))
    });
}

fn save_snips(app: &mut Sonor) {
    let snippets = app.words.snippet_snapshot();
    app.words.snip_seq += 1;
    let seq = app.words.snip_seq;
    let guard = app.words.snip_version.clone();
    app.save("Couldn't save your shortcuts.", move |store| {
        store.edit_snippets(move |store| replace_snippets(store, guard.as_ref(), seq, snippets))
    });
}

fn save_current(app: &mut Sonor) {
    match app.words.tab {
        WordsTab::Spelling => save_spells(app),
        WordsTab::Shortcuts => save_snips(app),
    }
}

fn replace_dictionary(dictionary: &mut DictionaryStore, guard: &Mutex<u64>, seq: u64, entries: Vec<DictionaryEntry>) {
    let mut last = crate::backend::lock(guard);
    if *last >= seq {
        return;
    }
    *last = seq;
    dictionary.entries = entries;
}

fn replace_snippets(store: &mut SnippetStore, guard: &Mutex<u64>, seq: u64, snippets: Vec<Snippet>) {
    let mut last = crate::backend::lock(guard);
    if *last >= seq {
        return;
    }
    *last = seq;
    store.snippets = snippets;
}

fn after_form_change(app: &mut Sonor) {
    save_current(app);
}

fn select_row(app: &mut Sonor, index: usize) {
    app.words.selected = index;
    app.words.confirming = false;
}

fn switch_tab(app: &mut Sonor, tab: WordsTab) {
    app.words.switch_tab(tab);
}

fn add_new(app: &mut Sonor, tx: &mut Tx) {
    app.words.add_new();
    tx.focus("words-first", true);
}

fn delete_current(app: &mut Sonor) {
    if app.words.current().is_none() {
        return;
    }
    if !app.words.confirming {
        app.words.confirming = true;
        return;
    }
    if app.words.remove_current() {
        save_current(app);
    }
}

fn toggle_shortcut(app: &mut Sonor, tx: &mut Tx) {
    if app.words.tab != WordsTab::Shortcuts {
        return;
    }
    if let Some(i) = app.words.current() {
        let snip = &mut app.words.snips[i];
        snip.enabled = !snip.enabled;
        let message = if snip.enabled { "Shortcut on" } else { "Shortcut off" };
        save_snips(app);
        tx.announce(message, rune::LiveRegion::Polite);
    }
}

fn input_base(edit: &TextEdit, label: &'static str, t: &Theme) -> El {
    text_input(edit, theme::INPUT)
        .w_full()
        .radius(9.0)
        .fill(t.field)
        .color(t.ink)
        .label(label)
        .focus_ring(2.0, 1.0, t.ink)
}

fn labelled(label: &'static str, control: El, t: &Theme) -> El {
    col().w_full().gap(7.0).child(text(label).font(theme::BODY).color(t.soft)).child(control)
}

fn arrows(app: &mut Sonor, event: &KeyEvent, tx: &mut Tx) -> bool {
    matches!(event.key, Key::Up | Key::Down) && crate::app::on_key(app, event, tx)
}

pub fn view(app: &Sonor, t: &Theme) -> El {
    let left = col()
        .key("left")
        .child(parts::search(&app.words.query, "Search your words", |app| &mut app.words.query, t))
        .child(parts::line(t))
        .child(
            row().key("words-tabs").w_full().shrink_by(0.0).px(12.0).pt(10.0).pb(2.0).child(
                parts::choices(
                    "words-kind",
                    vec![
                        parts::choice("spelling", "Spelling", app.words.tab == WordsTab::Spelling, t)
                            .on_press(|app: &mut Sonor| switch_tab(app, WordsTab::Spelling)),
                        parts::choice("shortcuts", "Shortcuts", app.words.tab == WordsTab::Shortcuts, t)
                            .on_press(|app: &mut Sonor| switch_tab(app, WordsTab::Shortcuts)),
                    ],
                    t,
                )
                .w_full(),
            ),
        )
        .child(parts::list(rows(app, t)));
    let right = match app.words.current() {
        Some(_) => form(app, t),
        None => empty(app, t),
    };
    parts::split(left, col().key("right").w_full().h_full().child(right), t)
}

fn empty(app: &Sonor, t: &Theme) -> El {
    let message = if app.words.total() == 0 {
        match app.words.tab {
            WordsTab::Spelling => "Add a word to start.",
            WordsTab::Shortcuts => "Add a shortcut to start.",
        }
    } else {
        "Nothing matches. Try a shorter word."
    };
    col().key("words-empty").w_full().h_full().center().child(text(message).font(theme::INPUT).color(t.ink))
}

fn rows(app: &Sonor, t: &Theme) -> Vec<El> {
    let words = &app.words;
    let found = words.matches();
    let current = words.current();
    let mut rows = Vec::new();
    for i in found.iter().copied().take(SHOWN) {
        let selected = current == Some(i);
        let (title, meta) = match words.tab {
            WordsTab::Spelling => {
                let spell = &words.spells[i];
                let title =
                    if spell.correct.text.trim().is_empty() { "New".to_string() } else { spell.correct.text.trim().to_string() };
                (title, spell.mishears().join(", "))
            }
            WordsTab::Shortcuts => {
                let snip = &words.snips[i];
                let title =
                    if snip.expansion.text.trim().is_empty() { "New".to_string() } else { snip.expansion.text.trim().to_string() };
                let trigger = snip.trigger.text.trim();
                let meta = if snip.enabled {
                    trigger.to_string()
                } else if trigger.is_empty() {
                    "Off".to_string()
                } else {
                    format!("Off · {trigger}")
                };
                (title, meta)
            }
        };
        let tile = match words.tab {
            WordsTab::Spelling => icons::tile(&icons::SPELLING, icons::BLUE),
            WordsTab::Shortcuts => icons::tile(&icons::SHORTCUT, icons::ORANGE),
        };
        rows.push(
            parts::list_row(row_key(i), selected, tile, title, meta, t)
                .on_press(move |app: &mut Sonor| select_row(app, i)),
        );
    }
    let note = if words.total() == 0 {
        Some("Nothing here yet. Add one below.")
    } else if found.is_empty() {
        Some("Nothing matches. Try a shorter word.")
    } else if found.len() > SHOWN {
        Some("Search to find older ones.")
    } else {
        None
    };
    rows.extend(note.map(|note| parts::list_title("note".into(), note.into(), t)));
    rows
}

fn form(app: &Sonor, t: &Theme) -> El {
    let words = &app.words;
    let (first_label, second_label) = match words.tab {
        WordsTab::Spelling => ("When Sonor hears", "It writes"),
        WordsTab::Shortcuts => ("When you say", "It pastes"),
    };
    let mut form = col()
        .key("word-form")
        .w_full()
        .h_full()
        .px(theme::PAD)
        .py(26.0)
        .gap(18.0)
        .scroll(ScrollSpec::default())
        .overscroll_behavior(OverscrollBehavior::None);
    match words.tab {
        WordsTab::Spelling => {
            let index = words.current().expect("a current entry in the spelling form");
            let spell = &words.spells[index];
            let first = input_base(&spell.mishears, first_label, t)
                .key("words-first")
                .single_line()
                .h(42.0)
                .px(13.0)
                .on_edit(first_edit)
                .on_key_preview(arrows)
                .on_input_change(|app: &mut Sonor, _| after_form_change(app));
            let second = input_base(&spell.correct, second_label, t)
                .key("words-second")
                .single_line()
                .h(42.0)
                .px(13.0)
                .on_edit(second_edit)
                .on_key_preview(arrows)
                .on_input_change(|app: &mut Sonor, _| after_form_change(app));
            form = form
                .child(labelled(first_label, first, t))
                .child(labelled(second_label, second, t))
                .child(
                    text("Use this for names and terms Sonor gets wrong. Separate several misheard forms with commas.")
                        .font(theme::BODY)
                        .color(t.soft)
                        .wrap(),
                );
        }
        WordsTab::Shortcuts => {
            let index = words.current().expect("a current entry in the shortcut form");
            let snip = &words.snips[index];
            let first = input_base(&snip.trigger, first_label, t)
                .key("words-first")
                .single_line()
                .h(42.0)
                .px(13.0)
                .on_edit(first_edit)
                .on_key_preview(arrows)
                .on_input_change(|app: &mut Sonor, _| after_form_change(app));
            let second = input_base(&snip.expansion, second_label, t)
                .key("words-second")
                .min_h(118.0)
                .padding(12.0)
                .return_inserts_newline(true)
                .on_edit(second_edit)
                .on_input_change(|app: &mut Sonor, _| after_form_change(app));
            let toggle =
                parts::switch("shortcut-on", "Shortcut on", snip.enabled, t).on_press(|app: &mut Sonor, tx: &mut Tx| toggle_shortcut(app, tx));
            form = form
                .child(labelled(first_label, first, t))
                .child(labelled(second_label, second, t))
                .child(parts::setting("Shortcut on", Some("Off shortcuts are skipped."), toggle, t))
                .child(text("Use this for text you send often.").font(theme::BODY).color(t.soft).wrap());
        }
    }
    form
}

pub fn actions(app: &Sonor, t: &Theme) -> Vec<El> {
    let mut actions = Vec::new();
    if app.words.current().is_some() {
        let delete = if app.words.confirming { "Press again to delete" } else { "Delete" };
        actions.push(
            parts::action("delete", delete, None, app.words.confirming, t)
                .on_press(|app: &mut Sonor| delete_current(app)),
        );
    }
    actions.push(parts::action("new", "Add new", None, true, t).on_press(add_new));
    actions
}

pub fn on_key(app: &mut Sonor, event: &KeyEvent, tx: &mut Tx) -> bool {
    match event.key {
        Key::Up | Key::Down => {
            if let Some(i) = app.words.step(event.key == Key::Down) {
                tx.scroll_into_view_in("list", row_key(i));
            }
            true
        }
        Key::Delete if !tx.text_focused() => {
            delete_current(app);
            true
        }
        Key::Escape if app.words.confirming => {
            app.words.confirming = false;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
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
        crate::backend::lock(&store.dictionary).entries.clone()
    }

    fn stored_snips(dir: &Path) -> Vec<Snippet> {
        let store = Store::load_from(dir.to_path_buf()).unwrap();
        crate::backend::lock(&store.snippets).snippets.clone()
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
        let store = store_in(&dir);
        let mut rt = words_window(store);

        press(&mut rt, "new");
        type_into(&mut rt, "words-first", "pie torch");
        std::thread::sleep(Duration::from_millis(120));
        assert!(stored_spells(&dir).is_empty(), "a half-typed entry is not saved");

        type_into(&mut rt, "words-second", "PyTorch");
        wait_for(|| stored_spells(&dir).first().is_some_and(|entry| entry.correct == "PyTorch"));
        let saved = stored_spells(&dir);
        assert_eq!((saved.len(), saved[0].mishears.clone()), (1, vec!["pie torch".to_string()]));

        // A fresh window loads the saved file again.
        let reopened = words_window(store_in(&dir));
        assert_eq!(reopened.state.words.spells[0].correct.text, "PyTorch");
        assert_eq!(reopened.state.words.spells[0].mishears.text, "pie torch");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn renaming_keeps_every_other_field_and_leaves_no_old_entry() {
        let dir = temp_dir("rename");
        let store = store_in(&dir);
        let mut entry = spell("PyTorch", &["pie torch", "pi torch", "pie tortch"]);
        entry.source = DictSource::Auto;
        store.edit_dictionary(|dictionary| dictionary.entries = vec![entry]).unwrap();
        let mut rt = words_window(store);
        assert_eq!(rt.state.words.spells[0].mishears.text, "pie torch, pi torch, pie tortch");

        type_into(&mut rt, "words-first", "pie torch, pi torch, pie tortch, pie torchx");
        type_into(&mut rt, "words-second", "Py Torch");
        wait_for(|| stored_spells(&dir).first().is_some_and(|entry| entry.correct == "Py Torch"));
        let saved = stored_spells(&dir);
        assert_eq!(saved.len(), 1, "the old spelling is gone");
        assert_eq!(saved[0].correct, "Py Torch");
        assert_eq!(
            saved[0].mishears,
            vec!["pie torch".to_string(), "pi torch".to_string(), "pie tortch".to_string(), "pie torchx".to_string()]
        );
        assert_eq!(saved[0].source, DictSource::Auto, "the source is kept");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn delete_asks_twice_and_removes_the_saved_entry() {
        let dir = temp_dir("delete");
        let store = store_in(&dir);
        store.edit_dictionary(|dictionary| dictionary.entries = vec![spell("First", &[]), spell("Second", &[])]).unwrap();
        let mut rt = words_window(store);

        press(&mut rt, "delete");
        assert!(rt.state.words.confirming);
        assert_eq!(rt.state.words.spells.len(), 2, "one press deletes nothing");
        press(&mut rt, "delete");
        assert_eq!(rt.state.words.spells.len(), 1);
        wait_for(|| {
            let saved = stored_spells(&dir);
            saved.len() == 1 && saved[0].correct == "Second"
        });
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn search_filters_by_the_written_word_and_by_a_mishearing() {
        let dir = temp_dir("search");
        let store = store_in(&dir);
        store
            .edit_dictionary(|dictionary| {
                dictionary.entries = vec![spell("PyTorch", &["pie torch"]), spell("GitHub", &["git hub"])];
            })
            .unwrap();
        let mut rt = words_window(store);

        type_into(&mut rt, "search-field", "hub");
        assert!(rt.find("word-1").is_some() && rt.find("word-0").is_none());
        assert_eq!(rt.state.words.current(), Some(1));

        type_into(&mut rt, "search-field", "pie");
        assert!(rt.find("word-0").is_some() && rt.find("word-1").is_none());
        assert_eq!(rt.state.words.current(), Some(0));

        type_into(&mut rt, "search-field", "zzz");
        assert!(rt.find("word-0").is_none() && rt.find("word-1").is_none());
        assert!(rt.find("words-empty").is_some());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn switching_lists_keeps_each_list_and_its_unsaved_typing() {
        let dir = temp_dir("switch");
        let store = store_in(&dir);
        store.edit_snippets(|store| store.snippets = vec![snip("one", "my email", "me@example.com", true)]).unwrap();
        let mut rt = words_window(store);

        press(&mut rt, "new");
        type_into(&mut rt, "words-first", "only half typed");
        assert_eq!(rt.state.words.tab, WordsTab::Spelling);

        press(&mut rt, "shortcuts");
        assert_eq!(rt.state.words.tab, WordsTab::Shortcuts);
        assert!(rt.find("word-0").is_some());
        assert_eq!(rt.state.words.snips[0].trigger.text, "my email");

        press(&mut rt, "spelling");
        assert_eq!(rt.state.words.tab, WordsTab::Spelling);
        assert_eq!(rt.state.words.spells[0].mishears.text, "only half typed", "the typing was kept");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn shortcuts_can_be_switched_off_and_on() {
        let dir = temp_dir("shortcut-switch");
        let store = store_in(&dir);
        store.edit_snippets(|store| store.snippets = vec![snip("one", "my email", "me@example.com", false)]).unwrap();
        let mut rt = words_window(store);
        press(&mut rt, "shortcuts");
        assert!(!rt.state.words.snips[0].enabled);

        press(&mut rt, "shortcut-on");
        assert!(rt.state.words.snips[0].enabled);
        wait_for(|| stored_snips(&dir).first().is_some_and(|snippet| snippet.enabled));

        press(&mut rt, "shortcut-on");
        assert!(!rt.state.words.snips[0].enabled);
        wait_for(|| stored_snips(&dir).first().is_some_and(|snippet| !snippet.enabled));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_later_save_is_not_undone_by_an_earlier_one() {
        let guard = Mutex::new(0);
        let mut dictionary = DictionaryStore::default();
        replace_dictionary(&mut dictionary, &guard, 2, vec![spell("New", &[])]);
        replace_dictionary(&mut dictionary, &guard, 1, vec![spell("Old", &[])]);
        assert_eq!(dictionary.entries[0].correct, "New");

        let mut snippets = SnippetStore::default();
        replace_snippets(&mut snippets, &guard, 4, vec![snip("four", "now", "new", true)]);
        replace_snippets(&mut snippets, &guard, 3, vec![snip("three", "old", "old", true)]);
        assert_eq!(snippets.snippets[0].trigger, "now");
    }
}
