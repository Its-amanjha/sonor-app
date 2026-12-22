use std::{
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Mutex, MutexGuard,
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{anyhow, Result};
use sonor_core::{BarState, EngineEvent};

const POLL_INTERVAL: Duration = Duration::from_millis(50);
/// How long the speech model stays in memory after it was last needed.
pub(crate) const MODEL_IDLE: Duration = Duration::from_secs(20);
pub(crate) const MAX_RECORDING: Duration = Duration::from_secs(120);

#[derive(Clone, Copy)]
pub(crate) enum Source {
    Keyboard = 1,
    Ui = 2,
}

pub(crate) enum Command {
    Hold(Source, bool),
    Processed(ProcessingState),
    StartupFailed,
    Shutdown,
}

pub(crate) enum ProcessingState {
    Empty,
    Done,
    Failed,
}

pub(crate) trait CaptureBackend {
    type Capture;
    type Audio: Send;
    type Target: Send;

    fn target(&self) -> Self::Target;
    /// Return the actual hold state and reset hook state if a release was missed.
    fn keyboard_held(&self) -> bool;
    fn start(&mut self, events: Sender<EngineEvent>) -> Result<Self::Capture>;
    fn capture_finished(&self, capture: &Self::Capture) -> bool;
    fn stop(&mut self, capture: Self::Capture) -> Result<(Self::Audio, Option<anyhow::Error>)>;
}

pub(crate) trait Processor: Send {
    type Audio: Send;
    type Target: Send;

    /// Load the speech model if it is not in memory.
    fn warm_up(&mut self) -> Result<()>;
    /// Free the speech model. `warm_up` loads it again.
    fn rest(&mut self);
    fn transcribe(&mut self, audio: Self::Audio) -> Result<Transcription>;
    fn clean(&mut self, text: &str, peak_rms: f32) -> String;
    fn app(&self, target: &Self::Target) -> Option<String>;
    fn paste(&self, target: Self::Target, text: &str, recording: &Recording) -> Result<()>;
}

// Capture and native input injection share this short critical section.
// Clipboard preparation and restoration are outside it.
#[derive(Default)]
pub(crate) struct Recording(Mutex<bool>);

impl Recording {
    fn lock(&self) -> MutexGuard<'_, bool> {
        match self.0.lock() {
            Ok(guard) => guard,
            Err(poison) => poison.into_inner(),
        }
    }

    fn set(&self, active: bool) {
        *self.lock() = active;
    }

    fn active(&self) -> bool {
        *self.lock()
    }

    pub(crate) fn while_idle<T>(&self, inject: impl FnOnce() -> T) -> Option<T> {
        let active = self.lock();
        if *active {
            return None;
        }
        Some(inject())
    }
}

pub(crate) struct Transcription {
    pub text: String,
    pub duration_secs: f32,
    pub peak_rms: f32,
}

