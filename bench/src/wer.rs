//! Word error rate over normalized text.
//!
//! Every string is passed through [`crate::normalize`] first, so both the
//! reference transcript and every model's hypothesis are compared under the
//! same rules (lowercase, no punctuation, numbers written one way).
//!
//! NOT COMPILED yet (round 1: no Rust toolchain installed).

use crate::normalize::normalize;

/// Edit counts between a reference and a hypothesis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WerCounts {
    pub substitutions: usize,
    pub deletions: usize,
    pub insertions: usize,
}

impl WerCounts {
    /// Substitutions + deletions + insertions.
    pub fn errors(&self) -> usize {
        self.substitutions + self.deletions + self.insertions
    }
}

/// Word error rate for one utterance.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wer {
    pub reference_words: usize,
    pub counts: WerCounts,
    /// `errors / reference_words`, or `0.0` when both sides are empty and
    /// `1.0` when the reference is empty but the hypothesis has words.
    pub wer: f64,
}

/// Word error rate for a whole set of utterances (errors and reference words
/// are summed before dividing, which is how WER is reported).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CorpusWer {
    pub utterances: usize,
    pub reference_words: usize,
    pub counts: WerCounts,
    pub wer: f64,
}

fn tokens(text: &str) -> Vec<String> {
    normalize(text).split_whitespace().map(str::to_string).collect()
}

/// Levenshtein alignment of reference words against hypothesis words.
fn align(refs: &[String], hyps: &[String]) -> WerCounts {
    let n = refs.len();
    let m = hyps.len();

    // dp[i][j] = fewest edits to turn refs[..i] into hyps[..j].
    let mut dp = vec![vec![0usize; m + 1]; n + 1];
    for (i, row) in dp.iter_mut().enumerate() {
        row[0] = i;
    }
    for (j, cell) in dp[0].iter_mut().enumerate() {
        *cell = j;
    }

    for i in 1..=n {
        for j in 1..=m {
            let cost = usize::from(refs[i - 1] != hyps[j - 1]);
            dp[i][j] = (dp[i - 1][j - 1] + cost)
                .min(dp[i - 1][j] + 1)
                .min(dp[i][j - 1] + 1);
        }
    }

    // Walk back to split the total into substitutions, deletions and insertions.
    let mut counts = WerCounts::default();
    let mut i = n;
    let mut j = m;
    while i > 0 || j > 0 {
        let cost = if i > 0 && j > 0 {
            usize::from(refs[i - 1] != hyps[j - 1])
        } else {
            1
        };

        if i > 0 && j > 0 && dp[i][j] == dp[i - 1][j - 1] + cost {
            if cost == 1 {
                counts.substitutions += 1;
            }
            i -= 1;
            j -= 1;
        } else if i > 0 && dp[i][j] == dp[i - 1][j] + 1 {
            counts.deletions += 1;
            i -= 1;
        } else {
            counts.insertions += 1;
            j -= 1;
        }
    }

    counts
}

fn wer_from(counts: WerCounts, reference_words: usize, hypothesis_words: usize) -> f64 {
    if reference_words == 0 {
        if hypothesis_words == 0 {
            0.0
        } else {
            1.0
        }
    } else {
        counts.errors() as f64 / reference_words as f64
    }
}

/// Word error rate between one reference transcript and one hypothesis.
pub fn word_error_rate(reference: &str, hypothesis: &str) -> Wer {
    let refs = tokens(reference);
    let hyps = tokens(hypothesis);
    let counts = align(&refs, &hyps);
    let reference_words = refs.len();
    let wer = wer_from(counts, reference_words, hyps.len());
    Wer {
        reference_words,
        counts,
        wer,
    }
}

/// Word error rate over a whole set of `(reference, hypothesis)` pairs.
pub fn corpus_word_error_rate(pairs: &[(&str, &str)]) -> CorpusWer {
    let mut counts = WerCounts::default();
    let mut reference_words = 0usize;

    for (reference, hypothesis) in pairs {
        let one = word_error_rate(reference, hypothesis);
        counts.substitutions += one.counts.substitutions;
        counts.deletions += one.counts.deletions;
        counts.insertions += one.counts.insertions;
        reference_words += one.reference_words;
    }

    let wer = if reference_words == 0 {
        0.0
    } else {
        counts.errors() as f64 / reference_words as f64
    };

    CorpusWer {
        utterances: pairs.len(),
        reference_words,
        counts,
        wer,
    }
}

/// Compare a hypothesis against several accepted spellings of the same
/// sentence. Alternatives are separated by `||`; the closest one scores.
/// A single spelling without `||` behaves like [`word_error_rate`].
pub fn word_error_rate_alternatives(reference_alternatives: &str, hypothesis: &str) -> Wer {
    let mut best: Option<Wer> = None;

    for alternative in reference_alternatives.split("||") {
        let alternative = alternative.trim();
        if alternative.is_empty() {
            continue;
        }
        let score = word_error_rate(alternative, hypothesis);
        best = match best {
            Some(current) if current.wer <= score.wer => Some(current),
            _ => Some(score),
        };
    }

    best.unwrap_or_else(|| word_error_rate("", hypothesis))
}

