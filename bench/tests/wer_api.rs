//! Integration tests for the public scoring API, plus a structural check on
//! the 20 dictation sentences the user may record in `bench/private/`.
//!
//! NOT COMPILED yet (round 1: no Rust toolchain installed).

use sonor_bench::{corpus_word_error_rate, normalize, word_error_rate};

const DICTATION_SENTENCES: &str = include_str!("../dictation-sentences.tsv");

#[test]
fn normalize_is_idempotent() {
    for text in [
        "The quarterly total came to 41,500 dollars after the 12 percent discount.",
        "Version 2.4.1 fixes issue 813 and cuts startup time to 180 milliseconds.",
        "Don't stop — keep going, Mei-Ling!",
        "one hundred and five",
    ] {
        let once = normalize(text);
        let twice = normalize(&once);
        assert_eq!(once, twice, "normalize is not stable for: {text}");
    }
}

#[test]
fn reference_vs_every_kind_of_model_output_shape() {
    // A digit-form hypothesis against a word-form reference must score 0.
    let reference = "I need twenty four copies signed by Friday.";
    let hypothesis = "i need 24 copies signed by friday";
    let score = word_error_rate(reference, hypothesis);
    assert_eq!(score.counts.errors(), 0, "score: {score:?}");
}

#[test]
fn a_wrong_number_is_one_error() {
    let score = word_error_rate("set the timeout to 180 milliseconds", "set the timeout to 118 milliseconds");
    assert_eq!(score.counts.substitutions, 1);
    assert_eq!(score.counts.deletions, 0);
    assert_eq!(score.counts.insertions, 0);
}

#[test]
fn corpus_beats_one_utterance_alone() {
    let pairs = [
        ("hold the key and speak", "hold the key and speak"),
        ("release to paste the text", "release to paste text"),
    ];
    let corpus = corpus_word_error_rate(&pairs);
    assert_eq!(corpus.utterances, 2);
    assert_eq!(corpus.reference_words, 10);
    assert_eq!(corpus.counts.errors(), 1);
    assert!((corpus.wer - 1.0 / 10.0).abs() < 1e-9, "wer: {}", corpus.wer);
}

#[test]
fn dictation_sentences_file_has_twenty_rows() {
    let rows: Vec<&str> = DICTATION_SENTENCES
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect();

    assert_eq!(rows.len(), 20, "expected 20 dictation sentences");

    let mut ids: Vec<&str> = Vec::new();
    let mut kinds: Vec<&str> = Vec::new();

    for row in &rows {
        let mut fields = row.split('\t');
        let id = fields.next().expect("id column");
        let kind = fields.next().expect("kind column");
        let text = fields.next().expect("sentence column");
        assert!(fields.next().is_none(), "row has extra columns: {row}");
        assert!(!id.is_empty(), "empty id in row: {row}");
        assert!(!text.is_empty(), "empty sentence in row: {row}");
        ids.push(id);
        kinds.push(kind);
    }

    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 20, "ids must be unique");

    assert_eq!(
        kinds.iter().filter(|k| **k == "whisper").count(),
        1,
        "exactly one whisper sentence"
    );
    assert_eq!(
        kinds.iter().filter(|k| **k == "long").count(),
        1,
        "exactly one long sentence"
    );
    assert!(kinds.iter().any(|k| *k == "name"), "at least one name sentence");
    assert!(kinds.iter().any(|k| *k == "number"), "at least one number sentence");
    assert!(kinds.iter().any(|k| *k == "code"), "at least one code-term sentence");
}

