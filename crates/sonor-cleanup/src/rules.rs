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

/// "like" is kept unless it is set off by commas on both sides.
const COMMA_FILLER: &str = "like";

/// Punctuation that may hug a word without changing which word it is.
const EDGE_PUNCTUATION: &[char] = &[',', '.', '!', '?', ';', ':'];

/// Punctuation that ends a sentence.
const SENTENCE_END: &[char] = &['.', '!', '?'];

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
    let mut kept: Vec<String> = Vec::new();
    // Set when a filler was removed right after a sentence end, so the next
    // word starts a new sentence: "Okay. Um, we" -> "Okay. We".
    let mut capitalize_next = false;

    for token in line.split_whitespace() {
        let head = token.trim_start_matches(EDGE_PUNCTUATION);
        let core = head.trim_end_matches(EDGE_PUNCTUATION);
        let trailing = &head[core.len()..];

        if core.is_empty() {
            push_kept(&mut kept, token, &mut capitalize_next);
            continue;
        }

        let mut removed = false;
        if is_plain_filler(core) {
            removed = true;
        } else if core.eq_ignore_ascii_case(COMMA_FILLER) {
            let comma_after = token.ends_with(',');
            let comma_before = kept
                .last()
                .is_some_and(|prev| prev.ends_with(','));
            if comma_after && comma_before {
                removed = true;
            }
        }

        if removed {
            attach_trailing_punctuation(&mut kept, trailing);
            capitalize_next = ends_sentence(kept.last().map(|s| s.as_str()));
            continue;
        }

        push_kept(&mut kept, token, &mut capitalize_next);
    }

    if kept.is_empty() {
        return String::new();
    }
    format!("{}{}", indent, kept.join(" "))
}

/// Add a kept word, capitalizing it when it opens a new sentence.
fn push_kept(kept: &mut Vec<String>, token: &str, capitalize_next: &mut bool) {
    let mut text = token.to_string();
    if *capitalize_next {
        if let Some(upper) = capitalize_first_alphabetic(&text) {
            text = upper;
            *capitalize_next = false;
        }
    }
    kept.push(text);
}

/// When a filler is removed, punctuation it carried still belongs to the text:
/// "That is all, um." keeps its full stop, and "Are you coming, uh?" keeps its
/// question mark.
fn attach_trailing_punctuation(kept: &mut Vec<String>, trailing: &str) {
    if trailing.is_empty() {
        return;
    }
    let Some(prev) = kept.last_mut() else {
        // Nothing before the filler on this line: the punctuation goes away.
        return;
    };

    if trailing.chars().any(|c| SENTENCE_END.contains(&c)) {
        // A comma left dangling before the filler becomes the sentence end.
        let prefix = prev.trim_end_matches(',').to_string();
        if prefix.ends_with(SENTENCE_END) {
            // "Stop. um." must not become "Stop..".
            *prev = prefix;
            return;
        }
        *prev = format!("{}{}", prefix, trailing.trim_start_matches(','));
    }
    // A bare comma from "audio, uh, dictation" is dropped; the previous word
    // already carries its own comma when the speaker paused there.
}

/// True when the text before the next word ends a sentence (or starts the line).
fn ends_sentence(prev: Option<&str>) -> bool {
    match prev {
        None => true,
        Some(p) => p.ends_with(SENTENCE_END),
    }
}

/// Hesitation sounds: "u" followed only by m's and h's (um, umm, ummm, uh, uhh,
/// uhm). "uh-huh" has a hyphen, so it is not a filler.
fn is_plain_filler(core: &str) -> bool {
    let mut chars = core.chars();
    match chars.next() {
        Some(first) if first.eq_ignore_ascii_case(&'u') => {
            let mut count = 0usize;
            for c in chars {
                if c.eq_ignore_ascii_case(&'m') || c.eq_ignore_ascii_case(&'h') {
                    count += 1;
                } else {
                    return false;
                }
            }
            count >= 1
        }
        _ => false,
    }
}

/// Uppercase the first letter of a single word, if it has one.
fn capitalize_first_alphabetic(text: &str) -> Option<String> {
    let mut out = String::with_capacity(text.len());
    let mut done = false;
    for c in text.chars() {
        if !done && c.is_alphabetic() {
            out.extend(c.to_uppercase());
            done = true;
        } else {
            out.push(c);
        }
    }
    if done {
        Some(out)
    } else {
        None
    }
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
