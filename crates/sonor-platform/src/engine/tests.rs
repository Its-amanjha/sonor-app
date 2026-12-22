use std::{sync::Arc, thread::JoinHandle};

use super::*;

const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Default)]
struct FakeCapture {
    opening: Option<(Sender<()>, Receiver<()>)>,
    key_down: Option<Arc<AtomicBool>>,
    disconnected: Option<Arc<AtomicBool>>,
    fails_once: bool,
    recordings: usize,
}

impl CaptureBackend for FakeCapture {
    type Capture = usize;
    type Audio = usize;
    type Target = ();

    fn target(&self) {}

    fn keyboard_held(&self) -> bool {
        self.key_down
            .as_ref()
            .is_none_or(|key| key.load(Ordering::Acquire))
    }

    fn start(&mut self, _: Sender<EngineEvent>) -> Result<usize> {
        if let Some((opening, release)) = self.opening.take() {
            opening.send(())?;
            release.recv_timeout(TIMEOUT)?;
        }
        if std::mem::take(&mut self.fails_once) {
            return Err(anyhow!("microphone failed"));
        }
        self.recordings += 1;
        Ok(self.recordings)
    }

    fn capture_finished(&self, _: &usize) -> bool {
        self.disconnected
            .as_ref()
            .is_some_and(|device| device.load(Ordering::Acquire))
    }

    fn stop(&mut self, capture: usize) -> Result<(usize, Option<anyhow::Error>)> {
        let error = self
            .capture_finished(&capture)
            .then(|| anyhow!("microphone disconnected"));
        Ok((capture, error))
    }
}

#[derive(Default)]
struct FakeProcessor {
    first_transcription: Option<(Sender<()>, Receiver<()>)>,
    warmup_fails: bool,
    model_fails_once: bool,
    model_panics_once: bool,
    clean_panics_once: bool,
    paste_fails: bool,
    /// Hears "load" and "free" as they happen.
    model: Option<Sender<&'static str>>,
}

impl Processor for FakeProcessor {
    type Audio = usize;
    type Target = ();

    fn warm_up(&mut self) -> Result<()> {
        if self.warmup_fails {
            return Err(anyhow!("model missing at startup"));
        }
        if let Some(model) = &self.model {
            model.send("load")?;
        }
        Ok(())
    }

    fn rest(&mut self) {
        if let Some(model) = &self.model {
            model.send("free").unwrap();
        }
    }

    fn transcribe(&mut self, capture: usize) -> Result<Transcription> {
        if let Some((started, release)) = self.first_transcription.take() {
            started.send(())?;
            release.recv_timeout(TIMEOUT)?;
        }
        if std::mem::take(&mut self.model_panics_once) {
            panic!("panic in model");
        }
        if std::mem::take(&mut self.model_fails_once) {
            return Err(anyhow!("model failed"));
        }
        Ok(Transcription {
            text: format!("Dictation {capture}"),
            duration_secs: 0.5,
            peak_rms: 0.2,
        })
    }

    fn clean(&mut self, text: &str, _: f32) -> String {
        if std::mem::take(&mut self.clean_panics_once) {
            panic!("panic in cleanup");
        }
        text.to_owned()
    }

    fn app(&self, _: &()) -> Option<String> {
        Some("editor.exe".into())
    }

    fn paste(&self, _: (), _: &str, _: &Recording) -> Result<()> {
        if self.paste_fails {
            return Err(anyhow!("could not open clipboard"));
        }
        Ok(())
    }
}

struct TestEngine {
    commands: Sender<Command>,
    events: Receiver<EngineEvent>,
    worker: JoinHandle<()>,
}

impl TestEngine {
    fn spawn(backend: FakeCapture, processor: FakeProcessor, max: Duration) -> Self {
        Self::spawn_with_idle(backend, processor, (max, MODEL_IDLE))
    }

    fn spawn_with_idle(backend: FakeCapture, processor: FakeProcessor, limits: (Duration, Duration)) -> Self {
        let (commands, command_rx) = mpsc::channel();
        let (events, event_rx) = mpsc::channel();
        let worker_commands = commands.clone();
        let worker = thread::spawn(move || {
            run(
                backend,
                processor,
                (worker_commands, command_rx),
                events,
                &AtomicBool::new(false),
                limits,
            )
        });
        Self {
            commands,
            events: event_rx,
            worker,
        }
    }

    fn hold(&self, source: Source, down: bool) {
        self.commands.send(Command::Hold(source, down)).unwrap();
    }

    fn event(&self) -> EngineEvent {
        self.events.recv_timeout(TIMEOUT).unwrap()
    }

    fn bar(&self, expected: BarState) {
        let event = self.event();
        assert!(
            matches!(event, EngineEvent::BarState(state) if state == expected),
            "{event:?}"
        );
    }

    fn failed(&self, expected: &str) {
        let event = self.event();
        assert!(
            matches!(&event, EngineEvent::Failed { message } if message == expected),
            "{event:?}"
        );
        self.bar(BarState::Error);
    }

