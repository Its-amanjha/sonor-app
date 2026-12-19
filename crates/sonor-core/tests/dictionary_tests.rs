use sonor_core::{DictSource, DictionaryEntry, DictionaryStore};
use std::path::PathBuf;

fn store_with(pairs: &[(&str, &[&str])]) -> DictionaryStore {
    let mut store = DictionaryStore::default();
    for (correct, mishears) in pairs {
        store.add(
            (*correct).to_string(),
            mishears.iter().map(|m| (*m).to_string()).collect(),
            DictSource::Manual,
        );
    }
    store
}

fn temp_path(name: &str) -> PathBuf {
    let mut dir = std::env::temp_dir();
    dir.push(format!("sonor-dict-test-{}-{}", std::process::id(), name));
    let _ = std::fs::create_dir_all(&dir);
    dir.join("dictionary.json")
}

#[test]
fn empty_store_leaves_text_alone() {
    let store = DictionaryStore::default();
    assert_eq!(store.apply("hello there"), "hello there");
    assert_eq!(store.apply(""), "");
}

#[test]
fn replaces_a_single_word_in_any_case() {
    let store = store_with(&[("Sonor", &["sonar"])]);
    assert_eq!(store.apply("open sonar now"), "open Sonor now");
    assert_eq!(store.apply("open Sonar now"), "open Sonor now");
    assert_eq!(store.apply("open SONAR now"), "open Sonor now");
    assert_eq!(store.apply("Sonar"), "Sonor");
}

#[test]
fn matches_whole_words_only() {
    let store = store_with(&[("Sonor", &["sonar"])]);
    assert_eq!(store.apply("sonarqube is a tool"), "sonarqube is a tool");
    assert_eq!(store.apply("the sonarphone rang"), "the sonarphone rang");
    assert_eq!(store.apply("audio sonar-like"), "audio Sonor-like");
}

#[test]
fn matches_multi_word_mishearings() {
    let store = store_with(&[("PyTorch", &["pie torch"])]);
    assert_eq!(store.apply("I use pie torch daily"), "I use PyTorch daily");
    assert_eq!(store.apply("I use Pie Torch daily"), "I use PyTorch daily");
    assert_eq!(store.apply("PIE TORCH"), "PyTorch");
    // Not a match: only one of the two words is there.
    assert_eq!(store.apply("a pie and a torch"), "a pie and a torch");
}

#[test]
fn longest_match_wins() {
    let store = store_with(&[("PyTorch", &["pie torch"]), ("Pie", &["pie"])]);
    assert_eq!(store.apply("pie torch is fast"), "PyTorch is fast");
    assert_eq!(store.apply("the pie is warm"), "the Pie is warm");
}

#[test]
fn one_replacement_never_triggers_another() {
    // "foo" -> "bar" and "bar" -> "baz". Fixing "foo" must not then turn it into "baz".
    let store = store_with(&[("bar", &["foo"]), ("baz", &["bar"])]);
    assert_eq!(store.apply("foo and bar"), "bar and baz");
}

#[test]
fn punctuation_between_words_is_kept_when_nothing_matches() {
    let store = store_with(&[("PyTorch", &["pie torch"])]);
    assert_eq!(
        store.apply("Pie, torch, and pie torch."),
        "Pie, torch, and PyTorch."
    );
}

#[test]
fn unicode_text_does_not_panic() {
    let store = store_with(&[("PyTorch", &["pie torch"])]);
    assert_eq!(
        store.apply("İstanbul'da pie torch kullanıyorum 🚀"),
        "İstanbul'da PyTorch kullanıyorum 🚀"
    );
    assert_eq!(store.apply("नमस्ते pie torch"), "नमस्ते PyTorch");
}

#[test]
fn saved_dictionary_loads_and_applies() {
    let path = temp_path("roundtrip");
    let _ = std::fs::remove_file(&path);

    let mut store = DictionaryStore::default();
    store.add(
        "PyTorch".to_string(),
        vec!["pie torch".to_string()],
        DictSource::Manual,
    );
    store.save(&path).expect("save dictionary");

    let loaded = DictionaryStore::load(&path);
    assert_eq!(loaded.apply("use pie torch"), "use PyTorch");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn existing_dictionary_json_still_loads() {
    let path = temp_path("legacy");
    let _ = std::fs::remove_file(&path);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Shape written by the current app on disk.
    let legacy = r#"{
  "entries": [
    {
      "correct": "Sonor",
      "mishears": ["sonar", "so nor"],
      "source": "Manual"
    },
    {
      "correct": "Kubernetes",
      "mishears": ["cooper netties"],
      "source": "Auto"
    }
  ]
}"#;
    std::fs::write(&path, legacy).expect("write legacy dictionary");

    let store = DictionaryStore::load(&path);
    assert_eq!(store.entries.len(), 2);
    assert_eq!(store.apply("deploy to cooper netties"), "deploy to Kubernetes");
    assert_eq!(
        store.entries[0],
        DictionaryEntry {
            correct: "Sonor".to_string(),
            mishears: vec!["sonar".to_string(), "so nor".to_string()],
            source: DictSource::Manual,
        }
    );
    let _ = std::fs::remove_file(&path);
}

