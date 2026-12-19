use sonor_cleanup::{
    filter_silence, is_near_silent, process, PipelineContext, SILENCE_PEAK_RMS_THRESHOLD,
};
use sonor_core::cleanup::CleanupLevel;
use sonor_core::dictionary::DictSource;
use sonor_core::settings::CleanupMode;
use sonor_core::snippets::{Snippet, SnippetStore};
use sonor_core::types::LlmCleaner;

const LOUD: f32 = 0.5;
const SILENT: f32 = 0.0005;

struct FixedLlm {
    reply: Result<String, String>,
}

impl FixedLlm {
    fn ok(text: &str) -> Self {
        Self {
            reply: Ok(text.to_string()),
        }
    }
    fn err(message: &str) -> Self {
        Self {
            reply: Err(message.to_string()),
        }
    }
}

impl LlmCleaner for FixedLlm {
    fn transform(&mut self, _system_prompt: &str, _text: &str) -> anyhow::Result<String> {
        match &self.reply {
            Ok(text) => Ok(text.clone()),
            Err(e) => anyhow::bail!("{}", e),
        }
    }
}

struct PanicLlm;

impl LlmCleaner for PanicLlm {
    fn transform(&mut self, _system_prompt: &str, _text: &str) -> anyhow::Result<String> {
        panic!("the LLM must not be called in this mode");
    }
}

fn ctx(mode: CleanupMode) -> PipelineContext {
    PipelineContext {
        mode,
        level: CleanupLevel::Light,
        ..PipelineContext::default()
    }
}

fn with_snippet(mut ctx: PipelineContext, trigger: &str, expansion: &str) -> PipelineContext {
    let mut store = SnippetStore::default();
    store.add_or_update(Snippet {
        id: "test".to_string(),
        trigger: trigger.to_string(),
        expansion: expansion.to_string(),
        enabled: true,
        created_at: 0,
    });
    ctx.snippets = store;
    ctx
}

fn with_dictionary(mut ctx: PipelineContext, correct: &str, mishear: &str) -> PipelineContext {
    ctx.dictionary.add(
        correct.to_string(),
        vec![mishear.to_string()],
        DictSource::Manual,
    );
    ctx
}

// ------------------------------------------------------------ task 4: silence

#[test]
fn bracketed_noise_is_always_dropped() {
    assert_eq!(filter_silence("[Music] hello there", LOUD), "hello there");
    assert_eq!(filter_silence("hello there [Applause]", LOUD), "hello there");
    assert_eq!(filter_silence("[BLANK_AUDIO]", LOUD), "");
    assert_eq!(filter_silence("(music) hello", LOUD), "hello");
    assert_eq!(filter_silence("*cough* hello", LOUD), "hello");
    // A parenthesised aside that is real speech stays.
    assert_eq!(
        filter_silence("hello (the second one) there", LOUD),
        "hello (the second one) there"
    );
}

#[test]
fn invented_phrases_are_dropped_only_when_near_silent() {
    for phrase in ["Thank you.", "thanks", "Bye", "you", "Thank you very much!"] {
        assert_eq!(
            filter_silence(phrase, SILENT),
            "",
            "near-silent {:?} should be dropped",
            phrase
        );
        assert!(
            !filter_silence(phrase, LOUD).is_empty(),
            "loud {:?} should be kept",
            phrase
        );
    }
}

#[test]
fn normal_speech_on_a_silent_clip_is_kept() {
    assert_eq!(
        filter_silence("Send the report to Sam", SILENT),
        "Send the report to Sam"
    );
}

#[test]
fn threshold_is_one_named_constant() {
    assert!(is_near_silent(0.0));
    assert!(is_near_silent(SILENCE_PEAK_RMS_THRESHOLD));
    assert!(!is_near_silent(SILENCE_PEAK_RMS_THRESHOLD * 10.0));
    assert!(is_near_silent(f32::NAN));
    assert!(SILENCE_PEAK_RMS_THRESHOLD > 0.0);
    assert!(SILENCE_PEAK_RMS_THRESHOLD < 0.1);
}

#[test]
fn near_silent_hallucination_produces_empty_text() {
    let out = process("Thank you.", SILENT, &ctx(CleanupMode::Local), None);
    assert_eq!(out.text, "");
    assert!(!out.used_fallback);
}

// ------------------------------------------------- task 5: modes and ordering

