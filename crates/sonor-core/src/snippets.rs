use std::path::Path;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Snippet {
    pub id: String,
    pub trigger: String,
    pub expansion: String,
    pub enabled: bool,
    pub created_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SnippetStore {
    pub snippets: Vec<Snippet>,
}

impl SnippetStore {
    pub fn new() -> Self {
        Self {
            snippets: vec![
                Snippet {
                    id: "default_email".to_string(),
                    trigger: "my email".to_string(),
                    expansion: "user@sonor.app".to_string(),
                    enabled: true,
                    created_at: 0,
                },
                Snippet {
                    id: "default_meeting".to_string(),
                    trigger: "my meeting link".to_string(),
                    expansion: "https://meet.google.com/abc-defg-hij".to_string(),
                    enabled: true,
                    created_at: 0,
                },
            ],
        }
    }

    pub fn load_or_default(path: &Path) -> Self {
        if let Ok(content) = std::fs::read_to_string(path) {
            if let Ok(store) = serde_json::from_str::<SnippetStore>(&content) {
                return store;
            }
        }
        let store = Self::new();
        let _ = store.save(path);
        store
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)?;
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
    /// Checks for exact match (case-insensitive & stripped punctuation) first,
    /// then replaces phrase occurrences.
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
            let s_trigger = s.trigger.trim().to_lowercase();
            if normalized == s_trigger {
                return s.expansion.clone();
            }
        }

        // Phrase replacement check
        let mut result = text.to_string();
        for s in &self.snippets {
            if !s.enabled || s.trigger.trim().is_empty() {
                continue;
            }
            let trigger = s.trigger.trim();
            // Case-insensitive replacement
            let lower_res = result.to_lowercase();
            let lower_trigger = trigger.to_lowercase();
            if let Some(idx) = lower_res.find(&lower_trigger) {
                let mut replaced = String::new();
                replaced.push_str(&result[..idx]);
                replaced.push_str(&s.expansion);
                replaced.push_str(&result[idx + trigger.len()..]);
                result = replaced;
            }
        }

        result
    }
}
