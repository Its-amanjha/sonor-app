use sonor_core::cleanup::{evaluate_gates, CleanupLevel};
use sonor_core::dictionary::DictionaryStore;
use sonor_core::settings::CleanupMode;
use sonor_core::snippets::SnippetStore;
use sonor_core::types::LlmCleaner;

use crate::numbers;
use crate::rules::{CleanupProvider, RuleBasedProvider};

/// Clips whose loudest short-window RMS is at or below this level count as
/// near silence. Whisper sometimes invents short phrases like "Thank you."
/// or "Bye." from silence, so those phrases are dropped only below this level.
/// pi-inf will help tune this constant.
pub const SILENCE_PEAK_RMS_THRESHOLD: f32 = 0.01;

/// Short phrases speech recognition invents when the clip is near silent.
const SILENT_HALLUCINATIONS: &[&str] = &[
    "thank you",
    "thank you very much",
    "thank you for watching",
    "thanks",
    "thanks a lot",
    "thanks for watching",
    "bye",
    "bye bye",
    "goodbye",
    "you",
    "please subscribe",
    "subtitles by",
];

/// Words that mark a bracketed or starred segment as noise, not speech.
const NOISE_WORDS: &[&str] = &[
    "music",
    "music playing",
    "laughter",
    "laughs",
    "applause",
    "silence",
    "noise",
    "background noise",
    "cough",
    "coughing",
    "sigh",
    "sighs",
    "inaudible",
    "blank_audio",
    "crosstalk",
    "static",
    "cheering",
    "beep",
    "ringing",
    "whispering",
];

const DEFAULT_SYSTEM_PROMPT: &str = "You are a voice dictation cleanup assistant. \
Fix punctuation and capitalization and remove filler words. Keep the speaker's own \
words and meaning, keep all names, numbers, addresses and links, and output only the \
cleaned text. Never answer questions and never add commentary.";

/// Everything `process` needs to know about the user's setup.
#[derive(Debug, Clone)]
pub struct PipelineContext {
    pub mode: CleanupMode,
    pub level: CleanupLevel,
    pub dictionary: DictionaryStore,
    pub snippets: SnippetStore,
    /// Prompt sent to a local LLM when it is used.
    pub system_prompt: String,
}

impl Default for PipelineContext {
    fn default() -> Self {
        Self {
            mode: CleanupMode::default(),
            level: CleanupLevel::default(),
            dictionary: DictionaryStore::default(),
            snippets: SnippetStore::default(),
            system_prompt: DEFAULT_SYSTEM_PROMPT.to_string(),
        }
    }
}

/// The result of the text pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PipelineOutput {
    /// Text ready to paste.
    pub text: String,
    /// True when the chosen cleanup engine was unavailable or its answer was
    /// rejected (OpenAI and Anthropic modes today, or a local model that failed
    /// or broke the safety check) and the rule-based cleaner was used instead.
    /// The UI can mention this to the user.
    pub used_fallback: bool,
}

