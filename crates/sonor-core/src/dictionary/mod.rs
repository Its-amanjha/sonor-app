use std::path::Path;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DictSource {
    Manual,
    Auto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictionaryEntry {
    pub correct: String,
    pub mishears: Vec<String>,
    pub source: DictSource,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DictionaryStore {
    pub entries: Vec<DictionaryEntry>,
}

impl DictionaryStore {
    pub fn load(path: &Path) -> Self {
        if let Ok(data) = std::fs::read_to_string(path) {
            serde_json::from_str(&data).unwrap_or_default()
        } else {
            Self::default()
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let data = serde_json::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(path, data)
    }

    pub fn add(&mut self, correct: String, mishears: Vec<String>, source: DictSource) {
        if let Some(existing) = self.entries.iter_mut().find(|e| e.correct.eq_ignore_ascii_case(&correct)) {
            for m in mishears {
                if !existing.mishears.iter().any(|x| x.eq_ignore_ascii_case(&m)) {
                    existing.mishears.push(m);
                }
            }
            existing.source = source;
        } else {
            self.entries.push(DictionaryEntry { correct, mishears, source });
        }
    }

    pub fn remove(&mut self, correct: &str) -> bool {
        let prev_len = self.entries.len();
        self.entries.retain(|e| !e.correct.eq_ignore_ascii_case(correct));
        self.entries.len() < prev_len
    }

    /// Replace known mishearings with their correct spelling.
    ///
    /// Matching is whole-word and case-insensitive. Multi-word entries work
    /// ("pie torch" matches "Pie Torch"), the longest match wins, and a
    /// replacement is never re-scanned, so one fix cannot trigger another.
    pub fn apply(&self, text: &str) -> String {
        if text.is_empty() {
            return String::new();
        }

        // Flatten entries into (lowercased mishearing words, correct spelling) rules.
        let mut rules: Vec<(Vec<String>, String)> = Vec::new();
        for entry in &self.entries {
            let correct = entry.correct.trim();
            if correct.is_empty() {
                continue;
            }
            for mishear in &entry.mishears {
                let words: Vec<String> = split_words(mishear)
                    .into_iter()
                    .map(|w| w.to_lowercase())
                    .collect();
                if words.is_empty() {
                    continue;
                }
                rules.push((words, correct.to_string()));
            }
        }
        if rules.is_empty() {
            return text.to_string();
        }

        // Longest match first: more words, then more characters.
        rules.sort_by(|a, b| {
            let a_chars: usize = a.0.iter().map(|w| w.chars().count()).sum();
            let b_chars: usize = b.0.iter().map(|w| w.chars().count()).sum();
            b.0.len()
                .cmp(&a.0.len())
                .then_with(|| b_chars.cmp(&a_chars))
        });

        let tokens = tokenize(text);
        let word_tokens: Vec<usize> = tokens
            .iter()
            .enumerate()
            .filter(|(_, t)| t.is_word)
            .map(|(i, _)| i)
            .collect();
        let word_lower: Vec<String> = word_tokens
            .iter()
            .map(|&ti| tokens[ti].text.to_lowercase())
            .collect();

        let mut out = String::with_capacity(text.len());
        let mut token_i = 0usize; // cursor over tokens
        let mut word_i = 0usize; // ordinal of the next word token

        while token_i < tokens.len() {
            if !tokens[token_i].is_word {
                out.push_str(tokens[token_i].text);
                token_i += 1;
                continue;
            }

            let mut matched: Option<usize> = None;
            for (pattern, replacement) in &rules {
                let n = pattern.len();
                if word_i + n > word_lower.len() {
                    continue;
                }
                let words_match = pattern
                    .iter()
                    .zip(&word_lower[word_i..word_i + n])
                    .all(|(want, have)| want == have);
                // For multi-word mishearings, the words must be separated by plain
                // whitespace, not punctuation: "pie torch" matches, "pie, torch" does not.
                let joined_by_space = (0..n.saturating_sub(1)).all(|k| {
                    let from = word_tokens[word_i + k] + 1;
                    let to = word_tokens[word_i + k + 1];
                    tokens[from..to]
                        .iter()
                        .all(|t| t.text.chars().all(|c| c.is_whitespace()))
                });
                if words_match && joined_by_space {
                    out.push_str(replacement);
                    matched = Some(n);
                    break;
                }
            }

            match matched {
                Some(n) => {
                    // Skip the matched words (and any separators swallowed between them).
                    token_i = word_tokens[word_i + n - 1] + 1;
                    word_i += n;
                }
                None => {
                    out.push_str(tokens[token_i].text);
                    token_i += 1;
                    word_i += 1;
                }
            }
        }

        out
    }
}

struct Token<'a> {
    is_word: bool,
    text: &'a str,
}

/// Split text into runs of word characters (letters and digits) and everything else.
fn tokenize(text: &str) -> Vec<Token<'_>> {
    let mut tokens: Vec<Token<'_>> = Vec::new();
    let mut current: Option<(bool, usize)> = None;

    for (idx, ch) in text.char_indices() {
        let is_word = ch.is_alphanumeric();
        match current {
            None => current = Some((is_word, idx)),
            Some((kind, start)) if kind != is_word => {
                tokens.push(Token {
                    is_word: kind,
                    text: &text[start..idx],
                });
                current = Some((is_word, idx));
            }
            _ => {}
        }
    }
    if let Some((kind, start)) = current {
        tokens.push(Token {
            is_word: kind,
            text: &text[start..],
        });
    }
    tokens
}

fn split_words(text: &str) -> Vec<&str> {
    tokenize(text)
        .into_iter()
        .filter(|t| t.is_word)
        .map(|t| t.text)
        .collect()
}
