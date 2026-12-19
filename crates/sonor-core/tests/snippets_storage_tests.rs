use sonor_core::settings::LoadStatus;
use sonor_core::{Snippet, SnippetStore};
use std::path::{Path, PathBuf};

fn snippet(id: &str, trigger: &str, expansion: &str) -> Snippet {
    Snippet {
        id: id.to_string(),
        trigger: trigger.to_string(),
        expansion: expansion.to_string(),
        enabled: true,
        created_at: 0,
    }
}

fn fresh_dir(name: &str) -> PathBuf {
    let mut dir = std::env::temp_dir();
    dir.push(format!("sonor-snipstore-{}-{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create dir");
    dir
}

fn dir_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("read dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn damaged_snippets_file_is_backed_up_and_reported() {
    let dir = fresh_dir("damaged");
    let path = dir.join("snippets.json");
    let cut = r#"{"snippets": [{"id": "mine", "trigger": "my email"#;
    std::fs::write(&path, cut).unwrap();

    let load = SnippetStore::load_checked(&path);
    assert!(matches!(load.status, LoadStatus::Recovered { .. }));
    // The built-in snippets are the fallback, and they ship disabled.
    assert!(load.store.snippets.iter().all(|s| !s.enabled));
    let warning = load.warning().expect("a warning for the user");
    assert!(warning.contains("snippets.broken.json"), "got: {warning}");

    // The damaged file is untouched and a full copy exists.
    assert_eq!(std::fs::read_to_string(&path).unwrap(), cut);
    assert_eq!(
        std::fs::read_to_string(dir.join("snippets.broken.json")).unwrap(),
        cut
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn load_or_default_does_not_overwrite_a_damaged_snippets_file() {
    let dir = fresh_dir("no-overwrite");
    let path = dir.join("snippets.json");
    let cut = "{ broken";
    std::fs::write(&path, cut).unwrap();

    let store = SnippetStore::load_or_default(&path);
    assert!(store.snippets.iter().all(|s| !s.enabled));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        cut,
        "the damaged file was overwritten by the defaults"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("snippets.broken.json")).unwrap(),
        cut
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_snippets_file_reports_missing_and_fresh_install_writes_defaults() {
    let dir = fresh_dir("missing");
    let path = dir.join("snippets.json");

    let load = SnippetStore::load_checked(&path);
    assert_eq!(load.status, LoadStatus::Missing);
    assert!(load.warning().is_none());
    assert!(!path.exists());

    let store = SnippetStore::load_or_default(&path);
    assert!(store.snippets.iter().all(|s| !s.enabled));
    assert!(path.exists(), "a fresh install writes the default snippets");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snippets_save_is_atomic_and_leaves_no_temp_files() {
    let dir = fresh_dir("atomic");
    let path = dir.join("snippets.json");
    let mut store = SnippetStore::default();
    for i in 0..5 {
        store.add_or_update(snippet(
            &format!("s{}", i),
            &format!("trig {}", i),
            &format!("text {}", i),
        ));
        store.save(&path).unwrap();
    }

    assert_eq!(dir_names(&dir), vec!["snippets.json".to_string()]);
    let load = SnippetStore::load_checked(&path);
    assert!(load.warning().is_none());
    assert_eq!(load.store.snippets.len(), 5);
    assert_eq!(load.store.expand("trig 4"), "text 4");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn snippets_save_keeps_a_damaged_file_until_it_is_backed_up() {
    let dir = fresh_dir("blocked");
    let path = dir.join("snippets.json");
    let original = r#"{"snippets": [{"id": "mine""#;
    std::fs::write(&path, original).unwrap();

    // A folder where the backup should go makes the copy fail.
    let blocked = dir.join("snippets.broken.json");
    std::fs::create_dir(&blocked).unwrap();

    let load = SnippetStore::load_checked(&path);
    match &load.status {
        LoadStatus::Recovered { backup, .. } => assert_eq!(backup, &None),
        other => panic!("unexpected status: {other:?}"),
    }
    assert!(load.warning().unwrap().contains("could not be copied"));

    let store = SnippetStore::default();
    assert!(store.save(&path).is_err());
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        original,
        "the save overwrote a damaged file that has no backup"
    );

    // Free the spot: the next save backs the old file up, then saves.
    std::fs::remove_dir(&blocked).unwrap();
    store.save(&path).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("snippets.broken.json")).unwrap(),
        original
    );
    assert_eq!(SnippetStore::load_checked(&path).status, LoadStatus::Loaded);
    let _ = std::fs::remove_dir_all(&dir);
}