/// Turn a raw transcript into the text that gets pasted.
///
/// Order: silence check, number words to digits, dictionary, cleanup for the
/// chosen mode, safety check, snippets. Snippets are expanded last so the text
/// the user saved is pasted exactly, without the cleaner touching it. Never
/// panics and never calls the model outside Local mode.
pub fn process(
    raw: &str,
    clip_peak_rms: f32,
    ctx: &PipelineContext,
    llm: Option<&mut dyn LlmCleaner>,
) -> PipelineOutput {
    let empty = || PipelineOutput {
        text: String::new(),
        used_fallback: false,
    };

    // 1. Silence check: bracketed noise always goes, invented phrases go only
    //    when the clip was near silent.
    let after_silence = filter_silence(raw, clip_peak_rms);
    if after_silence.trim().is_empty() {
        return empty();
    }

    // 2. The model writes numbers as words, so "fifty three" becomes "53".
    //    Text that already has digits is left untouched. This runs in every
    //    mode, Raw included.
    let after_numbers = if after_silence.chars().any(|c| c.is_ascii_digit()) {
        after_silence.clone()
    } else {
        numbers::to_digits(&after_silence)
    };

    // 3. Dictionary: fix known mishearings. Entries and mishearings written
    //    with number words still match: mishearings are also compared in digit
    //    form, and when that finds nothing the original text is tried.
    let digit_dictionary = dictionary_with_numbers(&ctx.dictionary);
    let mut after_dictionary = digit_dictionary.apply(&after_numbers);
    if after_dictionary == after_numbers {
        // No digit-form mishearing matched: try the original number-word text
        // so an entry written with number words still works. Keep the digits
        // when that changes nothing either.
        let original = ctx.dictionary.apply(&after_silence);
        if original != after_silence {
            after_dictionary = original;
        }
    }
    let prepared = after_dictionary.trim().to_string();
    if prepared.is_empty() {
        return empty();
    }

    // 3. Cleanup for the chosen mode, then 4. the safety check on any model
    //    output (rejected output falls back to the rules).
    let (cleaned, used_fallback) = match ctx.mode {
        CleanupMode::Raw => (prepared.clone(), false),
        CleanupMode::RulesOnly => (rules_cleanup(&prepared), false),
        CleanupMode::OpenAi | CleanupMode::Anthropic => {
            // Remote cleanup is not built yet: use the rules and say so.
            (rules_cleanup(&prepared), true)
        }
        CleanupMode::Local => {
            if ctx.level.bypasses_llm() {
                (rules_cleanup(&prepared), false)
            } else {
                match llm {
                    Some(cleaner) => {
                        let prompt = build_system_prompt(ctx);
                        match cleaner.transform(&prompt, &prepared) {
                            Ok(candidate) => {
                                let candidate = candidate.trim().to_string();
                                let accepted = !candidate.is_empty()
                                    && evaluate_gates(&prepared, &candidate).passed()
                                    && !lost_snippet_trigger(&prepared, &candidate, ctx);
                                if accepted {
                                    (candidate, false)
                                } else {
                                    (rules_cleanup(&prepared), true)
                                }
                            }
                            Err(_) => (rules_cleanup(&prepared), true),
                        }
                    }
                    None => (rules_cleanup(&prepared), true),
                }
            }
        }
    };

    // 5. Snippets last: the saved expansion is pasted exactly as written.
    //    A trigger written with number words still matches the digit text.
    PipelineOutput {
        text: snippets_with_numbers(&ctx.snippets).expand(&cleaned),
        used_fallback,
    }
}

/// A copy of the dictionary whose mishearings are also written in digit form,
/// so a mishearing like "room one oh one" matches "room 101".
fn dictionary_with_numbers(store: &DictionaryStore) -> DictionaryStore {
    let mut copy = store.clone();
    for entry in &mut copy.entries {
        for mishear in &mut entry.mishears {
            *mishear = numbers::to_digits(mishear);
        }
    }
    copy
}

/// A copy of the snippets whose triggers are also written in digit form, so a
/// trigger like "chapter three" matches "chapter 3".
fn snippets_with_numbers(store: &SnippetStore) -> SnippetStore {
    let mut copy = store.clone();
    for snippet in &mut copy.snippets {
        snippet.trigger = numbers::to_digits(&snippet.trigger);
    }
    copy
}

/// True when the model dropped a snippet trigger that was in its input.
/// Without the trigger the user's saved text would never be inserted.
fn lost_snippet_trigger(before: &str, after: &str, ctx: &PipelineContext) -> bool {
    let before_lc = before.to_lowercase();
    let after_lc = after.to_lowercase();
    ctx.snippets.snippets.iter().any(|s| {
        if !s.enabled {
            return false;
        }
        let trigger = s.trigger.trim().to_lowercase();
        if trigger.is_empty() {
            return false;
        }
        let digit_trigger = numbers::to_digits(&trigger).to_lowercase();
        let in_before = before_lc.contains(&trigger) || before_lc.contains(&digit_trigger);
        let in_after = after_lc.contains(&trigger) || after_lc.contains(&digit_trigger);
        in_before && !in_after
    })
}

