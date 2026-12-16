use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{anyhow, Result};
use sonor_core::{BarState, EngineEvent};

const POLL_INTERVAL: Duration = Duration::from_millis(50);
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
    fn stop(&mut self, capture: Self::Capture) -> Result<Self::Audio>;
}

pub(crate) trait Processor: Send {
    type Audio: Send;
    type Target: Send;

    fn warm_up(&mut self) -> Result<()>;
    fn transcribe(&mut self, audio: Self::Audio) -> Result<(String, f32)>;
    fn app(&self, target: &Self::Target) -> Option<String>;
    fn paste(&self, target: Self::Target, text: &str) -> Result<()>;
}

pub(crate) fn run<B, P>(
    mut backend: B,
    mut processor: P,
    commands: (Sender<Command>, Receiver<Command>),
    events: Sender<EngineEvent>,
    stopping: &AtomicBool,
    max_recording: Duration,
) where
    B: CaptureBackend,
    P: Processor<Audio = B::Audio, Target = B::Target>,
{
    let recording = AtomicBool::new(false);
    thread::scope(|scope| {
        let (queue, jobs) = mpsc::channel();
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

                while let Ok((audio, target)) = jobs.recv() {
                    if stopping.load(Ordering::Acquire) {
                        break;
                    }
                    let state = process(
                        &mut processor,
                        audio,
                        target,
                        &worker_events,
                        stopping,
                        recording,
                    );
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
                        recording.store(true, Ordering::Release);
                        bar(&events, BarState::Recording);
                        match backend.start(events.clone()) {
                            Ok(capture) => session = Some((capture, target, started)),
                            Err(error) => {
                                recording.store(false, Ordering::Release);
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
                    recording.store(false, Ordering::Release);
                    if audio.is_ok() {
                        bar(&events, BarState::Transcribing);
                    }
                    match audio.and_then(|audio| {
                        queue
                            .send((audio, target))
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
        recording.store(false, Ordering::Release);
        drop(queue);
    });
}

fn process<P: Processor>(
    processor: &mut P,
    audio: P::Audio,
    target: P::Target,
    events: &Sender<EngineEvent>,
    stopping: &AtomicBool,
    recording: &AtomicBool,
) -> ProcessingState {
    let (text, duration_secs) = match processor.transcribe(audio) {
        Ok(result) => result,
        Err(error) => {
            failed(events, error);
            return ProcessingState::Failed;
        }
    };
    if text.trim().is_empty() {
        return ProcessingState::Empty;
    }

    let app = processor.app(&target);
    // Pasting can release modifiers. Wait until they are no longer being used
    // to record the next utterance, without holding up capture.
    while recording.load(Ordering::Acquire) && !stopping.load(Ordering::Acquire) {
        thread::sleep(POLL_INTERVAL);
    }
    let paste = if stopping.load(Ordering::Acquire) {
        Ok(())
    } else {
        processor.paste(target, &text)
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
