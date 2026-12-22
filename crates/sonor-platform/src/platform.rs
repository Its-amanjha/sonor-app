//! Owns the engine and hook lifetimes. Use controls from the UI and drain events.

use std::{
    num::NonZeroUsize,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex, OnceLock, PoisonError,
    },
    thread::{self, JoinHandle},
};

use anyhow::{anyhow, Context, Result};
use sonor_asr::{PeelEngine, WhisperEngine};
use sonor_core::{AsrEngine, AudioClip, EngineEvent};

use crate::{
    engine::{
        self, CaptureBackend, Command, Processor, Recording, Source, Transcription, MAX_RECORDING, MODEL_IDLE,
    },
    hook::{self, KeyboardHook},
    paste::Foreground,
};

#[derive(Clone)]
pub struct EngineControls {
    commands: Sender<Command>,
    microphone: Microphone,
}

/// The chosen microphone. `None` is the Windows default.
type Microphone = Arc<Mutex<Option<String>>>;

impl EngineControls {
    pub fn start_recording(&self) -> Result<()> {
        self.set_recording(true)
    }

    pub fn stop_recording(&self) -> Result<()> {
        self.set_recording(false)
    }

    /// Used from the next recording on.
    pub fn set_microphone(&self, name: Option<String>) {
        *self
            .microphone
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = name;
    }

    fn set_recording(&self, down: bool) -> Result<()> {
        self.commands
            .send(Command::Hold(Source::Ui, down))
            .map_err(|_| anyhow!("dictation engine has stopped"))
    }
}

pub struct DictationEngine {
    controls: EngineControls,
    active_asr: Arc<OnceLock<String>>,
    stopping: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    hook: Option<KeyboardHook>,
}

impl DictationEngine {
    /// Starts Windows push-to-talk. The app supplies its text processing function.
    /// The worker looks for a sibling peel-listen-1 directory before Whisper.
    pub fn spawn(
        model_path: PathBuf,
        clean: impl FnMut(&str, f32) -> String + Send + 'static,
    ) -> Result<(Self, Receiver<EngineEvent>)> {
        let peel_root = model_path
            .parent()
            .map(|parent| parent.join("peel-listen-1"));
        Self::spawn_models(
            peel_root,
            model_path,
            WhisperEngine::default_thread_count(),
            clean,
        )
    }

    /// Starts a Whisper-only engine with an explicit inference thread count.
    pub fn spawn_with_threads(
        model_path: PathBuf,
        threads: NonZeroUsize,
        clean: impl FnMut(&str, f32) -> String + Send + 'static,
    ) -> Result<(Self, Receiver<EngineEvent>)> {
        Self::spawn_models(None, model_path, threads, clean)
    }

    /// Start with the Peel 71 MB distribution and fall back to Whisper if it cannot load.
    pub fn spawn_with_peel(
        peel_root: PathBuf,
        whisper_path: PathBuf,
        clean: impl FnMut(&str, f32) -> String + Send + 'static,
    ) -> Result<(Self, Receiver<EngineEvent>)> {
        Self::spawn_models(
            Some(peel_root),
            whisper_path,
            WhisperEngine::default_thread_count(),
            clean,
        )
    }

    /// Speech engine selected by the background loader. None until a model loads.
    pub fn active_asr(&self) -> Option<&str> {
        self.active_asr.get().map(String::as_str)
    }

    fn spawn_models(
        peel_root: Option<PathBuf>,
        whisper_path: PathBuf,
        threads: NonZeroUsize,
        clean: impl FnMut(&str, f32) -> String + Send + 'static,
    ) -> Result<(Self, Receiver<EngineEvent>)> {
        let active_asr = Arc::new(OnceLock::new());
        let worker_asr = Arc::clone(&active_asr);
        let (commands, command_rx) = mpsc::channel();
        let worker_commands = commands.clone();
        let microphone = Microphone::default();
        let worker_microphone = Arc::clone(&microphone);
        let reset_hook = Arc::new(AtomicBool::new(false));
        let worker_reset = Arc::clone(&reset_hook);
        let (events, event_rx) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stopping);
        let worker = thread::Builder::new()
            .name("sonor-engine".into())
            .spawn(move || {
                engine::run(
                    WindowsCapture {
                        reset_hook: worker_reset,
                        microphone: worker_microphone,
                    },
                    WindowsProcessor {
                        peel_root,
                        whisper_path,
                        active_asr: worker_asr,
                        threads,
                        model: None,
                        clean,
                    },
                    (worker_commands, command_rx),
                    events,
                    &worker_stop,
                    (MAX_RECORDING, MODEL_IDLE),
                );
            })?;

