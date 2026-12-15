//! User settings, saved safely.
//!
//! Rules:
//! - A save writes a temp file and renames it over the old one, so a crash
//!   cannot leave a half-written `settings.json`.
//! - A file that cannot be read is copied to `<name>.broken.json` before the
//!   defaults are used, and the caller is told through [`SettingsLoad`].
//! - Every field has a default, so files from older versions still load.
//! - `openai_api_key` is never written. It stays readable so an old file can
//!   hand the key to the caller, which moves it into the Windows credential
//!   store. Only then is it removed from the file.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::cleanup::CleanupLevel;

/// Which cleanup engine processes transcripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CleanupMode {
    Raw,
    #[default]
    Local,
    #[serde(rename = "open_ai")]
    OpenAi,
    Anthropic,
    RulesOnly,
}

fn default_true() -> bool {
    true
}

/// Persisted user configuration matching the frontend Settings interface.
///
/// `#[serde(default)]` on the struct makes every missing field fall back to
/// [`Settings::default`], so older files keep working.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub cleanup_mode: CleanupMode,
    pub cleanup_level: CleanupLevel,
    pub openai_model: String,
    pub openai_base_url: String,
    pub anthropic_model: String,
    pub sound_on_start: bool,
    /// Read-only for old files. Never written back to disk.
    #[serde(skip_serializing)]
    pub openai_api_key: Option<String>,
    pub model_path: Option<String>,
    /// Keep the dictated text in `stats.json` so the user can see history.
    /// When false, new records keep only counts and totals.
    pub keep_history: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            cleanup_mode: CleanupMode::Local,
            cleanup_level: CleanupLevel::Light,
            openai_model: "gpt-4o-mini".to_string(),
            openai_base_url: String::new(),
            anthropic_model: "claude-haiku-4-5".to_string(),
            sound_on_start: true,
            openai_api_key: None,
            model_path: None,
            keep_history: default_true(),
        }
    }
}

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
    /// A key found in an old `settings.json`. Move it to the credential store
    /// (without logging it), then call [`Settings::remove_legacy_api_key`].
    pub legacy_api_key: Option<String>,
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
    /// to also learn about a damaged file and about a legacy API key.
    pub fn load(path: &Path) -> Self {
        Self::load_checked(path).settings
    }

    pub fn load_checked(path: &Path) -> SettingsLoad {
        match std::fs::read_to_string(path) {
            Ok(raw) => match serde_json::from_str::<Settings>(&raw) {
                Ok(settings) => {
                    let legacy_api_key = settings
                        .openai_api_key
                        .as_ref()
                        .map(|k| k.trim().to_string())
                        .filter(|k| !k.is_empty());
                    SettingsLoad {
                        settings,
                        status: LoadStatus::Loaded,
                        legacy_api_key,
                    }
                }
                Err(_) => recover(path, "invalid JSON"),
            },
            Err(err) if err.kind() == io::ErrorKind::NotFound => SettingsLoad {
                settings: Settings::default(),
                status: LoadStatus::Missing,
                legacy_api_key: None,
            },
            Err(_) => recover(path, "file could not be read"),
        }
    }

    /// Save atomically. The API key field is never written.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let mut clean = self.clone();
        clean.openai_api_key = None;
        let json = serde_json::to_string_pretty(&clean)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        write_atomic(path, json.as_bytes())
    }

    /// Remove an `openai_api_key` field from an old settings file.
    ///
    /// Call this only after the key reached the credential store. Returns
    /// `true` when a key was removed. Other fields are kept.
    pub fn remove_legacy_api_key(path: &Path) -> io::Result<bool> {
        let raw = match std::fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(err) => return Err(err),
        };
        let mut value: serde_json::Value = serde_json::from_str(&raw)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let removed = match value.as_object_mut() {
            Some(map) => map.remove("openai_api_key").is_some(),
            None => false,
        };
        if removed {
            let json = serde_json::to_string_pretty(&value)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            write_atomic(path, json.as_bytes())?;
        }
        Ok(removed)
    }
}

fn recover(path: &Path, reason: &str) -> SettingsLoad {
    let backup = quarantine_broken(path).ok();
    SettingsLoad {
        settings: Settings::default(),
        status: LoadStatus::Recovered {
            backup,
            reason: reason.to_string(),
        },
        legacy_api_key: None,
    }
}

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

/// Write `bytes` to `path` through a temp file and a rename.
///
/// A crash leaves either the old file or the new file, never half of one.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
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