#[cfg(test)]
mod tests {
    use super::{corpus_word_error_rate, word_error_rate, word_error_rate_alternatives, WerCounts};

    fn approx(actual: f64, expected: f64) {
        assert!(
            (actual - expected).abs() < 1e-9,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn identical_text_scores_zero() {
        let score = word_error_rate("the cat sat on the mat", "the cat sat on the mat");
        assert_eq!(score.counts, WerCounts::default());
        approx(score.wer, 0.0);
        assert_eq!(score.reference_words, 6);
    }

    #[test]
    fn one_substitution() {
        let score = word_error_rate("the cat sat", "the hat sat");
        assert_eq!(
            score.counts,
            WerCounts {
                substitutions: 1,
                deletions: 0,
                insertions: 0,
            }
        );
        approx(score.wer, 1.0 / 3.0);
    }

    #[test]
    fn one_deletion() {
        let score = word_error_rate("the cat sat", "the cat");
        assert_eq!(
            score.counts,
            WerCounts {
                substitutions: 0,
                deletions: 1,
                insertions: 0,
            }
        );
        approx(score.wer, 1.0 / 3.0);
    }

    #[test]
    fn one_insertion() {
        let score = word_error_rate("the cat", "the cat sat");
        assert_eq!(
            score.counts,
            WerCounts {
                substitutions: 0,
                deletions: 0,
                insertions: 1,
            }
        );
        approx(score.wer, 0.5);
    }

    #[test]
    fn case_and_punctuation_do_not_count() {
        let score = word_error_rate("The cat, sat!", "the cat sat");
        assert_eq!(score.counts, WerCounts::default());
        approx(score.wer, 0.0);
    }

    #[test]
    fn number_words_and_digits_are_the_same() {
        let score = word_error_rate("I need twenty one copies", "I need 21 copies");
        assert_eq!(score.counts, WerCounts::default());
        approx(score.wer, 0.0);

        let score = word_error_rate("three point five seconds", "3.5 seconds");
        assert_eq!(score.counts, WerCounts::default());
        approx(score.wer, 0.0);
    }

    #[test]
    fn contractions_match_without_apostrophes() {
        let score = word_error_rate("don't stop", "dont stop");
        assert_eq!(score.counts, WerCounts::default());
        approx(score.wer, 0.0);
    }

    #[test]
    fn total_loss_scores_one() {
        let score = word_error_rate("alpha beta gamma", "delta");
        assert_eq!(score.counts.errors(), 3);
        approx(score.wer, 1.0);
    }

    #[test]
    fn empty_inputs_are_defined() {
        let both_empty = word_error_rate("", "");
        approx(both_empty.wer, 0.0);
        assert_eq!(both_empty.reference_words, 0);

        let hyp_only = word_error_rate("", "hello");
        approx(hyp_only.wer, 1.0);

        let ref_only = word_error_rate("hello", "");
        approx(ref_only.wer, 1.0);
        assert_eq!(ref_only.counts.deletions, 1);
    }

    #[test]
    fn corpus_sums_counts_before_dividing() {
        let corpus = corpus_word_error_rate(&[
            ("the cat sat", "the cat sat"),           // 0 errors / 3 words
            ("alpha beta gamma delta", "alpha beta"), // 2 deletions / 4 words
            ("hello world", "hello there world"),     // 1 insertion / 2 words
        ]);
        assert_eq!(corpus.utterances, 3);
        assert_eq!(corpus.reference_words, 9);
        assert_eq!(corpus.counts.deletions, 2);
        assert_eq!(corpus.counts.insertions, 1);
        assert_eq!(corpus.counts.substitutions, 0);
        approx(corpus.wer, 3.0 / 9.0);
    }

    #[test]
    fn alternatives_take_the_closest_spelling() {
        // A sentence with two accepted spellings: the closer one wins.
        let reference = "feature slash hotkey paste || feature/hotkey-paste";
        let score = word_error_rate_alternatives(reference, "feature/hotkey-paste");
        assert_eq!(score.counts.errors(), 0);
        approx(score.wer, 0.0);

        // With only the spoken spelling accepted, the written one still
        // matches once normalized.
        let score = word_error_rate_alternatives("feature slash hotkey paste", "feature/hotkey-paste");
        assert_eq!(score.counts.errors(), 0);

        // A wrong word is still an error for every alternative.
        let score = word_error_rate_alternatives("main.rs || the main file", "minor s");
        assert!(score.counts.errors() > 0);
    }

    #[test]
    fn corpus_of_nothing_is_zero() {
        let corpus = corpus_word_error_rate(&[]);
        assert_eq!(corpus.utterances, 0);
        approx(corpus.wer, 0.0);
    }
}
