use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, Sender},
};

use anyhow::Result;
use sonor_core::{AudioClip, BarState, EngineEvent};

#[derive(Clone, Copy)]
pub(crate) enum Source {
    Keyboard = 1,
    Ui = 2,
}

pub(crate) enum Command {
    Hold(Source, bool),
    Shutdown,
}

pub(crate) trait Backend {
    type Capture;
    type Target;

    fn target(&self) -> Self::Target;
    fn start(&mut self, events: Sender<EngineEvent>) -> Result<Self::Capture>;
    fn stop(&mut self, capture: Self::Capture) -> Result<AudioClip>;
    fn transcribe(&mut self, clip: &AudioClip) -> Result<String>;
    fn deliver(&mut self, target: Self::Target, text: &str) -> Result<Option<String>>;
}

pub(crate) fn run<B: Backend>(
    mut backend: B,
    commands: Receiver<Command>,
    events: Sender<EngineEvent>,
    stopping: &AtomicBool,
) {
    let bar = |state| { let _ = events.send(EngineEvent::BarState(state)); };
    let report = |result: Result<()>| match result {
        Ok(()) => bar(BarState::Idle),
        Err(error) => {
            let _ = events.send(EngineEvent::Failed { message: format!("{error:#}") });
            bar(BarState::Error);
        }
    };

    let mut held = 0;
    let mut session = None;
    while let Ok(Command::Hold(source, down)) = commands.recv() {
        if stopping.load(Ordering::Acquire) {
            break;
        }
        let was_held = held != 0;
        if down {
            held |= source as u8;
        } else {
            held &= !(source as u8);
        }

        match (was_held, held != 0) {
            (false, true) => {
                let target = backend.target();
                bar(BarState::Recording);
                match backend.start(events.clone()) {
                    Ok(capture) => session = Some((capture, target)),
                    Err(error) => report(Err(error)),
                }
            }
            (true, false) => {
                let Some((capture, target)) = session.take() else { continue };
                bar(BarState::Transcribing);
                report((|| {
                    let clip = backend.stop(capture)?;
                    if clip.pcm16k.is_empty() || stopping.load(Ordering::Acquire) {
                        return Ok(());
                    }
                    let text = backend.transcribe(&clip)?;
                    if text.trim().is_empty() || stopping.load(Ordering::Acquire) {
                        return Ok(());
                    }
                    let app = backend.deliver(target, &text)?;
                    bar(BarState::Done);
                    let _ = events.send(EngineEvent::Completed {
                        text,
                        duration_secs: clip.duration_secs,
                        app,
                    });
                    Ok(())
                })());
            }
            _ => {}
        }
    }

    if let Some((capture, _)) = session {
        drop(capture);
        bar(BarState::Idle);
    }
}

#[cfg(test)]
mod tests;