/// Copy an unreadable file to `<name>.broken.json`. An earlier backup is kept:
/// the copy then gets a number, for example `settings.2.broken.json`.
pub fn quarantine_broken(path: &Path) -> io::Result<PathBuf> {
    let first = broken_path(path);
    let mut target = first.clone();
    let parent = first.parent().unwrap_or_else(|| Path::new(".")).to_path_buf();
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "data".to_string());

    let mut n = 2;
    while target.exists() {
        target = parent.join(format!("{}.{}.broken.json", stem, n));
        n += 1;
        if n > 1000 {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "too many broken backups",
            ));
        }
    }

    std::fs::copy(path, &target)?;
    Ok(target)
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

    #[test]
    fn missing_file_uses_defaults() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        let load = Settings::load_checked(&path);
        assert_eq!(load.status, LoadStatus::Missing);
        assert_eq!(load.settings, Settings::default());
        assert!(load.legacy_api_key.is_none());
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
        // An older version: no keep_history, model_path, openai_base_url.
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
        assert_eq!(load.settings.cleanup_level, CleanupLevel::Medium);
        assert_eq!(load.settings.openai_model, "gpt-4o");
        assert!(!load.settings.sound_on_start);
        // New fields take their defaults.
        assert!(load.settings.keep_history);
        assert_eq!(load.settings.openai_base_url, "");
        assert_eq!(load.settings.model_path, None);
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
    fn save_never_writes_the_api_key() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");

        let mut settings = Settings::default();
        settings.openai_api_key = Some(FAKE_KEY.to_string());
        settings.openai_model = "gpt-4o".to_string();
        settings.save(&path).unwrap();

        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("openai_api_key"));
        assert!(!raw.contains(FAKE_KEY));

        // The file is valid JSON and keeps the other fields.
        let load = Settings::load_checked(&path);
        assert_eq!(load.status, LoadStatus::Loaded);
        assert_eq!(load.settings.openai_model, "gpt-4o");
        assert_eq!(load.settings.openai_api_key, None);
    }

    #[test]
    fn legacy_key_is_offered_then_removed() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        std::fs::write(
            &path,
            format!(
                r#"{{"cleanup_mode": "raw", "openai_api_key": "{}", "openai_model": "gpt-4o"}}"#,
                FAKE_KEY
            ),
        )
        .unwrap();

        // 1. The caller can read the key.
        let load = Settings::load_checked(&path);
        assert_eq!(load.legacy_api_key.as_deref(), Some(FAKE_KEY));
        // It is still in the file until the caller moved it.
        assert!(std::fs::read_to_string(&path).unwrap().contains(FAKE_KEY));

        // 2. The caller moved it to the credential store, so drop it from disk.
        assert!(Settings::remove_legacy_api_key(&path).unwrap());
        let raw = std::fs::read_to_string(&path).unwrap();
        assert!(!raw.contains(FAKE_KEY));
        assert!(!raw.contains("openai_api_key"));

        // 3. Other fields survive, and a second try reports nothing to do.
        let again = Settings::load_checked(&path);
        assert_eq!(again.status, LoadStatus::Loaded);
        assert_eq!(again.settings.cleanup_mode, CleanupMode::Raw);
        assert_eq!(again.settings.openai_model, "gpt-4o");
        assert!(again.legacy_api_key.is_none());
        assert!(!Settings::remove_legacy_api_key(&path).unwrap());
    }

    #[test]
    fn loading_old_key_keeps_it_in_memory_but_save_drops_it() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");
        std::fs::write(&path, format!(r#"{{"openai_api_key": "{}"}}"#, FAKE_KEY)).unwrap();

        let settings = Settings::load(&path);
        assert_eq!(settings.openai_api_key.as_deref(), Some(FAKE_KEY));
        settings.save(&path).unwrap();
        assert!(!std::fs::read_to_string(&path).unwrap().contains(FAKE_KEY));
    }

    #[test]
    fn save_is_atomic_and_leaves_no_temp_files() {
        let dir = TempDir::new();
        let path = dir.file("settings.json");

        let mut settings = Settings::default();
        for i in 0..5 {
            settings.openai_model = format!("model-{}", i);
            settings.save(&path).unwrap();
        }

        let names = dir_entries(&dir.path);
        assert_eq!(names, vec!["settings.json".to_string()]);
        let load = Settings::load_checked(&path);
        assert_eq!(load.status, LoadStatus::Loaded);
        assert_eq!(load.settings.openai_model, "model-4");
    }

    #[test]
    fn save_creates_missing_parent_folder() {
        let dir = TempDir::new();
        let path = dir.path.join("nested").join("settings.json");
        Settings::default().save(&path).unwrap();
        assert!(path.exists());
    }
}
