//! Prompt presets, saved safely.
//!
//! Saves are atomic and an unreadable `prompts.json` is copied to
//! `prompts.broken.json` before the built-in presets are used.

use std::path::Path;
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::settings::{mark_needs_backup, quarantine_broken, read_text_with_retry, write_atomic, LoadStatus};

const DEFAULT_PRESET_NAME: &str = "Clean & Polished";
const DEFAULT_PRESET_DESCRIPTION: &str =
    "Removes filler words, false starts, and stutters while preserving your natural voice.";
const DEFAULT_SYSTEM_PROMPT: &str = "You are an intelligent voice dictation assistant. Clean up verbal fillers (um, uh, like, you know), repetitions, and false starts. Preserve the speaker's original intent, tone, vocabulary, and meaning exactly. Output ONLY the cleaned transcript with proper punctuation and capitalization.";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct PromptPreset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub system_prompt: String,
    pub category: String, // "style" or "transform"
    pub is_builtin: bool,
}

impl Default for PromptPreset {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            description: String::new(),
            system_prompt: String::new(),
            category: "style".to_string(),
            is_builtin: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct PromptStore {
    pub active_prompt_id: String,
    pub presets: Vec<PromptPreset>,
}

/// Result of [`PromptStore::load_checked`].
#[derive(Debug, Clone)]
pub struct PromptLoad {
    pub store: PromptStore,
    pub status: LoadStatus,
}

impl PromptLoad {
    /// A short sentence the user can see, or `None` when all is well.
    pub fn warning(&self) -> Option<String> {
        match &self.status {
            LoadStatus::Loaded | LoadStatus::Missing => None,
            LoadStatus::Recovered {
                backup: Some(path),
                reason,
            } => Some(format!(
                "prompts.json could not be used ({}). The built-in presets are in use and the old file was copied to {}.",
                reason,
                path.display()
            )),
            LoadStatus::Recovered {
                backup: None,
                reason,
            } => Some(format!(
                "prompts.json could not be used ({}). The built-in presets are in use and the old file could not be copied.",
                reason
            )),
        }
    }
}

impl Default for PromptStore {
    fn default() -> Self {
        Self::new()
    }
}

impl PromptStore {
    pub fn new() -> Self {
        Self {
            active_prompt_id: "default".to_string(),
            presets: vec![
                PromptPreset {
                    id: "default".to_string(),
                    name: DEFAULT_PRESET_NAME.to_string(),
                    description: DEFAULT_PRESET_DESCRIPTION.to_string(),
                    system_prompt: DEFAULT_SYSTEM_PROMPT.to_string(),
                    category: "style".to_string(),
                    is_builtin: true,
                },
                PromptPreset {
                    id: "executive".to_string(),
                    name: "Executive & Formal".to_string(),
                    description: "Transforms rough speech into polished, professional executive communication.".to_string(),
                    system_prompt: "You are an executive writing assistant. Rewrite the spoken dictation into crisp, concise, professional business language suitable for leadership, clients, or formal correspondence. Fix all grammar and ensure a confident, professional tone. Output ONLY the final revised text.".to_string(),
                    category: "style".to_string(),
                    is_builtin: true,
                },
                PromptPreset {
                    id: "bullets".to_string(),
                    name: "Actionable Bullets".to_string(),
                    description: "Converts spoken thoughts into clean, structured markdown bullet points.".to_string(),
                    system_prompt: "You are a note-taking assistant. Convert the spoken dictation into clear, concise, structured markdown bullet points highlighting key action items, decisions, and takeaways. Output ONLY the formatted bullet list.".to_string(),
                    category: "transform".to_string(),
                    is_builtin: true,
                },
                PromptPreset {
                    id: "slack".to_string(),
                    name: "Casual / Slack".to_string(),
                    description: "Formats speech into friendly, natural, and concise chat messages.".to_string(),
                    system_prompt: "You are a communication assistant. Format the spoken input into casual, friendly, natural chat messages suitable for Slack, Discord, or Teams. Keep it punchy, friendly, and easy to read. Output ONLY the message text.".to_string(),
                    category: "style".to_string(),
                    is_builtin: true,
                },
                PromptPreset {
                    id: "email".to_string(),
                    name: "Email Draft".to_string(),
                    description: "Structures speech into a complete email with Subject line and sign-off.".to_string(),
                    system_prompt: "You are an email assistant. Take the spoken thoughts and format them into a polished email draft with a clear Subject line, appropriate greeting, well-structured body paragraphs, and a professional sign-off. Output ONLY the email draft.".to_string(),
                    category: "transform".to_string(),
                    is_builtin: true,
                },
                PromptPreset {
                    id: "grammar".to_string(),
                    name: "Strict Grammar Only".to_string(),
                    description: "Fixes spelling, punctuation, and capitalization without altering any phrasing.".to_string(),
                    system_prompt: "You are a transcription proofreader. Fix spelling, capitalization, and punctuation in the text without changing, rephrasing, or removing any of the user's actual words. Output ONLY the corrected text.".to_string(),
                    category: "style".to_string(),
                    is_builtin: true,
                },
            ],
        }
    }