/// True when the clip's loudest level is too quiet to be real speech.
/// NaN counts as silence.
pub fn is_near_silent(clip_peak_rms: f32) -> bool {
    !(clip_peak_rms > SILENCE_PEAK_RMS_THRESHOLD)
}

/// Drop bracketed noise such as `[Music]`, and invented phrases when the clip
/// was near silent.
pub fn filter_silence(raw: &str, clip_peak_rms: f32) -> String {
    let without_noise = strip_bracketed_noise(raw);
    if without_noise.is_empty() {
        return String::new();
    }
    if !is_near_silent(clip_peak_rms) {
        return without_noise;
    }
    if SILENT_HALLUCINATIONS
        .iter()
        .any(|phrase| *phrase == normalize_phrase(&without_noise))
    {
        return String::new();
    }
    without_noise
}

/// Rule-based cleanup that never panics on the dictation path.
fn rules_cleanup(text: &str) -> String {
    match RuleBasedProvider::new().cleanup(text) {
        Ok(cleaned) => cleaned,
        Err(_) => text.to_string(),
    }
}

fn build_system_prompt(ctx: &PipelineContext) -> String {
    let modifier = ctx.level.modifier();
    if modifier.is_empty() {
        ctx.system_prompt.clone()
    } else {
        format!("{}\n{}", ctx.system_prompt, modifier)
    }
}

/// Remove `[...]`, `(...)` and `*...*` segments whose content is a known noise
/// word. Brackets that hold real content, or that never close, are left alone.
/// Line breaks are kept.
fn strip_bracketed_noise(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for raw_line in text.split('\n') {
        // Keep Windows line endings intact.
        let (line, has_cr) = match raw_line.strip_suffix('\r') {
            Some(stripped) => (stripped, true),
            None => (raw_line, false),
        };
        let cleaned = clean_noise_line(line);
        if cleaned.is_empty() && !line.trim().is_empty() {
            // The line was nothing but noise, so drop it.
            continue;
        }
        if has_cr {
            lines.push(format!("{cleaned}\r"));
        } else {
            lines.push(cleaned);
        }
    }
    lines.join("\n")
}

/// Clean one line: drop noise markers and squeeze the leftover spaces.
fn clean_noise_line(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut kept = String::with_capacity(line.len());
    let mut i = 0usize;

    while i < chars.len() {
        let c = chars[i];
        let closer = match c {
            '[' => Some(']'),
            '(' => Some(')'),
            '*' => Some('*'),
            _ => None,
        };

        let closer = match closer {
            Some(closer) => closer,
            None => {
                kept.push(c);
                i += 1;
                continue;
            }
        };

        // Find the closing marker on this line.
        let mut close = None;
        let mut j = i + 1;
        while j < chars.len() {
            if chars[j] == closer {
                close = Some(j);
                break;
            }
            j += 1;
        }

        match close {
            Some(close) => {
                let inner: String = chars[i + 1..close].iter().collect();
                if is_noise_word(&inner) {
                    kept.push(' ');
                } else {
                    for &k in &chars[i..=close] {
                        kept.push(k);
                    }
                }
                i = close + 1;
            }
            None => {
                // Never closed: keep the rest of the line exactly as spoken.
                kept.push(c);
                i += 1;
            }
        }
    }

    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_noise_word(inner: &str) -> bool {
    let normalized = normalize_phrase(inner);
    NOISE_WORDS
        .iter()
        .any(|w| normalize_phrase(w) == normalized)
}

/// Lowercase, keep only letters and digits, and collapse whitespace.
fn normalize_phrase(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_alphanumeric() {
            for lower in c.to_lowercase() {
                out.push(lower);
            }
        } else {
            out.push(' ');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
