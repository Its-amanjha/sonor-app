#[derive(Debug, Clone, PartialEq)]
pub enum GateReason {
    LostEntity(String),
    BannedPattern(String),
    OverDeletion,
    /// The model answered the speaker instead of cleaning up their words.
    Answered,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GateVerdict {
    Pass,
    Fail(GateReason),
}

impl GateVerdict {
    pub fn passed(&self) -> bool {
        matches!(self, GateVerdict::Pass)
    }
}

/// Chatty openings that a cleaner must never add.
const CHAT_PREFIXES: &[&str] = &[
    "sure,",
    "sure!",
    "sure.",
    "here is",
    "here are",
    "here's",
    "i'm sorry",
    "i am sorry",
    "i apologize",
    "certainly",
    "of course",
    "absolutely",
    "great question",
    "no problem",
    "cleaned:",
    "cleaned text:",
    "corrected:",
    "output:",
    "transcript:",
    "result:",
];

/// Assistant chatter that belongs to a chatbot, not to the speaker's text.
const CHAT_PHRASES: &[&str] = &[
    "as an ai",
    "i am an ai",
    "i'm an ai",
    "as a language model",
    "i cannot",
    "i can't",
    "i'm happy to help",
    "happy to help",
    "let me know if",
    "hope this helps",
    "i hope this helps",
    "feel free to",
    "is there anything else",
    "anything else i can help",
    "how can i help",
];

/// Openings that answer a question instead of cleaning it up.
const ANSWER_PREFIXES: &[&str] = &[
    "yes,",
    "yes.",
    "yes!",
    "no,",
    "no.",
    "no!",
    "the answer is",
    "it is ",
    "it's ",
];

/// Words that start a spoken question.
const QUESTION_STARTS: &[&str] = &[
    "what", "why", "how", "when", "who", "where", "which", "whose", "do", "does", "did", "is",
    "are", "was", "were", "can", "could", "should", "would", "will", "have", "has", "am",
];

/// How much of the speaker's text an LLM may drop before the answer is
/// rejected: the cleaned text must keep at least this share of the words.
const MIN_KEPT_WORD_RATIO: f32 = 0.5;

/// Reject cleanup that would damage the speaker's text.
///
/// `raw` is the text just before cleanup, `cleaned` is the candidate output.
pub fn evaluate_gates(raw: &str, cleaned: &str) -> GateVerdict {
    let cleaned_lc = cleaned.trim_start().to_lowercase();
    let raw_lc = raw.to_lowercase();

    // 1. Chatty openings the speaker never said.
    for p in CHAT_PREFIXES {
        if cleaned_lc.starts_with(p) && !raw_lc.contains(p) {
            return GateVerdict::Fail(GateReason::BannedPattern((*p).to_string()));
        }
    }

    // 2. Assistant chatter the speaker never said.
    for p in CHAT_PHRASES {
        if cleaned_lc.contains(p) && !raw_lc.contains(p) {
            return GateVerdict::Fail(GateReason::BannedPattern((*p).to_string()));
        }
    }

    // 3. Numbers of any length stay. Whole numbers are compared whole, never as
    //    substrings, and a repeated number must be repeated again (5 is not 15,
    //    100 is not 1000, and two 404s are not one 404).
    let raw_numbers = numbers_in(raw);
    if !raw_numbers.is_empty() {
        let mut remaining = numbers_in(cleaned);
        for number in raw_numbers {
            match remaining.iter().position(|n| *n == number) {
                Some(pos) => {
                    remaining.remove(pos);
                }
                None => return GateVerdict::Fail(GateReason::LostEntity(number)),
            }
        }
    }

    // 4. Email addresses and web addresses stay.
    for entity in entities_in(raw) {
        if !cleaned_lc.contains(&entity.to_lowercase()) {
            return GateVerdict::Fail(GateReason::LostEntity(entity));
        }
    }

    // 5. The model must clean up the speaker's words, not answer them.
    if answers_the_speaker(raw, cleaned) {
        return GateVerdict::Fail(GateReason::Answered);
    }

    // 6. Do not drop most of the text.
    let raw_words = raw.split_whitespace().count();
    let cleaned_words = cleaned.split_whitespace().count();
    if raw_words > 0 {
        if cleaned.trim().is_empty() {
            return GateVerdict::Fail(GateReason::OverDeletion);
        }
        if cleaned_words == 0 || (cleaned_words as f32) < (raw_words as f32) * MIN_KEPT_WORD_RATIO {
            return GateVerdict::Fail(GateReason::OverDeletion);
        }
    }

    GateVerdict::Pass
}

/// True when the cleaned text reads like a reply to a question the speaker asked.
fn answers_the_speaker(raw: &str, cleaned: &str) -> bool {
    let raw_trim = raw.trim();
    let cleaned_trim = cleaned.trim();
    if raw_trim.is_empty() || cleaned_trim.is_empty() {
        return false;
    }
    let raw_lc = raw_trim.to_lowercase();
    let cleaned_lc = cleaned_trim.to_lowercase();

    // A spoken question keeps its question mark; an answer loses it.
    if raw_lc.contains('?') && !cleaned_lc.contains('?') {
        return true;
    }

    // The speaker asked something and the output opens like an answer.
    let raw_is_question = raw_lc.contains('?') || starts_with_question_word(&raw_lc);
    if raw_is_question {
        for p in ANSWER_PREFIXES {
            if cleaned_lc.starts_with(p) && !raw_lc.starts_with(p) {
                return true;
            }
        }

        // The cleaned question should still be the speaker's own words.
        let raw_words = words_of(&raw_lc);
        if !raw_words.is_empty() {
            let cleaned_tokens: Vec<String> = cleaned_lc.split(|c: char| !c.is_alphanumeric()).map(|w| w.to_string()).filter(|w| !w.is_empty()).collect();
            let kept = raw_words
                .iter()
                .filter(|w| cleaned_tokens.iter().any(|t| t == *w))
                .count();
            if (kept as f32) < (raw_words.len() as f32) * MIN_KEPT_WORD_RATIO {
                return true;
            }
        }
    }

    false
}

/// Lowercase words with punctuation stripped, used for the overlap test.
fn words_of(text_lc: &str) -> Vec<String> {
    text_lc
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| w.to_string())
        .collect()
}