// --- Round 2: cases reported after testing the first fix ---

#[test]
fn entry_without_mishearings_still_fixes_the_spelling() {
    let store = store_with(&[("PyTorch", &[])]);
    assert_eq!(store.apply("i use pytorch"), "i use PyTorch");
    assert_eq!(store.apply("PYTORCH is fast"), "PyTorch is fast");
    assert_eq!(store.apply("pytorch"), "PyTorch");
    assert_eq!(store.apply("pytorches"), "pytorches");
}

#[test]
fn symbols_in_a_mishearing_must_match() {
    let store = store_with(&[("C Sharp", &["C#"])]);
    // Old code compared word tokens only, so "C#" matched a bare "c".
    assert_eq!(store.apply("plan c is ready"), "plan c is ready");
    assert_eq!(store.apply("I write C# daily"), "I write C Sharp daily");
    assert_eq!(store.apply("the c# job"), "the C Sharp job");
}

#[test]
fn symbols_in_a_mishearing_work_with_multi_word_entries() {
    let store = store_with(&[("Node.js", &["node js"])]);
    assert_eq!(store.apply("run node js now"), "run Node.js now");
}

// --- Round 3: an entry with mishearings also fixes its own spelling ---

#[test]
fn entry_with_mishearings_also_fixes_its_own_spelling() {
    let store = store_with(&[("PyTorch", &["pie torch"])]);
    assert_eq!(store.apply("i use pytorch"), "i use PyTorch");
    assert_eq!(store.apply("pytorch and pie torch"), "PyTorch and PyTorch");
    assert_eq!(store.apply("PYTORCH"), "PyTorch");
}

// --- Round 4: dictionary.json is saved and loaded safely ---

fn dir_names(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .expect("read dir")
        .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn fresh_dir(name: &str) -> PathBuf {
    let path = temp_path(name);
    let dir = path.parent().expect("parent").to_path_buf();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create dir");
    dir
}

#[test]
fn damaged_dictionary_is_backed_up_and_reported() {
    use sonor_core::settings::LoadStatus;

    let dir = fresh_dir("damaged");
    let path = dir.join("dictionary.json");
    let cut = r#"{"entries": [{"correct": "Sonor", "mishears": ["sonar"#;
    std::fs::write(&path, cut).unwrap();

    let load = DictionaryStore::load_checked(&path);
    assert!(matches!(load.status, LoadStatus::Recovered { .. }));
    assert!(load.store.entries.is_empty());
    let warning = load.warning().expect("a warning for the user");
    assert!(warning.contains("dictionary.broken.json"), "got: {warning}");

    // The damaged file is untouched and a full copy exists.
    assert_eq!(std::fs::read_to_string(&path).unwrap(), cut);
    assert_eq!(
        std::fs::read_to_string(dir.join("dictionary.broken.json")).unwrap(),
        cut
    );

    // `load` still works for old callers.
    assert!(DictionaryStore::load(&path).entries.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn missing_dictionary_has_no_warning() {
    use sonor_core::settings::LoadStatus;

    let dir = fresh_dir("missing");
    let path = dir.join("dictionary.json");
    let load = DictionaryStore::load_checked(&path);
    assert_eq!(load.status, LoadStatus::Missing);
    assert!(load.warning().is_none());
    assert!(load.store.entries.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dictionary_save_is_atomic_and_leaves_no_temp_files() {
    use sonor_core::settings::LoadStatus;

    let dir = fresh_dir("atomic");
    let path = dir.join("dictionary.json");
    let mut store = DictionaryStore::default();
    for i in 0..5 {
        store.add(format!("Word{}", i), vec![format!("wurd{}", i)], DictSource::Manual);
        store.save(&path).unwrap();
    }

    assert_eq!(dir_names(&dir), vec!["dictionary.json".to_string()]);
    let load = DictionaryStore::load_checked(&path);
    assert_eq!(load.status, LoadStatus::Loaded);
    assert!(load.warning().is_none());
    assert_eq!(load.store.entries.len(), 5);
    assert_eq!(load.store.apply("wurd4"), "Word4");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dictionary_save_keeps_a_damaged_file_until_it_is_backed_up() {
    use sonor_core::settings::LoadStatus;

    let dir = fresh_dir("blocked");
    let path = dir.join("dictionary.json");
    let original = r#"{"entries": [{"correct": "Sonor""#;
    std::fs::write(&path, original).unwrap();

    // A folder where the backup should go makes the copy fail.
    let blocked = dir.join("dictionary.broken.json");
    std::fs::create_dir(&blocked).unwrap();

    let load = DictionaryStore::load_checked(&path);
    match &load.status {
        LoadStatus::Recovered { backup, .. } => assert_eq!(backup, &None),
        other => panic!("unexpected status: {other:?}"),
    }
    assert!(load.warning().unwrap().contains("could not be copied"));

    let store = DictionaryStore::default();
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
        std::fs::read_to_string(dir.join("dictionary.broken.json")).unwrap(),
        original
    );
    assert_eq!(DictionaryStore::load_checked(&path).status, LoadStatus::Loaded);
    let _ = std::fs::remove_dir_all(&dir);
}
