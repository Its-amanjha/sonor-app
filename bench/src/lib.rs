//! Sonor benchmark scoring code.
//!
//! Everything here is shared by every model comparison: the text
//! normalization rules and the word error rate. The `bench` binary is a thin
//! shell around these functions (benchmark modes land in a later step).
//!
//! NOT COMPILED yet (round 1: no Rust toolchain installed).

pub mod normalize;
pub mod wer;

pub use normalize::normalize;
pub use wer::{corpus_word_error_rate, word_error_rate, CorpusWer, Wer, WerCounts};
