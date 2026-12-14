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
    /// Matching is whole-word and case-insensitive on letters; symbols and
    /// punctuation inside a mishearing must match exactly, so "C#" never
    /// matches a bare "c". Multi-word entries work ("pie torch" matches
    /// "Pie Torch", with any whitespace between the words). The longest match
    /// wins, and a replacement is never re-scanned, so one fix cannot trigger
    /// another. An entry with no mishearings still fixes the spelling and
    /// capitalization of its own word ("pytorch" -> "PyTorch").
    pub fn apply(&self, text: &str) -> String {
        if text.is_empty() {
            return String::new();
        }

        // Mishearings first, then each entry's own spelling, so an explicit
        // mishearing always wins over the self-spelling rule of the same length.
        let mut rules: Vec<(Vec<char>, String)> = Vec::new();
        for entry in &self.entries {
            let correct = entry.correct.trim();
            if correct.is_empty() {
                continue;
            }
            for mishear in &entry.mishears {
                let pattern: Vec<char> = mishear.trim().chars().collect();
                if pattern.is_empty() {
                    continue;
                }
                rules.push((pattern, correct.to_string()));
            }
        }
        for entry in &self.entries {
            let correct = entry.correct.trim();
            if correct.is_empty() {
                continue;
            }
            // Every entry also fixes the spelling and capitalization of its own
            // word, whether or not it has mishearings: "pytorch" -> "PyTorch".
            let pattern: Vec<char> = correct.chars().collect();
            rules.push((pattern, correct.to_string()));
        }
        if rules.is_empty() {
            return text.to_string();
        }

        // Longest match first (stable, so mishearings stay ahead on ties).
        rules.sort_by(|a, b| b.0.len().cmp(&a.0.len()));

        let mut out = String::with_capacity(text.len());
        let mut pos = 0usize;

        while pos < text.len() {
            let mut hit: Option<(usize, &str)> = None;
            for (pattern, replacement) in &rules {
                if let Some(end) = match_pattern_at(text, pos, pattern) {
                    if is_word_boundary(text, pos, end) {
                        hit = Some((end, replacement.as_str()));
                        break;
                    }
                }
            }

            if let Some((end, replacement)) = hit {
                out.push_str(replacement);
                pos = end;
                continue;
            }

            match text[pos..].chars().next() {
                Some(c) => {
                    out.push(c);
                    pos += c.len_utf8();
                }
                None => break,
            }
        }

        out
    }
}

/// If `pattern` matches the text starting at byte offset `pos`, return the byte
/// offset just past the match in the text.
///
/// Letters are compared case-insensitively; symbols and punctuation must match
/// exactly. A run of whitespace in the pattern matches one or more whitespace
/// characters in the text, so "pie torch" also matches "pie  torch".
fn match_pattern_at(text: &str, pos: usize, pattern: &[char]) -> Option<usize> {
    let mut chars = text[pos..].char_indices().peekable();
    let mut p = 0usize;
    let mut end = pos;

    while p < pattern.len() {
        let want = pattern[p];
        if want.is_whitespace() {
            let mut saw_whitespace = false;
            while let Some(&(offset, c)) = chars.peek() {
                if c.is_whitespace() {
                    end = pos + offset + c.len_utf8();
                    chars.next();
                    saw_whitespace = true;
                } else {
                    break;
                }
            }
            if !saw_whitespace {
                return None;
            }
            p += 1;
            while p < pattern.len() && pattern[p].is_whitespace() {
                p += 1;
            }
            continue;
        }

        let (offset, c) = chars.next()?;
        if !same_char(c, want) {
            return None;
        }
        end = pos + offset + c.len_utf8();
        p += 1;
    }

    Some(end)
}

/// Compare two characters ignoring letter case, without confusing one letter
/// for another that lowercases to a different length.
fn same_char(a: char, b: char) -> bool {
    if a == b {
        return true;
    }
    let mut a_lower = a.to_lowercase();
    let mut b_lower = b.to_lowercase();
    match (a_lower.next(), b_lower.next()) {
        (Some(x), Some(y)) => x == y && a_lower.next().is_none() && b_lower.next().is_none(),
        _ => false,
    }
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
