//! Owns the engine and hook lifetimes. Use controls from the UI and drain events.

use std::{
    path::PathBuf,
    sync::{atomic::{AtomicBool, Ordering}, mpsc::{self, Receiver, Sender}, Arc},
    thread::{self, JoinHandle},
};

use anyhow::{anyhow, Context, Result};
use sonor_core::{AudioClip, EngineEvent};

use crate::{
    engine::{self, Backend, Command, Source},
    hook::KeyboardHook,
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
        self.0.send(Command::Hold(Source::Ui, down))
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
    /// The model is loaded on the engine thread on first use.
    pub fn spawn(
        model_path: PathBuf,
        mut clean: impl FnMut(&str, f32) -> String + Send + 'static,
    ) -> Result<(Self, Receiver<EngineEvent>)> {
        let (commands, command_rx) = mpsc::channel();
        let (events, event_rx) = mpsc::channel();
        let stopping = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stopping);
        let worker = thread::Builder::new().name("sonor-engine".into()).spawn(move || {
            engine::run(
                WindowsBackend { model_path, model: None, clean: &mut clean },
                command_rx,
                events,
                &worker_stop,
            );
        })?;

        let mut engine = Self {
            controls: EngineControls(commands),
            stopping,
            worker: Some(worker),
            hook: None,
        };
        engine.hook = Some(KeyboardHook::install(engine.controls.0.clone())?);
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

struct WindowsBackend<F> {
    model_path: PathBuf,
    model: Option<sonor_asr::WhisperEngine>,
    clean: F,
}

impl<F: FnMut(&str, f32) -> String> Backend for WindowsBackend<F> {
    type Capture = sonor_audio::CaptureHandle;
    type Target = Foreground;

    fn target(&self) -> Foreground {
        Foreground::current()
    }

    fn start(&mut self, events: Sender<EngineEvent>) -> Result<Self::Capture> {
        sonor_audio::start(move |bars| {
            if let Some(&level) = bars.last() {
                let _ = events.send(EngineEvent::Level(level));
            }
        }).context("could not start microphone")
    }

    fn stop(&mut self, capture: Self::Capture) -> Result<AudioClip> {
        let audio = capture.stop().context("microphone did not return audio")?;
        let pcm16k = sonor_audio::resample_to_16k(&audio.samples, audio.sample_rate);
        // Measure raw audio here until sonor-audio supplies the clip's RMS.
        let window = (audio.sample_rate as usize / 50).max(1);
        let peak_rms = audio.samples.chunks(window)
            .map(|samples| (samples.iter().map(|sample| sample * sample).sum::<f32>()
                / samples.len() as f32).sqrt())
            .fold(0.0, f32::max)
            .clamp(0.0, 1.0);
        Ok(AudioClip { pcm16k, duration_secs: audio.duration_secs(), peak_rms })
    }

    fn transcribe(&mut self, clip: &AudioClip) -> Result<String> {
        if self.model.is_none() {
            self.model = Some(sonor_asr::WhisperEngine::load(&self.model_path)
                .context("could not load speech model")?);
        }
        let model = self.model.as_ref().context("speech model unavailable")?;
        let transcript = model.transcribe(&clip.pcm16k).context("transcription failed")?;
        Ok((self.clean)(&transcript.text, clip.peak_rms))
    }

    fn deliver(&mut self, target: Foreground, text: &str) -> Result<Option<String>> {
        target.paste(text)
    }
}
