//! User settings, saved safely.
//!
//! Rules:
//! - A save writes a temp file and renames it over the old one, so a crash
//!   cannot leave a half-written `settings.json`.
//! - A file that cannot be read is copied to `<name>.broken.json` before the
//!   defaults are used, and the caller is told through [`SettingsLoad`].
//! - The copy never holds an API key: the value is replaced with `[REDACTED]`.
//! - When the copy cannot be made, the path is marked with
//!   [`mark_needs_backup`]. A later save then retries the copy and returns an
//!   error until the old file is safe.
//! - Every field has a default, so files from older versions still load.
//! - Older versions could store an API key. Sonor no longer reads it, and the
//!   next save leaves it out.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// How a transcript is tidied before it is pasted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CleanupMode {
    /// Keep every word as it was said.
    Raw,
    /// Remove filler words. Files from older versions can name an AI model
    /// here, which Sonor no longer has.
    #[default]
    #[serde(alias = "local", alias = "open_ai", alias = "anthropic")]
    RulesOnly,
}

/// The user's saved settings.
///
/// `#[serde(default)]` on the struct makes every missing field fall back to
/// [`Settings::default`], so older files keep working.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub cleanup_mode: CleanupMode,
    pub sound_on_start: bool,
    /// The name of the chosen microphone. `None` is the Windows default.
    pub microphone: Option<String>,
    /// Keep the dictated text in `stats.json` so the user can see history.
    /// When false, new records keep only counts and totals.
    pub keep_history: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            cleanup_mode: CleanupMode::RulesOnly,
            sound_on_start: true,
            microphone: None,
            keep_history: true,
        }
    }
}

/// Fields that are scrubbed from every damaged-file backup.
const REDACT_FIELDS: &[(&str, &str)] = &[("openai_api_key", "[REDACTED]")];

/// What happened when a file was loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadStatus {
    /// The file was read and parsed.
    Loaded,
    /// No file yet. Defaults are in use.
    Missing,
    /// The file was unreadable. Defaults are in use and the old file was
    /// copied to `backup` when that was possible.
    Recovered {
        backup: Option<PathBuf>,
        reason: String,
    },
}

impl LoadStatus {
    pub fn is_recovered(&self) -> bool {
        matches!(self, LoadStatus::Recovered { .. })
    }
}

/// Result of [`Settings::load_checked`].
#[derive(Debug, Clone)]
pub struct SettingsLoad {
    pub settings: Settings,
    pub status: LoadStatus,
}

impl SettingsLoad {
    /// A short sentence the user can see, or `None` when all is well.
    pub fn warning(&self) -> Option<String> {
        match &self.status {
            LoadStatus::Loaded | LoadStatus::Missing => None,
            LoadStatus::Recovered {
                backup: Some(path),
                reason,
            } => Some(format!(
                "settings.json could not be used ({}). Defaults are in use and the old file was copied to {}.",
                reason,
                path.display()
            )),
            LoadStatus::Recovered {
                backup: None,
                reason,
            } => Some(format!(
                "settings.json could not be used ({}). Defaults are in use and the old file could not be copied.",
                reason
            )),
        }
    }
}

impl Settings {
    /// Load the settings, or the defaults.
    ///
    /// Kept for callers that only want the values. Use [`Settings::load_checked`]
    /// to also learn about a damaged file.
    pub fn load(path: &Path) -> Self {
        Self::load_checked(path).settings
    }

    pub fn load_checked(path: &Path) -> SettingsLoad {
        match read_text_with_retry(path) {
            Ok(raw) => match serde_json::from_str::<Settings>(&raw) {
                Ok(settings) => SettingsLoad {
                    settings,
                    status: LoadStatus::Loaded,
                },
                Err(_) => recover(path, "invalid JSON"),
            },
            Err(err) if err.kind() == io::ErrorKind::NotFound => SettingsLoad {
                settings: Settings::default(),
                status: LoadStatus::Missing,
            },
            Err(_) => recover(path, "file could not be read"),
        }
    }

    /// Save atomically.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        write_atomic_redacting(path, json.as_bytes(), REDACT_FIELDS)
    }
}

fn recover(path: &Path, reason: &str) -> SettingsLoad {
    let backup = match quarantine_broken_redacting(path, REDACT_FIELDS) {
        Ok(backup) => Some(backup),
        Err(_) => {
            mark_needs_backup(path);
            None
        }
    };
    SettingsLoad {
        settings: Settings::default(),
        status: LoadStatus::Recovered {
            backup,
            reason: reason.to_string(),
        },
    }
}

