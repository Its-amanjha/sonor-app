//! Local speech-to-text via whisper.cpp (whisper-rs).
//! Expects 16 kHz mono f32 samples.

use sonor_core::{AsrEngine, AudioClip};
use std::{num::NonZeroUsize, path::Path};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

/// A transcript produced by speech recognition.
#[derive(Clone, Debug)]
pub struct Transcript {
    pub text: String,
    pub confidence: Option<f32>,
}

/// A loaded whisper model ready to transcribe utterances.
pub struct WhisperEngine {
    ctx: WhisperContext,
    threads: i32,
}

impl WhisperEngine {
    /// Load a GGML/GGUF whisper model from `model_path`.
    pub fn load(model_path: &Path) -> anyhow::Result<Self> {
        Self::load_with_threads(model_path, Self::default_thread_count())
    }

    pub fn default_thread_count() -> NonZeroUsize {
        let threads = std::thread::available_parallelism().map_or(4, NonZeroUsize::get);
        NonZeroUsize::new(threads.clamp(2, 8)).unwrap_or(NonZeroUsize::MIN)
    }

    pub fn load_with_threads(model_path: &Path, threads: NonZeroUsize) -> anyhow::Result<Self> {
        let threads = i32::try_from(threads.get())?;
        let path = model_path
            .to_str()
            .ok_or_else(|| anyhow::anyhow!("model path is not valid UTF-8"))?;
        // Native debug logs can contain recognized tokens.
        whisper_rs::install_logging_hooks();
        let ctx = WhisperContext::new_with_params(path, WhisperContextParameters::default())
            .map_err(|e| anyhow::anyhow!("failed to load whisper model: {e}"))?;
        Ok(Self { ctx, threads })
    }

    /// Transcribe 16 kHz mono f32 samples.
    pub fn transcribe(&self, pcm16k: &[f32]) -> anyhow::Result<Transcript> {
        if pcm16k.is_empty() {
            return Ok(Transcript {
                text: String::new(),
                confidence: None,
            });
        }

        let mut state = self
            .ctx
            .create_state()
            .map_err(|e| anyhow::anyhow!("whisper create_state: {e}"))?;

        let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
        params.set_n_threads(self.threads);
        params.set_language(Some("en"));
        params.set_translate(false);
        params.set_print_special(false);
        params.set_print_progress(false);
        params.set_print_realtime(false);
        params.set_print_timestamps(false);
        params.set_suppress_blank(true);
        params.set_single_segment(false);
        params.set_no_context(true);
        params.set_audio_ctx(0);

        state
            .full(params, pcm16k)
            .map_err(|e| anyhow::anyhow!("whisper full: {e}"))?;

        let n = state.full_n_segments();
        let mut text = Vec::new();
        for i in 0..n {
            let segment = state
                .get_segment(i)
                .ok_or_else(|| anyhow::anyhow!("missing whisper segment {i}"))?;
            text.extend_from_slice(segment.to_bytes()?);
        }

        let cleaned = sanitize_transcript(&String::from_utf8_lossy(&text));
        Ok(Transcript {
            text: cleaned,
            confidence: None,
        })
    }
}

impl AsrEngine for WhisperEngine {
    fn name(&self) -> &str {
        "Whisper"
    }

    fn transcribe(&self, clip: &AudioClip) -> anyhow::Result<String> {
        Ok(self.transcribe(&clip.pcm16k)?.text)
    }
}

/// Strip bracketed/parenthetical noise tokens like [ Silence ], (music), etc.
/// and filter out common Whisper silence hallucinations.
fn sanitize_transcript(raw: &str) -> String {
    let s = raw.trim().to_string();
    if s.is_empty() {
        return String::new();
    }

    // Common hallucinated silence phrases produced by Whisper on empty audio
    let lower = s.to_lowercase();
    let lower_trim = lower.trim_matches(|c: char| !c.is_alphanumeric()).trim();
    if matches!(
        lower_trim,
        "silence"
            | "music"
            | "applause"
            | "laughter"
            | "whispering"
            | "inaudible"
            | "blank_audio"
            | "thank you for watching"
            | "thanks for watching"
            | "subtitles by"
    ) {
        return String::new();
    }

    // Remove bracketed tokens like [ Silence ], [ Music ], (silence)
    if (s.starts_with('[') && s.ends_with(']')) || (s.starts_with('(') && s.ends_with(')')) {
        let inside = &s[1..s.len() - 1].trim().to_lowercase();
        if matches!(
            inside.as_str(),
            "silence"
                | "music"
                | "applause"
                | "laughter"
                | "whispering"
                | "inaudible"
                | "blank_audio"
        ) {
            return String::new();
        }
    }

    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_short_spoken_phrases() {
        for phrase in ["Thank you.", "Bye!", "You."] {
            assert_eq!(sanitize_transcript(phrase), phrase);
        }
    }
}

#[cfg(windows)]
mod peel;
#[cfg(windows)]
pub use peel::PeelEngine;
