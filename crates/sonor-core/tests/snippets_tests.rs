use sonor_core::{Snippet, SnippetStore};
use std::path::PathBuf;

fn snippet(id: &str, trigger: &str, expansion: &str) -> Snippet {
    Snippet {
        id: id.to_string(),
        trigger: trigger.to_string(),
        expansion: expansion.to_string(),
        enabled: true,
        created_at: 0,
    }
}

fn store_with(snippets: Vec<Snippet>) -> SnippetStore {
    let mut store = SnippetStore::default();
    for s in snippets {
        store.add_or_update(s);
    }
    store
}

fn temp_path(name: &str) -> PathBuf {
    let mut dir = std::env::temp_dir();
    dir.push(format!("sonor-snippet-test-{}-{}", std::process::id(), name));
    let _ = std::fs::create_dir_all(&dir);
    dir.join("snippets.json")
}

#[test]
fn default_snippets_ship_disabled() {
    let store = SnippetStore::new();
    assert_eq!(store.snippets.len(), 2);
    assert!(store.snippets.iter().all(|s| !s.enabled));
    // With the defaults off, the fake address and link are never typed.
    assert_eq!(store.expand("my email"), "my email");
    assert_eq!(store.expand("my meeting link"), "my meeting link");
}

#[test]
fn enabled_snippet_expands_exact_match() {
    let store = store_with(vec![snippet("e", "my email", "me@example.com")]);
    assert_eq!(store.expand("my email"), "me@example.com");
    assert_eq!(store.expand("  My Email. "), "me@example.com");
}

#[test]
fn turkish_dotted_i_before_a_trigger_does_not_crash_or_cut() {
    let store = store_with(vec![snippet("e", "my email", "me@example.com")]);
    // "İ".to_lowercase() is two chars, so the old code sliced the original text
    // at the wrong place (or on a non-boundary) here.
    assert_eq!(
        store.expand("İstanbul is where my email lives"),
        "İstanbul is where me@example.com lives"
    );
    assert_eq!(store.expand("İİİ my email"), "İİİ me@example.com");
    assert_eq!(store.expand("İ"), "İ");
    assert_eq!(store.expand("İ my email İ"), "İ me@example.com İ");
}

#[test]
fn trigger_with_accented_letters_matches_any_case() {
    let store = store_with(vec![snippet("c", "café address", "12 Main Street")]);
    assert_eq!(store.expand("café address"), "12 Main Street");
    assert_eq!(store.expand("CAFÉ ADDRESS"), "12 Main Street");
    assert_eq!(store.expand("send to Café Address now"), "send to 12 Main Street now");
}

#[test]
fn expands_every_occurrence_not_just_the_first() {
    let store = store_with(vec![snippet("e", "my email", "me@example.com")]);
    assert_eq!(
        store.expand("my email, then my email again"),
        "me@example.com, then me@example.com again"
    );
}

#[test]
fn trigger_inside_a_word_is_not_expanded() {
    let store = store_with(vec![snippet("e", "my email", "me@example.com")]);
    assert_eq!(store.expand("my emails are here"), "my emails are here");
    assert_eq!(store.expand("notmy email"), "notmy email");
    assert_eq!(store.expand("my emailbox"), "my emailbox");
}

#[test]
fn multiple_snippets_expand_in_one_pass() {
    let store = store_with(vec![
        snippet("e", "my email", "me@example.com"),
        snippet("m", "my meeting link", "https://call.example.com/room"),
    ]);
    assert_eq!(
        store.expand("send to my email and my meeting link"),
        "send to me@example.com and https://call.example.com/room"
    );
    // "my meeting link" contains no "my email", and the longer trigger is not
    // swallowed by any shorter one.
    assert_eq!(
        store.expand("My Meeting Link"),
        "https://call.example.com/room"
    );
}

#[test]
fn disabled_snippets_are_ignored() {
    let mut off = snippet("e", "my email", "me@example.com");
    off.enabled = false;
    let store = store_with(vec![off, snippet("s", "sign off", "Best, Sam")]);
    assert_eq!(
        store.expand("my email then sign off"),
        "my email then Best, Sam"
    );
}

#[test]
fn expansion_output_is_not_expanded_again() {
    // One expansion contains another trigger; it must survive untouched.
    let store = store_with(vec![
        snippet("a", "sig", "my email and more"),
        snippet("b", "my email", "me@example.com"),
    ]);
    assert_eq!(store.expand("sig"), "my email and more");
    assert_eq!(store.expand("add sig here"), "add my email and more here");
}

#[test]
fn empty_text_and_empty_trigger_do_not_panic() {
    let store = store_with(vec![snippet("x", "", "boom"), snippet("y", "   ", "boom")]);
    assert_eq!(store.expand(""), "");
    assert_eq!(store.expand("   "), "   ");
    assert_eq!(store.expand("hello"), "hello");
}

#[test]
fn emoji_and_hindi_do_not_panic() {
    let store = store_with(vec![snippet("e", "my email", "me@example.com")]);
    assert_eq!(store.expand("🚀 my email 🚀"), "🚀 me@example.com 🚀");
    assert_eq!(store.expand("नमस्ते my email"), "नमस्ते me@example.com");
}

#[test]
fn existing_user_snippets_are_left_alone_on_load() {
    let path = temp_path("existing");
    let _ = std::fs::remove_file(&path);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }

    let mut saved = SnippetStore::default();
    saved.add_or_update(snippet("mine", "my email", "sam@studio.example"));
    saved
        .add_or_update(snippet("default_meeting", "my meeting link", "https://mine.example/room"));
    saved.save(&path).expect("save snippets");

    let loaded = SnippetStore::load_or_default(&path);
    assert_eq!(loaded.snippets.len(), 2);
    assert_eq!(loaded.expand("my email"), "sam@studio.example");
    assert_eq!(loaded.expand("my meeting link"), "https://mine.example/room");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn fresh_install_writes_disabled_defaults_to_disk() {
    let path = temp_path("fresh");
    let _ = std::fs::remove_file(&path);

    let store = SnippetStore::load_or_default(&path);
    assert!(store.snippets.iter().all(|s| !s.enabled));
    assert!(path.exists(), "default snippets file should be written");

    // A second load reads the same file and keeps the defaults disabled.
    let again = SnippetStore::load_or_default(&path);
    assert!(again.snippets.iter().all(|s| !s.enabled));
    let _ = std::fs::remove_file(&path);
}