pub(crate) fn run<B, P>(
    mut backend: B,
    mut processor: P,
    commands: (Sender<Command>, Receiver<Command>),
    events: Sender<EngineEvent>,
    stopping: &AtomicBool,
    (max_recording, model_idle): (Duration, Duration),
) where
    B: CaptureBackend,
    P: Processor<Audio = B::Audio, Target = B::Target>,
{
    let recording = Recording::default();
    thread::scope(|scope| {
        // `None` means "a recording started": load the model while the user is talking.
        let (queue, jobs) = mpsc::channel::<Option<((B::Audio, Option<anyhow::Error>), B::Target)>>();
        let (command_tx, command_rx) = commands;
        let worker_events = events.clone();
        let recording = &recording;
        let worker = thread::Builder::new()
            .name("sonor-transcription".into())
            .spawn_scoped(scope, move || {
                if let Err(error) = processor.warm_up() {
                    failed(&worker_events, error);
                    let _ = command_tx.send(Command::StartupFailed);
                }

                let mut resting = false;
                loop {
                    let job = if resting {
                        jobs.recv().map_err(RecvTimeoutError::from)
                    } else {
                        jobs.recv_timeout(model_idle)
                    };
                    if stopping.load(Ordering::Acquire) {
                        break;
                    }
                    let ((audio, capture_error), target) = match job {
                        Ok(Some(job)) => job,
                        Ok(None) => {
                            // `transcribe` loads it again and reports the problem.
                            let _ = catch_unwind(AssertUnwindSafe(|| processor.warm_up()));
                            resting = false;
                            continue;
                        }
                        Err(RecvTimeoutError::Timeout) => {
                            // A long recording still needs the model.
                            if !recording.active() {
                                processor.rest();
                                resting = true;
                            }
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => break,
                    };
                    resting = false;
                    let state = process(
                        &mut processor,
                        audio,
                        target,
                        &worker_events,
                        stopping,
                        recording,
                    );
                    let state = if let Some(error) = capture_error {
                        failed(&worker_events, error);
                        ProcessingState::Failed
                    } else {
                        state
                    };
                    let _ = command_tx.send(Command::Processed(state));
                }
            });
        if let Err(error) = worker {
            failed(&events, error.into());
            bar(&events, BarState::Error);
            return;
        }

        let mut held = 0;
        let mut session = None;
        let mut pending = 0usize;
        let mut next_poll = Instant::now() + POLL_INTERVAL;
        loop {
            if stopping.load(Ordering::Acquire) {
                break;
            }
            match command_rx.recv_timeout(next_poll.saturating_duration_since(Instant::now())) {
                Ok(Command::Hold(source, down)) => {
                    let was_held = held != 0;
                    if down {
                        held |= source as u8;
                    } else {
                        held &= !(source as u8);
                    }
                    if !was_held && held != 0 {
                        let started = Instant::now();
                        let target = backend.target();
                        recording.set(true);
                        bar(&events, BarState::Recording);
                        match backend.start(events.clone()) {
                            Ok(capture) => {
                                session = Some((capture, target, started));
                                let _ = queue.send(None);
                            }
                            Err(error) => {
                                recording.set(false);
                                failed(&events, error);
                                bar(&events, BarState::Error);
                            }
                        }
                        // A key-up already queued during device startup takes priority.
                        next_poll = Instant::now() + POLL_INTERVAL;
                    }
                }
                Ok(Command::Processed(state)) => {
                    pending -= 1;
                    if session.is_none() {
                        match state {
                            ProcessingState::Done => bar(&events, BarState::Done),
                            ProcessingState::Failed => bar(&events, BarState::Error),
                            ProcessingState::Empty => {}
                        }
                        if pending > 0 {
                            bar(&events, BarState::Transcribing);
                        } else if !matches!(state, ProcessingState::Failed) {
                            bar(&events, BarState::Idle);
                        }
                    }
                }
                Ok(Command::StartupFailed) => {
                    if session.is_none() && pending == 0 {
                        bar(&events, BarState::Error);
                    }
                }
                Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {}
            }

            let watchdog = Instant::now() >= next_poll;
            if watchdog {
                next_poll = Instant::now() + POLL_INTERVAL;
                if held & Source::Keyboard as u8 != 0 && !backend.keyboard_held() {
                    held &= !(Source::Keyboard as u8);
                }
            }
            let must_stop = session.as_ref().is_some_and(|(capture, _, started)| {
                held == 0
                    || (watchdog
                        && (started.elapsed() >= max_recording
                            || backend.capture_finished(capture)))
            });
            if must_stop {
                if let Some((capture, target, _)) = session.take() {
                    let audio = backend.stop(capture);
                    recording.set(false);
                    if audio.is_ok() {
                        bar(&events, BarState::Transcribing);
                    }
                    match audio.and_then(|audio| {
                        queue
                            .send(Some((audio, target)))
                            .map_err(|_| anyhow!("transcription worker stopped"))
                    }) {
                        Ok(()) => {
                            pending += 1;
                        }
                        Err(error) => {
                            failed(&events, error);
                            bar(&events, BarState::Error);
                        }
                    }
                }
            }
        }

        if session.take().is_some() || pending != 0 {
            bar(&events, BarState::Idle);
        }
        recording.set(false);
        drop(queue);
    });
}

fn process<P: Processor>(
    processor: &mut P,
    audio: P::Audio,
    target: P::Target,
    events: &Sender<EngineEvent>,
    stopping: &AtomicBool,
    recording: &Recording,
) -> ProcessingState {
    let transcription = catch_unwind(AssertUnwindSafe(|| processor.transcribe(audio)))
        .unwrap_or_else(|_| Err(anyhow!("transcription panicked")));
    let Transcription {
        text: raw,
        duration_secs,
        peak_rms,
    } = match transcription {
        Ok(result) => result,
        Err(error) => {
            failed(events, error);
            return ProcessingState::Failed;
        }
    };
    if raw.trim().is_empty() {
        return ProcessingState::Empty;
    }
    let app = processor.app(&target);
    let text = match catch_unwind(AssertUnwindSafe(|| processor.clean(&raw, peak_rms))) {
        Ok(text) => text,
        Err(_) => {
            let _ = events.send(EngineEvent::Completed {
                text: raw,
                duration_secs,
                app,
            });
            failed(events, anyhow!("dictation cleanup panicked"));
            return ProcessingState::Failed;
        }
    };
    if text.trim().is_empty() {
        return ProcessingState::Empty;
    }

    // Defer delivery during a new recording without blocking capture.
    while recording.active() && !stopping.load(Ordering::Acquire) {
        thread::sleep(POLL_INTERVAL);
    }
    let paste = if stopping.load(Ordering::Acquire) {
        Ok(())
    } else {
        processor.paste(target, &text, recording)
    };
    let _ = events.send(EngineEvent::Completed {
        text,
        duration_secs,
        app,
    });
    if let Err(error) = paste {
        failed(events, error);
        return ProcessingState::Failed;
    }
    ProcessingState::Done
}

fn bar(events: &Sender<EngineEvent>, state: BarState) {
    let _ = events.send(EngineEvent::BarState(state));
}

fn failed(events: &Sender<EngineEvent>, error: anyhow::Error) {
    let _ = events.send(EngineEvent::Failed {
        message: format!("{error:#}"),
    });
}

#[cfg(test)]
mod tests;
