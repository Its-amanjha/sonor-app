use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionId(pub u64);

/// One recorded utterance, ready for speech recognition.
#[derive(Debug, Clone, Default)]
pub struct AudioClip {
    /// 16 kHz mono samples.
    pub pcm16k: Vec<f32>,
    pub duration_secs: f32,
    /// Loudest short-window RMS level in the clip, 0.0 to 1.0.
    pub peak_rms: f32,
}

/// A speech-to-text engine.
pub trait AsrEngine: Send + Sync {
    fn name(&self) -> &str;
    fn transcribe(&self, clip: &AudioClip) -> anyhow::Result<String>;
}

/// A language model that rewrites text according to a system prompt.
pub trait LlmCleaner: Send {
    fn transform(&mut self, system_prompt: &str, text: &str) -> anyhow::Result<String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarState {
    Idle,
    Recording,
    Transcribing,
    Done,
    Error,
}

/// Sent by the dictation engine to whichever UI is attached.
#[derive(Debug, Clone)]
pub enum EngineEvent {
    BarState(BarState),
    /// Live microphone level, 0.0 to 1.0.
    Level(f32),
    Completed {
        text: String,
        duration_secs: f32,
        app: Option<String>,
    },
    Failed {
        message: String,
    },
}