    fn completed(&self, number: usize) {
        let event = self.event();
        assert!(
            matches!(
                &event, EngineEvent::Completed { text, duration_secs, app }
                    if *text == format!("Dictation {number}") && *duration_secs == 0.5
                        && app.as_deref() == Some("editor.exe")
            ),
            "{event:?}"
        );
    }

    fn shutdown(self) {
        self.commands.send(Command::Shutdown).unwrap();
        self.worker.join().unwrap();
    }
}

#[test]
fn release_queued_during_microphone_open_finishes_the_session() {
    let (opening, opening_rx) = mpsc::channel();
    let (unblock, release) = mpsc::channel();
    let engine = TestEngine::spawn(
        FakeCapture {
            opening: Some((opening, release)),
            ..Default::default()
        },
        FakeProcessor::default(),
        MAX_RECORDING,
    );

    engine.hold(Source::Keyboard, true);
    opening_rx.recv_timeout(TIMEOUT).unwrap();
    engine.hold(Source::Keyboard, false);
    unblock.send(()).unwrap();

    engine.bar(BarState::Recording);
    engine.bar(BarState::Transcribing);
    engine.completed(1);
    engine.bar(BarState::Done);
    engine.bar(BarState::Idle);
    engine.shutdown();
}

#[test]
fn microphone_and_model_errors_allow_a_later_attempt() {
    let engine = TestEngine::spawn(
        FakeCapture {
            fails_once: true,
            ..Default::default()
        },
        FakeProcessor {
            model_fails_once: true,
            ..Default::default()
        },
        MAX_RECORDING,
    );

    engine.hold(Source::Ui, true);
    engine.bar(BarState::Recording);
    engine.failed("microphone failed");
    engine.hold(Source::Ui, false);

    engine.hold(Source::Ui, true);
    engine.hold(Source::Ui, false);
    engine.bar(BarState::Recording);
    engine.bar(BarState::Transcribing);
    engine.failed("model failed");

    engine.hold(Source::Ui, true);
    engine.hold(Source::Ui, false);
    engine.bar(BarState::Recording);
    engine.bar(BarState::Transcribing);
    engine.completed(2);
    engine.bar(BarState::Done);
    engine.bar(BarState::Idle);
    engine.shutdown();
}

#[test]
fn combined_holds_end_once_and_preserve_text_after_clipboard_failure() {
    let engine = TestEngine::spawn(
        FakeCapture::default(),
        FakeProcessor {
            paste_fails: true,
            ..Default::default()
        },
        MAX_RECORDING,
    );
    for (source, down) in [
        (Source::Keyboard, true),
        (Source::Ui, true),
        (Source::Keyboard, false),
        (Source::Ui, false),
    ] {
        engine.hold(source, down);
    }
    engine.bar(BarState::Recording);
    engine.bar(BarState::Transcribing);
    engine.completed(1);
    engine.failed("could not open clipboard");
    assert!(engine.events.try_recv().is_err());
    engine.shutdown();
}

#[test]
fn shutdown_during_recording_returns_to_idle_without_transcribing() {
    let engine = TestEngine::spawn(
        FakeCapture::default(),
        FakeProcessor::default(),
        MAX_RECORDING,
    );
    engine.hold(Source::Ui, true);
    engine.bar(BarState::Recording);
    engine.commands.send(Command::Shutdown).unwrap();
    engine.bar(BarState::Idle);
    engine.worker.join().unwrap();
    assert!(engine.events.try_recv().is_err());
}

#[test]
fn watchdog_recovers_a_missing_keyboard_release() {
    let key_down = Arc::new(AtomicBool::new(true));
    let engine = TestEngine::spawn(
        FakeCapture {
            key_down: Some(Arc::clone(&key_down)),
            ..Default::default()
        },
        FakeProcessor::default(),
        MAX_RECORDING,
    );

    engine.hold(Source::Keyboard, true);
    engine.bar(BarState::Recording);
    key_down.store(false, Ordering::Release);
    engine.bar(BarState::Transcribing);
    engine.completed(1);
    engine.bar(BarState::Done);
    engine.bar(BarState::Idle);
    key_down.store(true, Ordering::Release);
    engine.hold(Source::Keyboard, true);
    engine.bar(BarState::Recording);
    engine.shutdown();
}

#[test]
fn watchdog_stops_at_maximum_duration_even_with_keys_down() {
    let engine = TestEngine::spawn(
        FakeCapture::default(),
        FakeProcessor::default(),
        POLL_INTERVAL,
    );
    engine.hold(Source::Keyboard, true);
    engine.bar(BarState::Recording);
    engine.bar(BarState::Transcribing);
    engine.completed(1);
    engine.bar(BarState::Done);
    engine.bar(BarState::Idle);
    assert!(engine.events.try_recv().is_err());
    engine.shutdown();
}

