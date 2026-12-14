use sonor_core::cleanup::{evaluate_gates, CleanupLevel};
use sonor_core::dictionary::DictionaryStore;
use sonor_core::settings::CleanupMode;
use sonor_core::snippets::SnippetStore;
use sonor_core::types::LlmCleaner;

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
/// Order: silence check, dictionary, snippets, cleanup for the chosen mode,
/// safety check. Never panics and never calls the model outside Local mode.
pub fn process(
    raw: &str,
    clip_peak_rms: f32,
    ctx: &PipelineContext,
    llm: Option<&mut dyn LlmCleaner>,
) -> PipelineOutput {
    // 1. Silence check: bracketed noise always goes, invented phrases go only
    //    when the clip was near silent.
    let after_silence = filter_silence(raw, clip_peak_rms);
    if after_silence.trim().is_empty() {
        return PipelineOutput {
            text: String::new(),
            used_fallback: false,
        };
    }

    // 2. Dictionary: fix known mishearings.
    let after_dictionary = ctx.dictionary.apply(&after_silence);

    // 3. Snippets: expand saved triggers.
    let prepared = ctx.snippets.expand(&after_dictionary);
    let prepared = prepared.trim().to_string();
    if prepared.is_empty() {
        return PipelineOutput {
            text: String::new(),
            used_fallback: false,
        };
    }

    // 4. Cleanup for the chosen mode, then 5. the safety check on any model
    //    output (rejected output falls back to the rules).
    match ctx.mode {
        CleanupMode::Raw => PipelineOutput {
            text: prepared,
            used_fallback: false,
        },
        CleanupMode::RulesOnly => PipelineOutput {
            text: rules_cleanup(&prepared),
            used_fallback: false,
        },
        CleanupMode::OpenAi | CleanupMode::Anthropic => {
            // Remote cleanup is not built yet: use the rules and say so.
            PipelineOutput {
                text: rules_cleanup(&prepared),
                used_fallback: true,
            }
        }
        CleanupMode::Local => {
            if ctx.level.bypasses_llm() {
                return PipelineOutput {
                    text: rules_cleanup(&prepared),
                    used_fallback: false,
                };
            }
            match llm {
                Some(cleaner) => {
                    let prompt = build_system_prompt(ctx);
                    match cleaner.transform(&prompt, &prepared) {
                        Ok(candidate) => {
                            let candidate = candidate.trim().to_string();
                            let accepted = !candidate.is_empty()
                                && evaluate_gates(&prepared, &candidate).passed();
                            if accepted {
                                PipelineOutput {
                                    text: candidate,
                                    used_fallback: false,
                                }
                            } else {
                                PipelineOutput {
                                    text: rules_cleanup(&prepared),
                                    used_fallback: true,
                                }
                            }
                        }
                        Err(_) => PipelineOutput {
                            text: rules_cleanup(&prepared),
                            used_fallback: true,
                        },
                    }
                }
                None => PipelineOutput {
                    text: rules_cleanup(&prepared),
                    used_fallback: true,
                },
            }
        }
    }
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

/// Remove `[ ... ]` segments and starred or parenthesised noise markers, then
/// squeeze the leftover whitespace into single spaces.
fn strip_bracketed_noise(text: &str) -> String {
    let mut kept = String::with_capacity(text.len());
    let mut chars = text.chars();

    while let Some(c) = chars.next() {
        match c {
            '[' => {
                // Everything up to the closing bracket is noise.
                for inner in chars.by_ref() {
                    if inner == ']' {
                        break;
                    }
                }
                kept.push(' ');
            }
            '(' | '*' => {
                let closer = if c == '(' { ')' } else { '*' };
                let mut inner = String::new();
                let mut closed = false;
                for n in chars.by_ref() {
                    if n == closer {
                        closed = true;
                        break;
                    }
                    inner.push(n);
                }
                if closed && is_noise_word(&inner) {
                    kept.push(' ');
                } else {
                    kept.push(c);
                    kept.push_str(&inner);
                    if closed {
                        kept.push(closer);
                    }
                }
            }
            ']' => {
                // Stray closing bracket: drop it.
            }
            _ => kept.push(c),
        }
    }

    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_noise_word(inner: &str) -> bool {
    let normalized = normalize_phrase(inner);
    NOISE_WORDS.iter().any(|w| *w == normalized)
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