    /// Load the presets, or the built-in ones. A damaged file is copied to
    /// `prompts.broken.json` first. Use [`PromptStore::load_checked`] to learn
    /// about a damaged file.
    pub fn load_or_default(path: &Path) -> Self {
        Self::load_checked(path).store
    }

    pub fn load_checked(path: &Path) -> PromptLoad {
        let (mut store, status) = match read_text_with_retry(path) {
            Ok(content) => match serde_json::from_str::<PromptStore>(&content) {
                Ok(store) => (store, LoadStatus::Loaded),
                Err(_) => (Self::new(), Self::recover(path, "invalid JSON")),
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                (Self::new(), LoadStatus::Missing)
            }
            Err(_) => (Self::new(), Self::recover(path, "file could not be read")),
        };
        store.repair();
        PromptLoad { store, status }
    }

    fn recover(path: &Path, reason: &str) -> LoadStatus {
        let backup = match quarantine_broken(path) {
            Ok(backup) => Some(backup),
            // No copy yet: a later save must not overwrite the old file.
            Err(_) => {
                mark_needs_backup(path);
                None
            }
        };
        LoadStatus::Recovered {
            backup,
            reason: reason.to_string(),
        }
    }

    /// Fill in a missing active id or an empty preset list, so the store is
    /// always usable.
    pub fn repair(&mut self) {
        if self.presets.is_empty() {
            self.presets = Self::new().presets;
        }
        if !self.presets.iter().any(|p| p.id == self.active_prompt_id) {
            self.active_prompt_id = self
                .presets
                .iter()
                .find(|p| p.id == "default")
                .map(|p| p.id.clone())
                .unwrap_or_else(|| self.presets[0].id.clone());
        }
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        write_atomic(path, json.as_bytes())?;
        Ok(())
    }

    /// The active preset. Never panics, even when the list is empty.
    pub fn get_active_prompt(&self) -> &PromptPreset {
        self.presets
            .iter()
            .find(|p| p.id == self.active_prompt_id)
            .or_else(|| self.presets.first())
            .unwrap_or_else(|| fallback_preset())
    }

    pub fn set_active(&mut self, id: String) -> bool {
        if self.presets.iter().any(|p| p.id == id) {
            self.active_prompt_id = id;
            true
        } else {
            false
        }
    }

    pub fn add_or_update(&mut self, preset: PromptPreset) {
        if let Some(existing) = self.presets.iter_mut().find(|p| p.id == preset.id) {
            *existing = preset;
        } else {
            self.presets.push(preset);
        }
    }