#[test]
fn raw_mode_returns_text_without_rules() {
    let out = process("Um, hello there", LOUD, &ctx(CleanupMode::Raw), None);
    assert_eq!(out.text, "Um, hello there");
    assert!(!out.used_fallback);
}

#[test]
fn rules_mode_never_calls_the_llm() {
    let mut llm = PanicLlm;
    let out = process(
        "Um, hello there",
        LOUD,
        &ctx(CleanupMode::RulesOnly),
        Some(&mut llm),
    );
    assert_eq!(out.text, "Hello there");
    assert!(!out.used_fallback);
}

#[test]
fn dictionary_fixes_the_word_before_snippets_expand() {
    let context = with_snippet(with_dictionary(ctx(CleanupMode::RulesOnly), "my email", "my e mail"), "my email", "me@example.com");
    let out = process("um, write to my e mail", LOUD, &context, None);
    assert_eq!(out.text, "Write to me@example.com");
}

#[test]
fn dictionary_fixes_mishearings_before_cleanup() {
    let context = with_dictionary(ctx(CleanupMode::RulesOnly), "PyTorch", "pie torch");
    let out = process("um, I use pie torch daily", LOUD, &context, None);
    assert_eq!(out.text, "I use PyTorch daily");
}

#[test]
fn snippets_expand_in_raw_mode_too() {
    let context = with_snippet(ctx(CleanupMode::Raw), "my email", "me@example.com");
    let out = process("send it to my email", LOUD, &context, None);
    assert_eq!(out.text, "send it to me@example.com");
}

#[test]
fn local_mode_uses_the_llm_answer_when_it_passes_the_gates() {
    let mut llm = FixedLlm::ok("Hello there, friend.");
    let out = process(
        "Um, hello there, friend.",
        LOUD,
        &ctx(CleanupMode::Local),
        Some(&mut llm),
    );
    assert_eq!(out.text, "Hello there, friend.");
    assert!(!out.used_fallback);
}

#[test]
fn local_mode_falls_back_to_rules_when_the_llm_fails() {
    let mut llm = FixedLlm::err("model crashed");
    let out = process(
        "Um, hello there",
        LOUD,
        &ctx(CleanupMode::Local),
        Some(&mut llm),
    );
    assert_eq!(out.text, "Hello there");
    assert!(out.used_fallback);
}

#[test]
fn local_mode_falls_back_when_the_answer_is_rejected() {
    // Answers the speaker instead of cleaning the words.
    let mut llm = FixedLlm::ok("Sure, here is your text: Hello there");
    let out = process(
        "Um, hello there",
        LOUD,
        &ctx(CleanupMode::Local),
        Some(&mut llm),
    );
    assert_eq!(out.text, "Hello there");
    assert!(out.used_fallback);

    // Drops too much of the text.
    let mut llm = FixedLlm::ok("Hi.");
    let out = process(
        "Um, I was thinking that we should probably go to the store later to buy some milk",
        LOUD,
        &ctx(CleanupMode::Local),
        Some(&mut llm),
    );
    assert!(out.used_fallback);
    assert!(out.text.starts_with("I was thinking"));

    // Drops a number the speaker said.
    let mut llm = FixedLlm::ok("Call me tomorrow.");
    let out = process(
        "Um, call me at 9876543210 tomorrow",
        LOUD,
        &ctx(CleanupMode::Local),
        Some(&mut llm),
    );
    assert!(out.used_fallback);
    assert!(out.text.contains("9876543210"));
}

#[test]
fn local_mode_falls_back_when_the_answer_is_empty() {
    let mut llm = FixedLlm::ok("   ");
    let out = process(
        "Um, hello there",
        LOUD,
        &ctx(CleanupMode::Local),
        Some(&mut llm),
    );
    assert_eq!(out.text, "Hello there");
    assert!(out.used_fallback);
}

#[test]
fn local_mode_without_a_model_falls_back_to_rules() {
    let out = process("Um, hello there", LOUD, &ctx(CleanupMode::Local), None);
    assert_eq!(out.text, "Hello there");
    assert!(out.used_fallback);
}

#[test]
fn local_mode_with_level_none_skips_the_llm() {
    let mut context = ctx(CleanupMode::Local);
    context.level = CleanupLevel::None;
    let mut llm = PanicLlm;
    let out = process("Um, hello there", LOUD, &context, Some(&mut llm));
    assert_eq!(out.text, "Hello there");
    assert!(!out.used_fallback);
}

