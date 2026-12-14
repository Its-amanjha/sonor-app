pub mod pipeline;
pub mod rules;
pub use pipeline::{
    filter_silence, is_near_silent, process, PipelineContext, PipelineOutput,
    SILENCE_PEAK_RMS_THRESHOLD,
};
pub use rules::{CleanupProvider, RuleBasedProvider};
