//! Dictation engine and native Windows push-to-talk and paste.

#[cfg(any(windows, test))]
mod engine;
#[cfg(windows)]
mod hook;
#[cfg(windows)]
mod local_llm;
#[cfg(windows)]
mod paste;
#[cfg(windows)]
mod platform;

#[cfg(windows)]
pub use local_llm::LocalLlmCleaner;
#[cfg(windows)]
pub use platform::{DictationEngine, EngineControls};
