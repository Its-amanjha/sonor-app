use std::{sync::mpsc, thread, time::Duration};

use anyhow::anyhow;

use super::*;

#[derive(Default)]
struct FakeBackend {
    opening: Option<(Sender<()>, Receiver<()>)>,
    mic_fails_once: bool,
    model_fails_once: bool,
    paste_fails: bool,
}

impl Backend for FakeBackend {
    type Capture = Receiver<()>;
    type Target = ();

    fn target(&self) {}

    fn start(&mut self, _: Sender<EngineEvent>) -> Result<Self::Capture> {
        if let Some((opening, release)) = self.opening.take() {
            opening.send(())?;
            release.recv_timeout(Duration::from_secs(5))?;
        }
        if std::mem::take(&mut self.mic_fails_once) {
            return Err(anyhow!("microphone failed"));
        }
        Ok(mpsc::channel().1)
    }

    fn stop(&mut self, _: Self::Capture) -> Result<AudioClip> {
        Ok(AudioClip { pcm16k: vec![0.2], duration_secs: 0.5, peak_rms: 0.2 })
    }

    fn transcribe(&mut self, _: &AudioClip) -> Result<String> {
        if std::mem::take(&mut self.model_fails_once) {
            return Err(anyhow!("model failed"));
        }
        Ok("Dictated text".into())
    }

    fn deliver(&mut self, _: (), _: &str) -> Result<Option<String>> {
        if self.paste_fails {
            return Err(anyhow!("dictation target changed"));
        }
        Ok(Some("editor.exe".into()))
    }
}

fn event(events: &Receiver<EngineEvent>) -> EngineEvent {
    events.recv_timeout(Duration::from_secs(5)).unwrap()
}

fn bar(events: &Receiver<EngineEvent>, expected: BarState) {
    assert!(matches!(event(events), EngineEvent::BarState(state) if state == expected));
}

fn failed(events: &Receiver<EngineEvent>, expected: &str) {
    assert!(matches!(event(events), EngineEvent::Failed { message } if message == expected));
    bar(events, BarState::Error);
}

fn completed(events: &Receiver<EngineEvent>) {
    bar(events, BarState::Done);
    assert!(matches!(
        event(events),
        EngineEvent::Completed { text, duration_secs, app }
            if text == "Dictated text" && duration_secs == 0.5 && app.as_deref() == Some("editor.exe")
    ));
    bar(events, BarState::Idle);
}

#[test]
fn release_queued_during_microphone_open_finishes_the_session() {
    let (opening, opening_rx) = mpsc::channel();
    let (unblock, release) = mpsc::channel();
    let (commands, command_rx) = mpsc::channel();
    let (events, event_rx) = mpsc::channel();
    let worker = thread::spawn(move || run(
        FakeBackend { opening: Some((opening, release)), ..Default::default() },
        command_rx,
        events,
        &AtomicBool::new(false),
    ));

    commands.send(Command::Hold(Source::Keyboard, true)).unwrap();
    opening_rx.recv_timeout(Duration::from_secs(5)).unwrap();
    commands.send(Command::Hold(Source::Keyboard, false)).unwrap();
    unblock.send(()).unwrap();

    bar(&event_rx, BarState::Recording);
    bar(&event_rx, BarState::Transcribing);
    completed(&event_rx);
    commands.send(Command::Shutdown).unwrap();
    worker.join().unwrap();
}

#[test]
fn microphone_and_model_errors_end_sessions_and_the_next_attempt_can_succeed() {
    let (commands, command_rx) = mpsc::channel();
    let (events, event_rx) = mpsc::channel();
    for _ in 0..3 {
        commands.send(Command::Hold(Source::Ui, true)).unwrap();
        commands.send(Command::Hold(Source::Ui, false)).unwrap();
    }
    commands.send(Command::Shutdown).unwrap();

    run(
        FakeBackend { mic_fails_once: true, model_fails_once: true, ..Default::default() },
        command_rx,
        events,
        &AtomicBool::new(false),
    );

    bar(&event_rx, BarState::Recording);
    failed(&event_rx, "microphone failed");
    bar(&event_rx, BarState::Recording);
    bar(&event_rx, BarState::Transcribing);
    failed(&event_rx, "model failed");
    bar(&event_rx, BarState::Recording);
    bar(&event_rx, BarState::Transcribing);
    completed(&event_rx);
}

#[test]
fn combined_holds_end_once_and_report_paste_errors() {
    let (commands, command_rx) = mpsc::channel();
    let (events, event_rx) = mpsc::channel();
    for (source, down) in [
        (Source::Keyboard, true), (Source::Ui, true),
        (Source::Keyboard, false), (Source::Ui, false),
    ] {
        commands.send(Command::Hold(source, down)).unwrap();
    }
    commands.send(Command::Shutdown).unwrap();

    run(FakeBackend { paste_fails: true, ..Default::default() },
        command_rx, events, &AtomicBool::new(false));
    bar(&event_rx, BarState::Recording);
    bar(&event_rx, BarState::Transcribing);
    failed(&event_rx, "dictation target changed");
    assert!(event_rx.try_recv().is_err());
}

#[test]
fn shutdown_during_recording_returns_to_idle_without_transcribing() {
    let (commands, command_rx) = mpsc::channel();
    let (events, event_rx) = mpsc::channel();
    commands.send(Command::Hold(Source::Ui, true)).unwrap();
    commands.send(Command::Shutdown).unwrap();

    run(FakeBackend::default(), command_rx, events, &AtomicBool::new(false));
    bar(&event_rx, BarState::Recording);
    bar(&event_rx, BarState::Idle);
    assert!(event_rx.try_recv().is_err());
}