#[test]
fn openai_and_anthropic_fall_back_to_rules_and_say_so() {
    let mut llm = PanicLlm;
    let out = process(
        "Um, hello there",
        LOUD,
        &ctx(CleanupMode::OpenAi),
        Some(&mut llm),
    );
    assert_eq!(out.text, "Hello there");
    assert!(out.used_fallback);

    let out = process(
        "Um, hello there",
        LOUD,
        &ctx(CleanupMode::Anthropic),
        None,
    );
    assert_eq!(out.text, "Hello there");
    assert!(out.used_fallback);
}

// ------------------------------------------------------------- robustness

#[test]
fn process_never_panics_on_odd_input() {
    let context = with_dictionary(
        with_snippet(ctx(CleanupMode::Local), "my email", "me@example.com"),
        "PyTorch",
        "pie torch",
    );

    for raw in [
        "",
        "   ",
        "😀😀😀",
        "नमस्ते मित्र, कैसे हो",
        "İstanbul'da hava çok güzel, tamam mı?",
        "İ",
        "🚀 [Music] 🚀",
        "a\u{0}b",
        "\n\n\n",
    ] {
        let out = process(raw, LOUD, &context, None);
        assert!(out.text.len() <= raw.len() * 4 + 64);
        let out = process(raw, SILENT, &context, None);
        assert!(out.text.len() <= raw.len() * 4 + 64);
        let out = process(raw, LOUD, &ctx(CleanupMode::Raw), None);
        assert!(out.text.len() <= raw.len() * 4 + 64);
    }
}

#[test]
fn process_handles_ten_thousand_words() {
    let mut raw = String::new();
    for i in 0..10_000 {
        if i % 7 == 0 {
            raw.push_str("um ");
        } else {
            raw.push_str("word ");
        }
    }
    raw.push_str("please email me at sam@studio.example or visit https://example.com/docs about 4242 items");

    let context = with_dictionary(
        with_snippet(ctx(CleanupMode::Local), "my email", "me@example.com"),
        "PyTorch",
        "pie torch",
    );

    let out = process(&raw, LOUD, &context, None);
    assert!(out.text.contains("sam@studio.example"));
    assert!(out.text.contains("4242"));
    assert!(!out.text.to_lowercase().contains(" um "));
    assert!(out.used_fallback);

    let out = process(&raw, LOUD, &ctx(CleanupMode::RulesOnly), None);
    assert!(out.text.contains("4242"));
    assert!(!out.text.to_lowercase().contains(" um "));
}

// --- Round 3: cases reported after testing the round 2 fix ---

#[test]
fn unclosed_bracket_keeps_the_rest_of_the_text() {
    assert_eq!(
        filter_silence("set array [ zero and then save the file", LOUD),
        "set array [ zero and then save the file"
    );
    let out = process(
        "set array [ zero and then save the file",
        LOUD,
        &ctx(CleanupMode::RulesOnly),
        None,
    );
    assert_eq!(out.text, "Set array [ zero and then save the file");
}

#[test]
fn code_brackets_are_not_noise() {
    assert_eq!(filter_silence("use items[0] here", LOUD), "use items[0] here");
    let out = process("use items[0] here", LOUD, &ctx(CleanupMode::RulesOnly), None);
    assert_eq!(out.text, "Use items[0] here");
    assert_eq!(
        filter_silence("see [Note] and array[1]", LOUD),
        "see [Note] and array[1]"
    );
}

#[test]
fn line_breaks_survive_the_silence_step() {
    assert_eq!(
        filter_silence("first line\nsecond line", LOUD),
        "first line\nsecond line"
    );
    let out = process("first line\nsecond line", LOUD, &ctx(CleanupMode::Raw), None);
    assert_eq!(out.text, "first line\nsecond line");
    assert_eq!(
        filter_silence("[Music]\nhello\n\nworld", LOUD),
        "hello\n\nworld"
    );
    assert_eq!(
        filter_silence("first line\r\nsecond line", LOUD),
        "first line\r\nsecond line"
    );
}

#[test]
fn snippet_text_is_pasted_exactly_as_saved() {
    let context = with_snippet(ctx(CleanupMode::RulesOnly), "my site", "https://example.com/a");
    let out = process("um, my site", LOUD, &context, None);
    assert_eq!(out.text, "https://example.com/a");

    let context = with_snippet(ctx(CleanupMode::RulesOnly), "my email", "sam@example.com");
    let out = process("my email", LOUD, &context, None);
    assert_eq!(out.text, "sam@example.com");

    let context = with_snippet(ctx(CleanupMode::RulesOnly), "table", "a  |  b");
    let out = process("table, um, c", LOUD, &context, None);
    assert_eq!(out.text, "a  |  b, c");
}