/// Read a file as text. A file that is locked by another program is retried
/// a few times before the error is returned.
pub fn read_text_with_retry(path: &Path) -> io::Result<String> {
    let bytes = read_bytes_with_retry(path)?;
    String::from_utf8(bytes)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "file is not UTF-8 text"))
}

fn read_bytes_with_retry(path: &Path) -> io::Result<Vec<u8>> {
    const TRIES: u32 = 4;
    let mut last: Option<io::Error> = None;
    for attempt in 0..TRIES {
        match std::fs::read(path) {
            Ok(bytes) => return Ok(bytes),
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Err(err),
            Err(err) => {
                last = Some(err);
                if attempt + 1 < TRIES {
                    std::thread::sleep(std::time::Duration::from_millis(20 << attempt));
                }
            }
        }
    }
    Err(last.unwrap_or_else(|| io::Error::other("file could not be read")))
}

/// Paths whose old file still waits for a safe backup. A save must not
/// overwrite them.
fn unsafe_paths() -> &'static std::sync::Mutex<std::collections::HashSet<PathBuf>> {
    static PATHS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<PathBuf>>> =
        std::sync::OnceLock::new();
    PATHS.get_or_init(|| std::sync::Mutex::new(std::collections::HashSet::new()))
}

/// Remember that `path` must be backed up before it may be overwritten.
pub fn mark_needs_backup(path: &Path) {
    if let Ok(mut set) = unsafe_paths().lock() {
        set.insert(path.to_path_buf());
    }
}

/// Is `path` still waiting for a safe backup?
pub fn needs_backup(path: &Path) -> bool {
    unsafe_paths().lock().map(|set| set.contains(path)).unwrap_or(false)
}

fn clear_needs_backup(path: &Path) {
    if let Ok(mut set) = unsafe_paths().lock() {
        set.remove(path);
    }
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write `bytes` to `path` through a temp file and a rename.
///
/// A crash leaves either the old file or the new file, never half of one.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_atomic_redacting(path, bytes, &[])
}

/// Like [`write_atomic`], and `redact` names the fields to scrub if the old
/// file still has to be backed up first.
pub fn write_atomic_redacting(
    path: &Path,
    bytes: &[u8],
    redact: &[(&str, &str)],
) -> io::Result<()> {
    if needs_backup(path) {
        if path.exists() {
            quarantine_broken_redacting(path, redact).map_err(|err| {
                io::Error::other(format!(
                    "refusing to overwrite {} before the old file is backed up: {}",
                    path.display(),
                    err
                ))
            })?;
        }
        clear_needs_backup(path);
    }

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "data".to_string());
    let tmp = parent.join(format!(
        ".{}.tmp-{}-{}",
        name,
        std::process::id(),
        TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
    ));

    let result = (|| -> io::Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&tmp, path)
    })();

    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// `<dir>/settings.json` becomes `<dir>/settings.broken.json`.
pub fn broken_path(path: &Path) -> PathBuf {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "data".to_string());
    parent.join(format!("{}.broken.json", stem))
}

/// The numbered backups of `path`, in order: `x.broken.json`,
/// `x.2.broken.json`, `x.3.broken.json`, ...
pub fn broken_candidates(path: &Path) -> Vec<PathBuf> {
    let first = broken_path(path);
    let parent = first.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "data".to_string());
    let mut out = Vec::with_capacity(8);
    out.push(first);
    for n in 2..=1000 {
        out.push(parent.join(format!("{}.{}.broken.json", stem, n)));
    }
    out
}

/// Copy an unreadable file to `<name>.broken.json`.
///
/// An identical backup is reused, so loading the same damaged file again does
/// not make another copy. A different backup is kept and the new copy gets a
/// number, for example `settings.2.broken.json`.
pub fn quarantine_broken(path: &Path) -> io::Result<PathBuf> {
    quarantine_broken_redacting(path, &[])
}

