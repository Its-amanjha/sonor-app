use std::path::Path;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PromptPreset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub system_prompt: String,
    pub category: String, // "style" or "transform"
    pub is_builtin: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptStore {
    pub active_prompt_id: String,
    pub presets: Vec<PromptPreset>,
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
                    name: "Clean & Polished".to_string(),
                    description: "Removes filler words, false starts, and stutters while preserving your natural voice.".to_string(),
                    system_prompt: "You are an intelligent voice dictation assistant. Clean up verbal fillers (um, uh, like, you know), repetitions, and false starts. Preserve the speaker's original intent, tone, vocabulary, and meaning exactly. Output ONLY the cleaned transcript with proper punctuation and capitalization.".to_string(),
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

    pub fn load_or_default(path: &Path) -> Self {
        if let Ok(content) = std::fs::read_to_string(path) {
            if let Ok(store) = serde_json::from_str::<PromptStore>(&content) {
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

    pub fn get_active_prompt(&self) -> &PromptPreset {
        self.presets
            .iter()
            .find(|p| p.id == self.active_prompt_id)
            .unwrap_or(&self.presets[0])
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
