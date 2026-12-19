//! Saved text snippets, loaded and saved safely.
//!
//! Saves are atomic (temp file and rename), and a damaged `snippets.json` is
//! copied to `snippets.broken.json` before the built-in snippets are used, so
//! the user's text is never thrown away by a save.

use std::path::Path;
use serde::{Deserialize, Serialize};

use crate::settings::{
    mark_needs_backup, quarantine_broken, read_text_with_retry, write_atomic, LoadStatus,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Snippet {
    pub id: String,
    pub trigger: String,
    pub expansion: String,
    pub enabled: bool,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SnippetStore {
    pub snippets: Vec<Snippet>,
}

/// Result of [`SnippetStore::load_checked`].
#[derive(Debug, Clone)]
pub struct SnippetLoad {
    pub store: SnippetStore,
    pub status: LoadStatus,
}

impl SnippetLoad {
    /// A short sentence the user can see, or `None` when all is well.
    pub fn warning(&self) -> Option<String> {
        match &self.status {
            LoadStatus::Loaded | LoadStatus::Missing => None,
            LoadStatus::Recovered {
                backup: Some(path),
                reason,
            } => Some(format!(
                "snippets.json could not be used ({}). The built-in snippets are in use and the old file was copied to {}.",
                reason,
                path.display()
            )),
            LoadStatus::Recovered {
                backup: None,
                reason,
            } => Some(format!(
                "snippets.json could not be used ({}). The built-in snippets are in use and the old file could not be copied.",
                reason
            )),
        }
    }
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

impl SnippetStore {
    pub fn new() -> Self {
        Self {
            snippets: vec![
                // The example expansions are fake, so they ship switched off. Users
                // turn them on after replacing the placeholder text.
                Snippet {
                    id: "default_email".to_string(),
                    trigger: "my email".to_string(),
                    expansion: "user@sonor.app".to_string(),
                    enabled: false,
                    created_at: 0,
                },
                Snippet {
                    id: "default_meeting".to_string(),
                    trigger: "my meeting link".to_string(),
                    expansion: "https://meet.google.com/abc-defg-hij".to_string(),
                    enabled: false,
                    created_at: 0,
                },
            ],
        }
    }

    /// Load the snippets, or the built-in ones. A fresh install writes the
    /// defaults; a damaged file is copied to `snippets.broken.json` and left
    /// as it is until the user saves. Use [`SnippetStore::load_checked`] to
    /// also learn about a damaged file.
    pub fn load_or_default(path: &Path) -> Self {
        let load = Self::load_checked(path);
        if load.status == LoadStatus::Missing {
            // First run: write the default snippets.
            let _ = load.store.save(path);
        }
        load.store
    }

    pub fn load_checked(path: &Path) -> SnippetLoad {
        match read_text_with_retry(path) {
            Ok(content) => match serde_json::from_str::<SnippetStore>(&content) {
                Ok(store) => SnippetLoad {
                    store,
                    status: LoadStatus::Loaded,
                },
                Err(_) => SnippetLoad {
                    store: Self::new(),
                    status: recover(path, "invalid JSON"),
                },
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => SnippetLoad {
                store: Self::new(),
                status: LoadStatus::Missing,
            },
            Err(_) => SnippetLoad {
                store: Self::new(),
                status: recover(path, "file could not be read"),
            },
        }
    }

    /// Save atomically. A damaged file that has no backup yet is copied first
    /// (or the save fails, so the old file is never lost).
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        write_atomic(path, json.as_bytes())?;
        Ok(())
    }

    pub fn add_or_update(&mut self, snippet: Snippet) {
        if let Some(existing) = self.snippets.iter_mut().find(|s| s.id == snippet.id) {
            *existing = snippet;
        } else {
            self.snippets.push(snippet);
        }
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let initial_len = self.snippets.len();
        self.snippets.retain(|s| s.id != id);
        self.snippets.len() < initial_len
    }

    /// Expand trigger keywords if present.
    ///
    /// Checks for an exact match (case-insensitive, surrounding punctuation ignored)
    /// first, then replaces every whole-word phrase occurrence in one left-to-right
    /// pass. Matching walks the original text a character at a time, so letters that
    /// change length when lowercased (such as `İ`) cannot shift or split a match.
    pub fn expand(&self, text: &str) -> String {
        let clean = text.trim();
        if clean.is_empty() {
            return text.to_string();
        }

        // Exact match check
        let normalized = clean
            .trim_matches(|c: char| c.is_ascii_punctuation())
            .trim()
            .to_lowercase();

        for s in &self.snippets {
            if !s.enabled {
                continue;
            }
            let trigger = s.trigger.trim();
            if trigger.is_empty() {
                continue;
            }
            if normalized == trigger.to_lowercase() {
                return s.expansion.clone();
            }
        }

        // Enabled snippets, as lowercase needles, longest trigger first.
        let mut rules: Vec<(Vec<char>, String)> = Vec::new();
        for s in &self.snippets {
            if !s.enabled {
                continue;
            }
            let trigger = s.trigger.trim();
            if trigger.is_empty() {
                continue;
            }
            let needle: Vec<char> = trigger.to_lowercase().chars().collect();
            if needle.is_empty() {
                continue;
            }
            rules.push((needle, s.expansion.clone()));
        }
        if rules.is_empty() {
            return text.to_string();
        }
        // Stable sort keeps the user's own order for triggers of the same length.
        rules.sort_by(|a, b| b.0.len().cmp(&a.0.len()));

        let mut out = String::with_capacity(text.len());
        let mut copied = 0usize; // everything before this byte offset is already in `out`
        let mut pos = 0usize; // current candidate start, always on a char boundary

        while pos < text.len() {
            let mut hit: Option<(usize, &str)> = None;
            for (needle, expansion) in &rules {
                if let Some(end) = match_at(text, pos, needle) {
                    if is_word_boundary(text, pos, end) {
                        hit = Some((end, expansion.as_str()));
                        break;
                    }
                }
            }

            if let Some((end, expansion)) = hit {
                out.push_str(&text[copied..pos]);
                out.push_str(expansion);
                copied = end;
                pos = end;
                continue;
            }

            match text[pos..].chars().next() {
                Some(c) => pos += c.len_utf8(),
                None => break,
            }
        }
        out.push_str(&text[copied..]);
        out
    }
}

/// If the lowercase characters in `needle` match `text` starting at byte offset
/// `pos`, return the byte offset just past the match in `text`.
///
/// Comparing character by character on the original text means a letter whose
/// lowercase form is longer than itself (for example `İ`) cannot push the match
/// off a character boundary.
fn match_at(text: &str, pos: usize, needle: &[char]) -> Option<usize> {
    let mut matched = 0usize;
    for (offset, c) in text[pos..].char_indices() {
        for lower in c.to_lowercase() {
            if matched >= needle.len() || needle[matched] != lower {
                return None;
            }
            matched += 1;
            if matched == needle.len() {
                return Some(pos + offset + c.len_utf8());
            }
        }
    }
    None
}

/// True when the match `text[start..end]` sits on whole-word boundaries.
fn is_word_boundary(text: &str, start: usize, end: usize) -> bool {
    let before_ok = match text[..start].chars().next_back() {
        Some(c) => !c.is_alphanumeric(),
        None => true,
    };
    let after_ok = match text[end..].chars().next() {
        Some(c) => !c.is_alphanumeric(),
        None => true,
    };
    before_ok && after_ok
}