        let mut engine = Self {
            controls: EngineControls {
                commands,
                microphone,
            },
            active_asr,
            stopping,
            worker: Some(worker),
            hook: None,
        };
        engine.hook = Some(KeyboardHook::install(
            engine.controls.commands.clone(),
            reset_hook,
        )?);
        Ok((engine, event_rx))
    }

    pub fn controls(&self) -> EngineControls {
        self.controls.clone()
    }

    /// Stop listening for hotkeys and join the engine. An in-flight model call can
    /// finish before the worker exits.
    pub fn shutdown(mut self) {
        self.stop();
    }

    fn stop(&mut self) {
        self.stopping.store(true, Ordering::Release);
        drop(self.hook.take());
        let _ = self.controls.commands.send(Command::Shutdown);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

impl Drop for DictationEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

struct WindowsCapture {
    reset_hook: Arc<AtomicBool>,
    microphone: Microphone,
}

impl CaptureBackend for WindowsCapture {
    type Capture = sonor_audio::CaptureHandle;
    type Audio = sonor_audio::CaptureResult;
    type Target = Foreground;

    fn target(&self) -> Foreground {
        Foreground::current()
    }

    fn keyboard_held(&self) -> bool {
        let held = hook::physical_hold();
        if !held {
            self.reset_hook.store(true, Ordering::Release);
        }
        held
    }

    fn start(&mut self, events: Sender<EngineEvent>) -> Result<Self::Capture> {
        let microphone = self
            .microphone
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        sonor_audio::start(microphone, move |bars| {
            if let Some(&level) = bars.last() {
                let _ = events.send(EngineEvent::Level(level));
            }
        })
        .context("could not start microphone")
    }

    fn capture_finished(&self, capture: &Self::Capture) -> bool {
        capture.is_finished()
    }

    fn stop(&mut self, capture: Self::Capture) -> Result<(Self::Audio, Option<anyhow::Error>)> {
        let completed = capture.finish()?;
        Ok((completed.audio, completed.error))
    }
}

struct WindowsProcessor<F> {
    peel_root: Option<PathBuf>,
    active_asr: Arc<OnceLock<String>>,
    whisper_path: PathBuf,
    threads: NonZeroUsize,
    model: Option<Box<dyn AsrEngine>>,
    clean: F,
}

impl<F: FnMut(&str, f32) -> String + Send> Processor for WindowsProcessor<F> {
    type Audio = sonor_audio::CaptureResult;
    type Target = Foreground;

    fn warm_up(&mut self) -> Result<()> {
        if self.model.is_none() {
            let engine = load_asr(self.peel_root.as_deref(), &self.whisper_path, self.threads)?;
            if self.active_asr.set(engine.name().to_owned()).is_ok() {
                eprintln!("Sonor speech engine: {}", engine.name());
            }
            self.model = Some(engine);
        }
        Ok(())
    }

    fn rest(&mut self) {
        self.model = None;
    }

    fn transcribe(&mut self, audio: Self::Audio) -> Result<Transcription> {
        if audio.samples.is_empty() {
            return Ok(Transcription {
                text: String::new(),
                duration_secs: 0.0,
                peak_rms: 0.0,
            });
        }
        self.warm_up()?;
        let clip = AudioClip {
            pcm16k: sonor_audio::resample_to_16k(&audio.samples, audio.sample_rate),
            duration_secs: audio.duration_secs(),
            peak_rms: audio.peak_rms(),
        };
        let model = self.model.as_ref().context("speech model unavailable")?;
        let transcript = model.transcribe(&clip).context("transcription failed")?;
        Ok(Transcription {
            text: transcript,
            duration_secs: clip.duration_secs,
            peak_rms: clip.peak_rms,
        })
    }

    fn clean(&mut self, text: &str, peak_rms: f32) -> String {
        (self.clean)(text, peak_rms)
    }

    fn app(&self, target: &Self::Target) -> Option<String> {
        target.app()
    }

    fn paste(&self, target: Self::Target, text: &str, recording: &Recording) -> Result<()> {
        target.paste(text, recording)
    }
}

fn load_asr(
    peel_root: Option<&std::path::Path>,
    whisper_path: &std::path::Path,
    threads: NonZeroUsize,
) -> Result<Box<dyn AsrEngine>> {
    let peel_error = match peel_root {
        Some(root) => match PeelEngine::load(root) {
            Ok(peel) => return Ok(Box::new(peel)),
            Err(error) => Some(error),
        },
        None => None,
    };
    let whisper = WhisperEngine::load_with_threads(whisper_path, threads);
    match (whisper, peel_error) {
        (Ok(engine), _) => Ok(Box::new(engine)),
        (Err(whisper), Some(peel)) => Err(anyhow!(
            "could not load speech model. Peel: {peel:#}. Whisper: {whisper:#}"
        )),
        (Err(error), None) => Err(error).context("could not load speech model"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::Path, time::Duration};

    fn missing_path() -> &'static Path {
        Path::new("missing-sonor-model-for-test")
    }

    #[test]
    #[ignore = "requires SONOR_TEST_PEEL_MODEL"]
    fn peel_is_selected_without_loading_whisper() {
        let root = PathBuf::from(std::env::var_os("SONOR_TEST_PEEL_MODEL").unwrap());
        let selected = load_asr(Some(&root), missing_path(), NonZeroUsize::MIN).unwrap();
        assert_eq!(selected.name(), "Peel Listen 1");
    }

    #[test]
    #[ignore = "requires SONOR_TEST_WHISPER_MODEL"]
    fn missing_peel_selects_whisper() {
        let whisper = PathBuf::from(std::env::var_os("SONOR_TEST_WHISPER_MODEL").unwrap());
        let mut processor = WindowsProcessor {
            peel_root: Some(missing_path().into()),
            whisper_path: whisper,
            threads: NonZeroUsize::MIN,
            active_asr: Arc::new(OnceLock::new()),
            model: None,
            clean: |_: &str, _: f32| String::new(),
        };
        processor.warm_up().unwrap();
        assert_eq!(
            processor.active_asr.get().map(String::as_str),
            Some("Whisper")
        );
    }

    #[test]
    fn missing_both_models_emits_failed() {
        let (engine, events) = DictationEngine::spawn_with_peel(
            missing_path().into(),
            missing_path().into(),
            |text, _| text.into(),
        )
        .unwrap();
        let event = events.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(event, EngineEvent::Failed { message }
            if message.contains("Peel:") && message.contains("Whisper:")));
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(5)).unwrap(),
            EngineEvent::BarState(sonor_core::BarState::Error)
        ));
        assert_eq!(engine.active_asr(), None);
        engine.shutdown();
    }
}