/// Like [`quarantine_broken`], and replace the string value of every `redact`
/// field with its replacement, so no secret reaches the copy. Works on JSON
/// that stops in the middle of a value.
pub fn quarantine_broken_redacting(
    path: &Path,
    redact: &[(&str, &str)],
) -> io::Result<PathBuf> {
    let raw = read_bytes_with_retry(path)?;
    let clean: Vec<u8> = if redact.is_empty() {
        raw
    } else {
        let mut text = String::from_utf8_lossy(&raw).into_owned();
        for (field, replacement) in redact {
            let (next, _) = redact_json_field(&text, field, replacement);
            text = next;
        }
        text.into_bytes()
    };

    let mut target = None;
    for candidate in broken_candidates(path) {
        match std::fs::read(&candidate) {
            Ok(existing) if existing == clean => return Ok(candidate),
            // A different backup is kept as it is.
            Ok(_) => continue,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                target = Some(candidate);
                break;
            }
            // Something else sits there, for example a folder.
            Err(err) => return Err(err),
        }
    }

    let target = target.ok_or_else(|| io::Error::new(io::ErrorKind::AlreadyExists, "too many broken backups"))?;
    write_atomic(&target, &clean)?;
    Ok(target)
}

/// Replace the string value of every `field` in a JSON text.
///
/// The text may be damaged, and may stop in the middle of a value: then the
/// rest is dropped and a closing quote is added. The field name and the other
/// fields stay. Returns the new text and the number of values replaced.
pub fn redact_json_field(src: &str, field: &str, replacement: &str) -> (String, usize) {
    let needle = format!("\"{}\"", field);
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut pos = 0;
    let mut count = 0;

    while let Some(rel) = src[pos..].find(&needle) {
        let name_end = pos + rel + needle.len();
        // A field name is followed by `:` and then a string.
        let mut i = name_end;
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let has_colon = i < bytes.len() && bytes[i] == b':';
        if has_colon {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
        }
        if !has_colon || i >= bytes.len() || bytes[i] != b'"' {
            // Just text, not a field with a string value.
            out.push_str(&src[pos..name_end]);
            pos = name_end;
            continue;
        }

        // Keep the text up to and including the opening quote.
        let value_start = i + 1;
        out.push_str(&src[pos..value_start]);
        out.push_str(replacement);

        let mut escaped = false;
        let mut close = None;
        for (k, ch) in src[value_start..].char_indices() {
            if escaped {
                escaped = false;
                continue;
            }
            match ch {
                '\\' => escaped = true,
                '"' => {
                    close = Some(value_start + k);
                    break;
                }
                _ => {}
            }
        }
        out.push('"');
        count += 1;
        match close {
            Some(at) => pos = at + 1,
            None => pos = src.len(),
        }
    }

    out.push_str(&src[pos..]);
    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FAKE_KEY: &str = "sk-test-FAKE-0000000000";

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "sonor-settings-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&path).expect("temp dir");
            Self { path }
        }

        fn file(&self, name: &str) -> PathBuf {
            self.path.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn dir_entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .expect("read dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// A locked file must not lose the settings. The load retries, and it
    /// succeeds when the lock is released during the retries.
    #[cfg(windows)]
    #[test]
    fn load_succeeds_when_a_windows_lock_is_released_during_the_retries() {
        use std::os::windows::fs::OpenOptionsExt;

        let dir = TempDir::new();
        let path = dir.file("settings.json");
        Settings::default().save(&path).unwrap();

        // share_mode(0): no other open may read, write or delete the file.
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&path)
            .expect("lock the file");
        assert!(
            std::fs::read(&path).is_err(),
            "the lock does not block a read"
        );

        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            drop(lock);
        });

        let load = Settings::load_checked(&path);
        release.join().unwrap();

        assert_eq!(load.status, LoadStatus::Loaded);
        assert_eq!(load.settings, Settings::default());
        // The retry made no backup of a file that was only locked.
        assert_eq!(dir_entries(&dir.path), vec!["settings.json".to_string()]);
    }

    #[test]
    fn missing_file_uses_defaults() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        let load = Settings::load_checked(&path);
        assert_eq!(load.status, LoadStatus::Missing);
        assert_eq!(load.settings, Settings::default());
        assert!(load.warning().is_none());
    }

    #[test]
    fn empty_file_is_recovered_and_kept() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        std::fs::write(&path, "").unwrap();

        let load = Settings::load_checked(&path);
        assert!(load.status.is_recovered());
        assert_eq!(load.settings, Settings::default());
        assert!(load.warning().is_some());
        assert!(dir.file("settings.broken.json").exists());
    }

    #[test]
    fn truncated_file_is_copied_before_defaults() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        let cut = "{\"cleanup_mode\": \"raw\", \"openai_model\": \"gpt-4o\"";
        std::fs::write(&path, cut).unwrap();

        let load = Settings::load_checked(&path);
        assert!(load.status.is_recovered());
        assert_eq!(load.settings, Settings::default());

        // The old file is untouched and a full copy exists.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), cut);
        let backup = dir.file("settings.broken.json");
        assert_eq!(backup.parent(), Some(dir.path.as_path()));
        assert_eq!(std::fs::read_to_string(&backup).unwrap(), cut);
        assert!(load.warning().unwrap().contains("settings.broken.json"));
    }

    #[test]
    fn second_broken_load_keeps_the_first_backup() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");

        std::fs::write(&path, "{ first").unwrap();
        assert!(Settings::load_checked(&path).status.is_recovered());
        std::fs::write(&path, "{ second").unwrap();
        assert!(Settings::load_checked(&path).status.is_recovered());

        assert_eq!(
            std::fs::read_to_string(dir.file("settings.broken.json")).unwrap(),
            "{ first"
        );
        assert_eq!(
            std::fs::read_to_string(dir.file("settings.2.broken.json")).unwrap(),
            "{ second"
        );
    }

    #[test]
    fn old_file_without_new_fields_still_loads() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        // An older version, with AI settings and without the newer fields.
        std::fs::write(
            &path,
            r#"{
                "cleanup_mode": "raw",
                "cleanup_level": "medium",
                "openai_model": "gpt-4o",
                "anthropic_model": "claude-haiku-4-5",
                "sound_on_start": false
            }"#,
        )
        .unwrap();

        let load = Settings::load_checked(&path);
        assert_eq!(load.status, LoadStatus::Loaded);
        assert_eq!(load.settings.cleanup_mode, CleanupMode::Raw);
        assert!(!load.settings.sound_on_start);
        // New fields take their defaults.
        assert!(load.settings.keep_history);
        assert_eq!(load.settings.microphone, None);
    }

    #[test]
    fn very_old_file_with_few_fields_still_loads() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        std::fs::write(&path, r#"{"cleanup_mode": "local"}"#).unwrap();

        let load = Settings::load_checked(&path);
        assert_eq!(load.status, LoadStatus::Loaded);
        assert_eq!(load.settings, Settings::default());
    }

    #[test]
    fn every_old_cleanup_mode_still_loads_without_a_warning() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        for mode in ["local", "open_ai", "anthropic", "rules_only"] {
            std::fs::write(&path, format!(r#"{{"cleanup_mode": "{mode}", "sound_on_start": false}}"#)).unwrap();
            let load = Settings::load_checked(&path);
            assert_eq!(load.status, LoadStatus::Loaded, "{mode}");
            assert_eq!(load.settings.cleanup_mode, CleanupMode::RulesOnly, "{mode}");
            assert!(!load.settings.sound_on_start, "{mode}");
        }
    }

    #[test]
    fn saving_drops_an_old_api_key_and_keeps_the_settings() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        std::fs::write(&path, format!(r#"{{"cleanup_mode": "raw", "openai_api_key": "{FAKE_KEY}"}}"#)).unwrap();

        let settings = Settings::load(&path);
        assert_eq!(settings.cleanup_mode, CleanupMode::Raw);
        settings.save(&path).unwrap();

        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("openai_api_key") && !raw.contains(FAKE_KEY));
        assert_eq!(Settings::load(&path), settings);
    }

    #[test]
    fn save_is_atomic_and_leaves_no_temp_files() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");

        let mut settings = Settings::default();
        for i in 0..5 {
            settings.microphone = Some(format!("mic-{}", i));
            settings.save(&path).unwrap();
        }

        let names = dir_entries(&dir.path);
        assert_eq!(names, vec!["settings.json".to_string()]);
        let load = Settings::load_checked(&path);
        assert_eq!(load.status, LoadStatus::Loaded);
        assert_eq!(load.settings.microphone.as_deref(), Some("mic-4"));
    }

    #[test]
    fn save_creates_missing_parent_folder() {
        let dir = TempDir::new();
        let path = dir.path.join("nested").join("settings.json");
        Settings::default().save(&path).unwrap();
        assert!(path.exists());
    }

    // --- Round 2: the backup must not hold a key -------------------------

    #[test]
    fn backup_of_damaged_file_has_no_api_key() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        let cut = format!(
            r#"{{"cleanup_mode": "raw", "openai_api_key": "{}", "openai_model": "gpt-4o""#,
            FAKE_KEY
        );
        std::fs::write(&path, &cut).unwrap();

        let load = Settings::load_checked(&path);
        assert!(load.status.is_recovered());

        let backup = std::fs::read_to_string(dir.file("settings.broken.json")).unwrap();
        assert!(!backup.contains("sk-test"), "the backup holds the key: {backup}");
        assert!(!backup.contains(FAKE_KEY));
        assert!(backup.contains("openai_api_key"));
        assert!(backup.contains("[REDACTED]"));
        // The other fields stay, so the user can copy them back.
        assert!(backup.contains("cleanup_mode"));
        assert!(backup.contains("raw"));
        // The old file itself is not changed, and no key is in the warning.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), cut);
        assert!(!load.warning().unwrap().contains("sk-test"));
    }

    #[test]
    fn backup_with_key_cut_off_is_redacted() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        std::fs::write(&path, format!(r#"{{"openai_api_key": "{}"#, FAKE_KEY)).unwrap();

        assert!(Settings::load_checked(&path).status.is_recovered());

        let backup = std::fs::read_to_string(dir.file("settings.broken.json")).unwrap();
        assert!(!backup.contains("sk-test"), "cut-off key leaked: {backup}");
        assert!(backup.contains("[REDACTED]"));
    }

    #[test]
    fn backup_with_escaped_quote_in_the_key_is_redacted() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        std::fs::write(
            &path,
            r#"{"openai_api_key": "sk-a\"b\", "openai_model": "gpt-4o""#,
        )
        .unwrap();

        assert!(Settings::load_checked(&path).status.is_recovered());
        let backup = std::fs::read_to_string(dir.file("settings.broken.json")).unwrap();
        assert!(!backup.contains("sk-a"), "escaped key leaked: {backup}");
        assert!(backup.contains("[REDACTED]"));
    }

    #[test]
    fn repeated_load_of_the_same_damaged_file_makes_one_backup() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        std::fs::write(&path, "{ broken").unwrap();

        for _ in 0..3 {
            assert!(Settings::load_checked(&path).status.is_recovered());
        }

        assert_eq!(
            dir_entries(&dir.path),
            vec![
                "settings.broken.json".to_string(),
                "settings.json".to_string()
            ]
        );
        assert_eq!(
            std::fs::read_to_string(dir.file("settings.broken.json")).unwrap(),
            "{ broken"
        );
    }

    // --- Round 2: a save must not overwrite an unsafe file ---------------

    #[test]
    fn save_refuses_to_overwrite_until_the_file_is_backed_up() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        let original = r#"{"cleanup_mode": "raw", "openai_model": "gpt-4o""#;
        std::fs::write(&path, original).unwrap();

        // A folder where the first backup should go makes the copy fail.
        let blocked = dir.file("settings.broken.json");
        std::fs::create_dir(&blocked).unwrap();

        let load = Settings::load_checked(&path);
        match &load.status {
            LoadStatus::Recovered { backup, .. } => assert_eq!(backup, &None),
            other => panic!("unexpected status: {other:?}"),
        }
        assert!(load.warning().unwrap().contains("could not be copied"));

        let err = Settings::default().save(&path).unwrap_err();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            original,
            "the save overwrote the file that has no backup"
        );
        assert!(err.to_string().contains("backed up"), "got: {err}");

        // Free the spot: the next save backs the old file up, then saves.
        std::fs::remove_dir(&blocked).unwrap();
        Settings::default().save(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&blocked).unwrap(), original);
        assert_eq!(Settings::load_checked(&path).status, LoadStatus::Loaded);
        assert!(!needs_backup(&path));
    }

    #[test]
    fn a_folder_where_the_file_should_be_is_reported() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        std::fs::create_dir(&path).unwrap();

        let load = Settings::load_checked(&path);
        assert!(load.status.is_recovered());
        assert!(load.warning().unwrap().contains("could not be copied"));
    }

    #[test]
    fn redact_json_field_keeps_other_fields() {
        let src = r#"{"a": "one", "openai_api_key": "sk-1", "b": "two"}"#;
        let (out, hits) = redact_json_field(src, "openai_api_key", "[REDACTED]");
        assert_eq!(hits, 1);
        assert_eq!(out, r#"{"a": "one", "openai_api_key": "[REDACTED]", "b": "two"}"#);

        // A name that is only text, not a field, stays.
        let (same, hits) = redact_json_field(r#"{"b": "text: \"openai_api_key\""}"#, "openai_api_key", "x");
        assert_eq!(hits, 0);
        assert_eq!(same, r#"{"b": "text: \"openai_api_key\""}"#);
    }
}