#[test]
fn llm_output_that_drops_a_snippet_trigger_is_rejected() {
    let context = with_snippet(ctx(CleanupMode::Local), "my email", "sam@example.com");
    let mut llm = FixedLlm::ok("Send it there.");
    let out = process("send it to my email", LOUD, &context, Some(&mut llm));
    assert!(out.used_fallback);
    assert_eq!(out.text, "Send it to sam@example.com");
}

#[test]
fn llm_output_that_keeps_the_trigger_is_accepted_and_expanded_last() {
    let context = with_snippet(ctx(CleanupMode::Local), "my email", "sam@example.com");
    let mut llm = FixedLlm::ok("Send it to my email, please.");
    let out = process(
        "um, send it to my email please",
        LOUD,
        &context,
        Some(&mut llm),
    );
    assert!(!out.used_fallback);
    assert_eq!(out.text, "Send it to sam@example.com, please.");
}

// --- Round 4: number words become digits ---

#[test]
fn number_words_become_digits_in_every_mode() {
    // Raw mode converts too.
    let out = process("page twenty two", LOUD, &ctx(CleanupMode::Raw), None);
    assert_eq!(out.text, "page 22");

    let out = process("page twenty two", LOUD, &ctx(CleanupMode::RulesOnly), None);
    assert_eq!(out.text, "Page 22");

    let out = process("um, fifty three", LOUD, &ctx(CleanupMode::RulesOnly), None);
    assert_eq!(out.text, "53");

    let out = process("seven thirty pm", LOUD, &ctx(CleanupMode::OpenAi), None);
    assert_eq!(out.text, "7:30 pm");
    assert!(out.used_fallback);
}

#[test]
fn text_with_digits_is_not_changed() {
    let raw = "load 3 files and twenty one things";
    let out = process(raw, LOUD, &ctx(CleanupMode::Raw), None);
    assert_eq!(out.text, raw);
}

#[test]
fn number_conversion_keeps_line_breaks() {
    let out = process(
        "page twenty\npage thirty",
        LOUD,
        &ctx(CleanupMode::Raw),
        None,
    );
    assert_eq!(out.text, "page 20\npage 30");

    let out = process("first line\nsecond line", LOUD, &ctx(CleanupMode::Raw), None);
    assert_eq!(out.text, "first line\nsecond line");
}

#[test]
fn dictionary_entries_with_number_words_still_match() {
    // Mishearing written with number words, saved spelling uses digits.
    let context = with_dictionary(ctx(CleanupMode::RulesOnly), "Room 101", "room one oh one");
    let out = process("book room one oh one", LOUD, &context, None);
    assert_eq!(out.text, "Book Room 101");

    // Saved spelling written with number words, and no mishearing at all.
    let mut context = ctx(CleanupMode::RulesOnly);
    context.dictionary.add(
        "Chapter Three".to_string(),
        vec![],
        DictSource::Manual,
    );
    let out = process("open chapter three", LOUD, &context, None);
    assert_eq!(out.text, "Open Chapter Three");

    // A mishearing that stays words even after conversion (rtx forty ninety).
    let context = with_dictionary(ctx(CleanupMode::RulesOnly), "RTX 4090", "rtx forty ninety");
    let out = process("buy an rtx forty ninety", LOUD, &context, None);
    assert_eq!(out.text, "Buy an RTX 4090");
}

#[test]
fn snippet_triggers_with_number_words_still_match() {
    let context = with_snippet(ctx(CleanupMode::RulesOnly), "chapter three", "Chapter 3: Getting Started");
    let out = process("open chapter three", LOUD, &context, None);
    assert_eq!(out.text, "Open Chapter 3: Getting Started");

    let context = with_snippet(ctx(CleanupMode::RulesOnly), "my number", "555 0100");
    let out = process("call my number", LOUD, &context, None);
    assert_eq!(out.text, "Call 555 0100");
}

#[test]
fn llm_must_keep_a_number_word_trigger() {
    let context = with_snippet(ctx(CleanupMode::Local), "chapter three", "Chapter 3: Getting Started");
    let mut llm = FixedLlm::ok("Open the chapter.");
    let out = process("open chapter three", LOUD, &context, Some(&mut llm));
    assert!(out.used_fallback);
    assert_eq!(out.text, "Open Chapter 3: Getting Started");
}