    pub fn remove(&mut self, id: &str) -> bool {
        // Prevent deleting built-ins
        if let Some(preset) = self.presets.iter().find(|p| p.id == id) {
            if preset.is_builtin {
                return false;
            }
        }
        let initial_len = self.presets.len();
        self.presets.retain(|p| p.id != id);
        if self.active_prompt_id == id {
            self.active_prompt_id = "default".to_string();
        }
        self.presets.len() < initial_len
    }
}

/// The built-in "Clean & Polished" preset, used when the store has no presets
/// at all.
fn fallback_preset() -> &'static PromptPreset {
    static FALLBACK: OnceLock<PromptPreset> = OnceLock::new();
    FALLBACK.get_or_init(|| PromptPreset {
        id: "default".to_string(),
        name: DEFAULT_PRESET_NAME.to_string(),
        description: DEFAULT_PRESET_DESCRIPTION.to_string(),
        system_prompt: DEFAULT_SYSTEM_PROMPT.to_string(),
        category: "style".to_string(),
        is_builtin: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::needs_backup;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "sonor-prompts-test-{}-{}",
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

    #[test]
    fn missing_file_gives_builtins() {
        let dir = TempDir::new();
        let load = PromptStore::load_checked(&dir.file("prompts.json"));
        assert_eq!(load.status, LoadStatus::Missing);
        assert!(!load.store.presets.is_empty());
        assert_eq!(load.store.active_prompt_id, "default");
        assert!(load.warning().is_none());
    }

    #[test]
    fn broken_file_is_copied_and_builtins_are_used() {
        let dir = TempDir::new();
        let path = dir.file("prompts.json");
        let cut = r#"{"active_prompt_id": "executive", "presets": [{"id": "exec"#;
        std::fs::write(&path, cut).unwrap();

        let load = PromptStore::load_checked(&path);
        assert!(load.status.is_recovered());
        assert!(load.warning().unwrap().contains("prompts.broken.json"));
        assert_eq!(
            std::fs::read_to_string(dir.file("prompts.broken.json")).unwrap(),
            cut
        );
        // The damaged file is not overwritten behind the user's back.
        assert_eq!(std::fs::read_to_string(&path).unwrap(), cut);
        assert_eq!(load.store.active_prompt_id, "default");
    }

    #[test]
    fn old_preset_without_is_builtin_still_loads() {
        let dir = TempDir::new();
        let path = dir.file("prompts.json");
        std::fs::write(
            &path,
            r#"{"active_prompt_id": "mine", "presets": [
                {"id": "mine", "name": "Mine", "description": "d", "system_prompt": "do it", "category": "style"}
            ]}"#,
        )
        .unwrap();

        let load = PromptStore::load_checked(&path);
        assert_eq!(load.status, LoadStatus::Loaded);
        assert_eq!(load.store.presets.len(), 1);
        assert!(!load.store.presets[0].is_builtin);
        assert_eq!(load.store.get_active_prompt().system_prompt, "do it");
    }

    #[test]
    fn empty_preset_list_is_repaired() {
        let dir = TempDir::new();
        let path = dir.file("prompts.json");
        std::fs::write(&path, r#"{"presets": []}"#).unwrap();

        let load = PromptStore::load_checked(&path);
        assert!(!load.store.presets.is_empty());
        assert_eq!(load.store.active_prompt_id, "default");
        // No panic on the dictation path.
        let _ = load.store.get_active_prompt();
    }

    #[test]
    fn get_active_prompt_never_panics_on_a_hand_built_store() {
        let mut store = PromptStore::new();
        store.presets.clear();
        assert_eq!(store.get_active_prompt().id, "default");
    }

    #[test]
    fn save_round_trip_leaves_no_temp_files() {
        let dir = TempDir::new();
        let path = dir.file("prompts.json");
        let mut store = PromptStore::new();
        store.set_active("bullets".to_string());
        store.save(&path).unwrap();

        let names: Vec<String> = std::fs::read_dir(&dir.path)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["prompts.json".to_string()]);

        let load = PromptStore::load_checked(&path);
        assert_eq!(load.status, LoadStatus::Loaded);
        assert_eq!(load.store.active_prompt_id, "bullets");
        assert_eq!(load.store.presets.len(), PromptStore::new().presets.len());
    }

    // --- Round 2: one backup per damaged file, and a save guard ----------

    fn dir_entries(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .expect("read dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn repeated_broken_load_makes_one_backup() {
        let dir = TempDir::new();
        let path = dir.file("prompts.json");
        std::fs::write(&path, "{\"presets\": [{\"id\": \"x\"").unwrap();

        for _ in 0..3 {
            assert!(PromptStore::load_checked(&path).status.is_recovered());
        }
        assert_eq!(
            dir_entries(&dir.path),
            vec!["prompts.broken.json".to_string(), "prompts.json".to_string()]
        );
    }

    #[test]
    fn save_refuses_to_overwrite_until_the_file_is_backed_up() {
        let dir = TempDir::new();
        let path = dir.file("prompts.json");
        let original = "{\"active_prompt_id\": \"mine\", \"presets\": [{\"id\": \"mine\"";
        std::fs::write(&path, original).unwrap();

        // A folder where the first backup should go makes the copy fail.
        let blocked = dir.file("prompts.broken.json");
        std::fs::create_dir(&blocked).unwrap();

        let load = PromptStore::load_checked(&path);
        assert!(load.status.is_recovered());
        assert!(load.warning().unwrap().contains("could not be copied"));

        let err = PromptStore::new().save(&path).unwrap_err();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            original,
            "the save overwrote the file that has no backup"
        );
        assert!(err.to_string().contains("backed up"), "got: {err}");
        assert!(needs_backup(&path));

        std::fs::remove_dir(&blocked).unwrap();
        PromptStore::new().save(&path).unwrap();
        assert_eq!(std::fs::read_to_string(&blocked).unwrap(), original);
        assert!(!needs_backup(&path));
    }
}
