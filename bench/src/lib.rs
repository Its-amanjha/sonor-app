//! Sonor benchmark scoring and quick benchmark code.
//!
//! Everything here is shared by every model comparison: the text
//! normalization rules, the word error rate, and the `quick` run that times
//! the app's own `WhisperEngine` on a set of clips.

pub mod normalize;
pub mod quick;
pub mod wav;
pub mod wer;

pub use normalize::normalize;
pub use wer::{
    corpus_word_error_rate, word_error_rate, word_error_rate_alternatives, CorpusWer, Wer,
    WerCounts,
};