fn starts_with_question_word(text_lc: &str) -> bool {
    let first = match text_lc.split_whitespace().next() {
        Some(w) => w.trim_matches(|c: char| !c.is_alphanumeric()),
        None => return false,
    };
    QUESTION_STARTS.contains(&first)
}

/// Every whole number in the text, in order, normalised to its digits.
///
/// Thousands separators are dropped, so "1,000" and "1000" compare equal.
/// Decimal points stay, so "3.5" and "35" are different.
fn numbers_in(text: &str) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut current = String::new();
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_digit() {
            current.push(c);
        } else if matches!(c, ',' | '.')
            && !current.is_empty()
            && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit())
        {
            // Drop a thousands separator, keep a decimal point.
            if c == '.' {
                current.push(c);
            }
        } else if !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
        i += 1;
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Email addresses and web addresses found in the text.
fn entities_in(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in text.split_whitespace() {
        let candidate = token
            .trim_matches(|c: char| !c.is_alphanumeric() && !matches!(c, '@' | '.' | '/' | ':' | '-' | '_' | '#'))
            .trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | ':' | '!' | '?'));
        if candidate.is_empty() {
            continue;
        }
        let is_email = looks_like_email(candidate);
        let is_web = looks_like_web_address(candidate);
        if (is_email || is_web) && !out.iter().any(|e| e.eq_ignore_ascii_case(candidate)) {
            out.push(candidate.to_string());
        }
    }
    out
}

fn looks_like_email(token: &str) -> bool {
    let mut parts = token.split('@');
    let (local, domain) = match (parts.next(), parts.next(), parts.next()) {
        (Some(l), Some(d), None) => (l, d),
        _ => return false,
    };
    !local.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.')
}

fn looks_like_web_address(token: &str) -> bool {
    if token.starts_with("http://") || token.starts_with("https://") || token.starts_with("www.") {
        return true;
    }
    // A bare domain such as example.com or docs.rs.
    let parts: Vec<&str> = token.split('.').collect();
    if parts.len() < 2 {
        return false;
    }
    let tld = match parts.last() {
        Some(t) => *t,
        None => return false,
    };
    let tld_ok = tld.len() >= 2 && tld.chars().all(|c| c.is_alphabetic());
    let host_ok = parts[0].len() >= 1 && parts[0].chars().all(|c| c.is_alphanumeric() || c == '-');
    tld_ok && host_ok && token.chars().all(|c| !c.is_whitespace())
}
