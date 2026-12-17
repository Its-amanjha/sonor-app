//! Owns the engine and hook lifetimes. Use controls from the UI and drain events.

use std::{
    num::NonZeroUsize,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread::{self, JoinHandle},
};

use anyhow::{anyhow, Context, Result};
use sonor_asr::WhisperEngine;
use sonor_core::{AsrEngine, AudioClip, EngineEvent};

use crate::{
    engine::{
        self, CaptureBackend, Command, Processor, Recording, Source, Transcription, MAX_RECORDING,
    },
    hook::{self, KeyboardHook},
    paste::Foreground,
};

#[derive(Clone)]
pub struct EngineControls(Sender<Command>);

impl EngineControls {
    pub fn start_recording(&self) -> Result<()> {
        self.set_recording(true)
    }

    pub fn stop_recording(&self) -> Result<()> {
        self.set_recording(false)
    }

    fn set_recording(&self, down: bool) -> Result<()> {
        self.0
            .send(Command::Hold(Source::Ui, down))
            .map_err(|_| anyhow!("dictation engine has stopped"))
    }
}

pub struct DictationEngine {
    controls: EngineControls,
    stopping: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    hook: Option<KeyboardHook>,
}

impl DictationEngine {
    /// Starts Windows push-to-talk. The app supplies its text processing function.
    /// The transcription worker loads the model at startup.
    pub fn spawn(
        model_path: PathBuf,
        clean: impl FnMut(&str, f32) -> String + Send + 'static,
    ) -> Result<(Self, Receiver<EngineEvent>)> {
        Self::spawn_with_threads(model_path, WhisperEngine::default_thread_count(), clean)
    }

    pub fn spawn_with_threads(
        model_path: PathBuf,
        threads: NonZeroUsize,
        clean: impl FnMut(&str, f32) -> String + Send + 'static,
    ) -> Result<(Self, Receiver<EngineEvent>)> {
        let (commands, command_rx) = mpsc::channel();
        let worker_commands = commands.clone();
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
                    },
                    WindowsProcessor {
                        model_path,
                        threads,
                        model: None,
                        clean,
                    },
                    (worker_commands, command_rx),
                    events,
                    &worker_stop,
                    MAX_RECORDING,
                );
            })?;

        let mut engine = Self {
            controls: EngineControls(commands),
            stopping,
            worker: Some(worker),
            hook: None,
        };
        engine.hook = Some(KeyboardHook::install(
            engine.controls.0.clone(),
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
        let _ = self.controls.0.send(Command::Shutdown);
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
        sonor_audio::start(move |bars| {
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
    model_path: PathBuf,
    threads: NonZeroUsize,
    model: Option<Box<dyn AsrEngine>>,
    clean: F,
}

impl<F: FnMut(&str, f32) -> String + Send> Processor for WindowsProcessor<F> {
    type Audio = sonor_audio::CaptureResult;
    type Target = Foreground;

    fn warm_up(&mut self) -> Result<()> {
        if self.model.is_none() {
            let engine = WhisperEngine::load_with_threads(&self.model_path, self.threads)
                .context("could not load speech model")?;
            self.model = Some(Box::new(engine));
        }
        Ok(())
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