#[test]
fn same_speech_scores_zero_for_every_required_pair() {
    let pairs = [
        ("at seven thirty", "at 7:30"),
        ("one two three", "1 2 3"),
        ("12 percent", "12%"),
        ("41,500 dollars", "$41,500"),
        ("mister smith", "Mr. Smith"),
        ("Dr. Mensah", "Doctor Mensah"),
        ("main dot rs", "main.rs"),
        (
            "anastasia dot kowalski at example dot com",
            "anastasia.kowalski@example.com",
        ),
        ("feature slash hotkey paste", "feature/hotkey-paste"),
    ];

    for (spoken, written) in pairs {
        let score = word_error_rate(spoken, written);
        assert_eq!(
            score.counts.errors(),
            0,
            "{spoken:?} vs {written:?} -> {} vs {} ({score:?})",
            normalize(spoken),
            normalize(written)
        );
    }
}

#[test]
fn dictation_sentences_match_written_model_output() {
    // The reference sentences are written the way a person would dictate them;
    // a model may output the written form instead. Both must score 0 errors.
    let pairs = [
        (
            "Send the report to anastasia dot kowalski at example dot com.",
            "Send the report to anastasia.kowalski@example.com.",
        ),
        (
            "Open main dot rs in src tauri and comment out the tray icon block.",
            "Open main.rs in src-tauri and comment out the tray icon block.",
        ),
        (
            "I need twenty four copies of the contract signed by Friday.",
            "I need 24 copies of the contract signed by Friday.",
        ),
        (
            "The quarterly total came to 41,500 dollars after the 12 percent discount.",
            "The quarterly total came to $41,500 after the 12% discount.",
        ),
        (
            "The meeting moved to 9:45 in the Alder room on the second floor.",
            "The meeting moved to nine forty five in the Alder room on the second floor.",
        ),
        (
            "Add a note for Dr. Mensah and copy Mei-Ling on the email.",
            "Add a note for Doctor Mensah and copy Mei-Ling on the email.",
        ),
        (
            "Book a table for four at Giovanni's on Thursday at seven thirty.",
            "Book a table for four at Giovanni's on Thursday at 7:30.",
        ),
    ];

    for (reference, hypothesis) in pairs {
        let score = word_error_rate(reference, hypothesis);
        assert_eq!(
            score.counts.errors(),
            0,
            "{reference:?} vs {hypothesis:?} -> {} vs {} ({score:?})",
            normalize(reference),
            normalize(hypothesis)
        );
    }
}

#[test]
fn round_three_pairs_score_zero_errors() {
    let pairs = [
        ("between two and three days", "between 2 and 3 days"),
        ("ten million people", "10 million people"),
        ("five million dollars", "$5 million"),
        ("in twenty twenty six", "in 2026"),
        ("the twenty first of may", "the 21st of May"),
        ("okay", "OK"),
        ("e mail", "email"),
        ("one hundred and five", "105"),
    ];

    for (spoken, written) in pairs {
        let score = word_error_rate(spoken, written);
        assert_eq!(
            score.counts.errors(),
            0,
            "{spoken:?} vs {written:?} -> {} vs {} ({score:?})",
            normalize(spoken),
            normalize(written)
        );
    }
}

#[test]
fn different_numbers_still_count_as_errors() {
    // Two separate digits are not the same as the two-digit number.
    let score = word_error_rate("2 3", "23");
    assert!(score.counts.errors() > 0, "score: {score:?}");

    // A wrong number word is one substitution.
    let score = word_error_rate("twenty one pilots", "twenty two pilots");
    assert_eq!(score.counts.substitutions, 1);
    assert_eq!(score.counts.errors(), 1);

    // Different magnitudes are an error.
    let score = word_error_rate("five million dollars", "five thousand dollars");
    assert!(score.counts.errors() > 0, "score: {score:?}");

    // A wrong year is an error.
    let score = word_error_rate("in twenty twenty six", "in 2025");
    assert!(score.counts.errors() > 0, "score: {score:?}");

    // A missing "and" in separate numbers is an error.
    let score = word_error_rate("between two and three days", "between two three days");
    assert!(score.counts.errors() > 0, "score: {score:?}");

    // A different ordinal is an error.
    let score = word_error_rate("the twenty first of may", "the 22nd of May");
    assert!(score.counts.errors() > 0, "score: {score:?}");
}