#[test]
fn disconnected_microphone_reports_failure_while_still_held() {
    let disconnected = Arc::new(AtomicBool::new(false));
    let engine = TestEngine::spawn(
        FakeCapture {
            disconnected: Some(Arc::clone(&disconnected)),
            ..Default::default()
        },
        FakeProcessor::default(),
        MAX_RECORDING,
    );
    engine.hold(Source::Ui, true);
    engine.bar(BarState::Recording);
    disconnected.store(true, Ordering::Release);
    engine.bar(BarState::Transcribing);
    engine.completed(1);
    engine.failed("microphone disconnected");
    engine.shutdown();
}

#[test]
fn starts_second_capture_while_first_transcribes_and_emits_results_in_order() {
    let (started, started_rx) = mpsc::channel();
    let (unblock, release) = mpsc::channel();
    let engine = TestEngine::spawn(
        FakeCapture::default(),
        FakeProcessor {
            first_transcription: Some((started, release)),
            ..Default::default()
        },
        MAX_RECORDING,
    );

    engine.hold(Source::Ui, true);
    engine.hold(Source::Ui, false);
    engine.bar(BarState::Recording);
    engine.bar(BarState::Transcribing);
    started_rx.recv_timeout(TIMEOUT).unwrap();

    engine.hold(Source::Ui, true);
    engine.bar(BarState::Recording);
    engine.hold(Source::Ui, false);
    engine.bar(BarState::Transcribing);
    unblock.send(()).unwrap();

    let mut results = Vec::new();
    while results.len() < 2 {
        if let EngineEvent::Completed { text, .. } = engine.event() {
            results.push(text);
        }
    }
    assert_eq!(results, ["Dictation 1", "Dictation 2"]);
    engine.shutdown();
}

#[test]
fn background_model_startup_failure_is_reported_before_any_recording() {
    let engine = TestEngine::spawn(
        FakeCapture::default(),
        FakeProcessor {
            warmup_fails: true,
            ..Default::default()
        },
        MAX_RECORDING,
    );
    engine.failed("model missing at startup");
    engine.shutdown();
}

#[test]
fn model_panic_reports_an_error_and_the_worker_accepts_the_next_dictation() {
    let engine = TestEngine::spawn(
        FakeCapture::default(),
        FakeProcessor {
            model_panics_once: true,
            ..Default::default()
        },
        MAX_RECORDING,
    );
    engine.hold(Source::Ui, true);
    engine.hold(Source::Ui, false);
    engine.bar(BarState::Recording);
    engine.bar(BarState::Transcribing);
    engine.failed("transcription panicked");

    engine.hold(Source::Ui, true);
    engine.hold(Source::Ui, false);
    engine.bar(BarState::Recording);
    engine.bar(BarState::Transcribing);
    engine.completed(2);
    engine.bar(BarState::Done);
    engine.bar(BarState::Idle);
    engine.shutdown();
}

#[test]
fn cleanup_panic_preserves_recognized_text_and_only_fails_that_dictation() {
    let engine = TestEngine::spawn(
        FakeCapture::default(),
        FakeProcessor {
            clean_panics_once: true,
            ..Default::default()
        },
        MAX_RECORDING,
    );

    engine.hold(Source::Ui, true);
    engine.hold(Source::Ui, false);
    engine.bar(BarState::Recording);
    engine.bar(BarState::Transcribing);
    engine.completed(1);
    engine.failed("dictation cleanup panicked");

    engine.hold(Source::Ui, true);
    engine.hold(Source::Ui, false);
    engine.bar(BarState::Recording);
    engine.bar(BarState::Transcribing);
    engine.completed(2);
    engine.bar(BarState::Done);
    engine.bar(BarState::Idle);
    engine.shutdown();
}

#[test]
fn recording_started_after_clipboard_preparation_prevents_injection() {
    let recording = Recording::default();
    assert!(!recording.active());
    // Capture begins after the worker's first check, during clipboard preparation.
    recording.set(true);
    assert_eq!(
        recording.while_idle(|| panic!("injected into an active recording")),
        None::<()>
    );
    recording.set(false);
    assert_eq!(recording.while_idle(|| 1), Some(1));
}

#[test]
fn the_model_is_freed_when_idle_and_loaded_while_the_user_talks() {
    let (model, heard) = mpsc::channel();
    let engine = TestEngine::spawn_with_idle(
        FakeCapture::default(),
        FakeProcessor {
            model: Some(model),
            ..Default::default()
        },
        (MAX_RECORDING, Duration::from_millis(60)),
    );
    let next = || heard.recv_timeout(TIMEOUT).unwrap();
    assert_eq!([next(), next()], ["load", "free"]);

    engine.hold(Source::Ui, true);
    engine.bar(BarState::Recording);
    assert_eq!(next(), "load", "it loads before the key is released");
    thread::sleep(Duration::from_millis(250));
    assert!(heard.try_recv().is_err(), "a long recording keeps the model");

    engine.hold(Source::Ui, false);
    engine.bar(BarState::Transcribing);
    engine.completed(1);
    engine.bar(BarState::Done);
    engine.bar(BarState::Idle);
    assert_eq!(next(), "free");
    engine.shutdown();
}
