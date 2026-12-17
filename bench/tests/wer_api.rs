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
