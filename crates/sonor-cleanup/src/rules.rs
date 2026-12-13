use anyhow::Result;

pub trait CleanupProvider: Send + Sync {
    fn cleanup(&self, raw: &str) -> Result<String>;
}

pub struct RuleBasedProvider;

impl Default for RuleBasedProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl RuleBasedProvider {
    pub fn new() -> Self {
        Self
    }
}

/// Spoken fillers that are removed when they stand alone as a whole word.
const FILLERS: &[&str] = &["um", "uh"];

/// "like" is kept unless it is set off by commas on both sides.
const COMMA_FILLER: &str = "like";

/// Punctuation that may hug a word without changing which word it is.
const EDGE_PUNCTUATION: &[char] = &[',', '.', '!', '?', ';', ':'];

impl CleanupProvider for RuleBasedProvider {
    fn cleanup(&self, raw: &str) -> Result<String> {
        let mut lines: Vec<String> = Vec::new();
        for raw_line in raw.split('\n') {
            // Keep Windows line endings intact.
            let (line, has_cr) = match raw_line.strip_suffix('\r') {
                Some(stripped) => (stripped, true),
                None => (raw_line, false),
            };
            let cleaned = clean_line(line);
            if cleaned.trim().is_empty() && !line.trim().is_empty() {
                // The line held nothing but fillers, so drop it.
                continue;
            }
            if has_cr {
                lines.push(format!("{cleaned}\r"));
            } else {
                lines.push(cleaned);
            }
        }

        let joined = lines.join("\n");
        if joined.trim().is_empty() {
            return Ok(raw.to_string());
        }
        Ok(capitalize_first_letter(&joined))
    }
}

/// Remove whole-word fillers from one line, keeping its indentation.
fn clean_line(line: &str) -> String {
    if line.trim().is_empty() {
        return String::new();
    }

    let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
    let mut kept: Vec<&str> = Vec::new();

    for token in line.split_whitespace() {
        let core = token.trim_matches(EDGE_PUNCTUATION);
        if core.is_empty() {
            kept.push(token);
            continue;
        }

        if is_plain_filler(core) {
            continue;
        }

        if core.eq_ignore_ascii_case(COMMA_FILLER) {
            let comma_after = token.ends_with(',');
            let comma_before = kept.last().is_some_and(|prev| prev.ends_with(','));
            if comma_after && comma_before {
                continue;
            }
        }

        kept.push(token);
    }

    if kept.is_empty() {
        return String::new();
    }
    format!("{}{}", indent, kept.join(" "))
}

fn is_plain_filler(core: &str) -> bool {
    FILLERS.iter().any(|f| core.eq_ignore_ascii_case(f))
}

/// Uppercase the first letter of the text, leaving leading whitespace alone.
fn capitalize_first_letter(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut at_start = true;
    for c in text.chars() {
        if at_start {
            if c.is_whitespace() {
                out.push(c);
                continue;
            }
            at_start = false;
            if c.is_alphabetic() {
                out.extend(c.to_uppercase());
                continue;
            }
        }
        out.push(c);
    }
    out
}
