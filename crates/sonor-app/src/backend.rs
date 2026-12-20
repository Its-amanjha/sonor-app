//! Saved data, the text pipeline and the dictation engine. Nothing here draws.
//! The window and the bar hear about changes through [`Ui`].

use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use sonor_cleanup::{PipelineContext, process};
use sonor_core::{
    BarState, CleanupMode, DictionaryStore, EngineEvent, HistoryItem, LlmCleaner, LoadStatus, PromptStore, Settings, SnippetStore,
    StatsStore, stats,
};
use sonor_platform::{DictationEngine, EngineControls, LocalLlmCleaner};

/// The local model takes about 0.1 s per word on a 4-core laptop, so longer
/// dictations use the rules.
const MAX_LLM_WORDS: usize = 40;
/// Covers loading the model as well as one cleanup.
const LLM_TIMEOUT: Duration = Duration::from_secs(10);
const WEEK_SECS: u64 = 7 * 24 * 60 * 60;

/// What the engine tells the screen. Called from the engine's event thread.
pub trait Ui: Send + 'static {
    fn listening(&self);
    fn level(&self, level: f32);
    fn writing(&self);
    fn idle(&self);
    /// New text was saved to the history.
    fn completed(&self, words: u32);
    fn failed(&self, message: String);
}

/// The saved data. Every method locks for a moment, so call the ones that save
/// from a thread or a press handler, never from a view.
pub struct Store {
    dir: PathBuf,
    pub settings: Mutex<Settings>,
    pub dictionary: Mutex<DictionaryStore>,
    pub snippets: Mutex<SnippetStore>,
    pub prompts: Mutex<PromptStore>,
    pub stats: Mutex<StatsStore>,
    llm: Mutex<Option<LocalLlmCleaner>>,
}

/// A panic elsewhere must not stop dictation, so a poisoned lock is still used.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Store {
    /// Loads everything from `%APPDATA%\Sonor`.
    pub fn load() -> anyhow::Result<Self> {
        let base = std::env::var_os("APPDATA").ok_or_else(|| anyhow::anyhow!("APPDATA is not set"))?;
        Self::load_from(PathBuf::from(base).join("Sonor"))
    }

    pub fn load_from(dir: PathBuf) -> anyhow::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        let settings = Settings::load_checked(&dir.join("settings.json"));
        let stats = StatsStore::load_checked(&dir.join("stats.json"));
        let dictionary = DictionaryStore::load_checked(&dir.join("dictionary.json"));
        let snippets_path = dir.join("snippets.json");
        let snippets = SnippetStore::load_checked(&snippets_path);
        if snippets.status == LoadStatus::Missing {
            snippets.store.save(&snippets_path)?;
        }
        let warnings = [settings.warning(), stats.warning(), dictionary.warning(), snippets.warning()];
        for warning in warnings.into_iter().flatten() {
            eprintln!("[sonor] {warning}");
        }
        Ok(Self {
            settings: Mutex::new(settings.settings),
            dictionary: Mutex::new(dictionary.store),
            snippets: Mutex::new(snippets.store),
            prompts: Mutex::new(PromptStore::load_or_default(&dir.join("prompts.json"))),
            stats: Mutex::new(stats.store),
            llm: Mutex::new(None),
            dir,
        })
    }

    /// Newest first.
    pub fn history(&self) -> Vec<HistoryItem> {
        lock(&self.stats).history(usize::MAX)
    }

    pub fn words_this_week(&self) -> u64 {
        let since = unix_now().saturating_sub(WEEK_SECS);
        lock(&self.stats).sessions.iter().filter(|s| s.ts_unix >= since).map(|s| u64::from(s.words)).sum()
    }

    fn record(&self, text: &str, duration_secs: f32, app: Option<String>) -> std::io::Result<u32> {
        let words = stats::count_words(text);
        if words > 0 {
            let keep = lock(&self.settings).keep_history;
            let duration_ms = (duration_secs.max(0.0) * 1000.0) as u32;
            let chars = text.chars().count() as u32;
            let mut store = lock(&self.stats);
            store.record_kept(words, duration_ms, chars, unix_now(), text.to_string(), app, keep);
            store.save(&self.dir.join("stats.json"))?;
        }
        Ok(words)
    }

    fn clean(&self, raw: &str, peak_rms: f32) -> String {
        let settings = lock(&self.settings).clone();
        let context = PipelineContext {
            mode: settings.cleanup_mode,
            level: settings.cleanup_level,
            dictionary: lock(&self.dictionary).clone(),
            snippets: lock(&self.snippets).clone(),
            system_prompt: lock(&self.prompts).get_active_prompt().system_prompt.clone(),
            ..Default::default()
        };
        if settings.cleanup_mode != CleanupMode::Local || raw.split_whitespace().count() > MAX_LLM_WORDS {
            return process(raw, peak_rms, &context, None).text;
        }
        let mut llm = lock(&self.llm);
        if llm.is_none() {
            *llm = self.new_llm();
        }
        let cleaner = llm.as_mut().map(|cleaner| cleaner as &mut dyn LlmCleaner);
        process(raw, peak_rms, &context, cleaner).text
    }

    /// `None` when the worker program or the model file is missing.
    fn new_llm(&self) -> Option<LocalLlmCleaner> {
        let worker = std::env::current_exe().ok()?.with_file_name("sonor-llm-worker.exe");
        let model = first_file(&self.models(), "gguf")?;
        worker.exists().then(|| LocalLlmCleaner::new(&worker, &model, LLM_TIMEOUT))
    }

    /// Load the cleanup model before the first dictation needs it.
    fn warm_up_llm(&self) {
        if lock(&self.settings).cleanup_mode != CleanupMode::Local {
            return;
        }
        let mut llm = lock(&self.llm);
        *llm = self.new_llm();
        if let Some(Err(error)) = llm.as_mut().map(|cleaner| cleaner.transform("Reply with OK.", "OK")) {
            eprintln!("[sonor] cleanup model warm-up failed: {error:#}");
        }
    }

    pub fn models(&self) -> PathBuf {
        self.dir.join("models")
    }

    fn whisper_model(&self) -> PathBuf {
        let dir = self.models();
        ["ggml-large-v3-turbo.bin", "ggml-medium.en.bin", "ggml-small.en.bin", "ggml-base.en.bin"]
            .into_iter()
            .map(|name| dir.join(name))
            .find(|path| path.exists())
            .or_else(|| first_file(&dir, "bin"))
            .unwrap_or_else(|| dir.join("ggml-base.en.bin"))
    }
}

fn first_file(dir: &std::path::Path, extension: &str) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(extension)))
        .collect();
    found.sort();
    found.into_iter().next()
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

/// Keeps the keyboard hook and the engine alive. Dropping it releases both.
pub struct Backend {
    engine: DictationEngine,
}

impl Backend {
    pub fn start(store: Arc<Store>, ui: impl Ui) -> anyhow::Result<Self> {
        let warm = store.clone();
        std::thread::spawn(move || warm.warm_up_llm());

        let clean = store.clone();
        let (engine, events) =
            DictationEngine::spawn(store.whisper_model(), move |raw: &str, peak: f32| clean.clean(raw, peak))?;
        std::thread::spawn(move || forward(events, &store, &ui));
        Ok(Self { engine })
    }

    pub fn controls(&self) -> EngineControls {
        self.engine.controls()
    }
}

/// Turns engine events into saved history and screen changes.
fn forward(events: Receiver<EngineEvent>, store: &Store, ui: &impl Ui) {
    for event in events {
        match event {
            EngineEvent::BarState(BarState::Recording) => ui.listening(),
            EngineEvent::BarState(BarState::Transcribing) => ui.writing(),
            // `Completed` and `Failed` carry the details for these two.
            EngineEvent::BarState(BarState::Done | BarState::Error) => {}
            EngineEvent::BarState(BarState::Idle) => ui.idle(),
            EngineEvent::Level(level) => ui.level(level),
            EngineEvent::Completed { text, duration_secs, app } => match store.record(&text, duration_secs, app) {
                Ok(words) => ui.completed(words),
                Err(error) => {
                    eprintln!("[sonor] could not save the history: {error}");
                    ui.failed("Couldn't save this to your history.".into());
                }
            },
            EngineEvent::Failed { message } => ui.failed(message),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    struct Log(mpsc::Sender<String>);
    impl Ui for Log {
        fn listening(&self) { self.0.send("listening".into()).unwrap(); }
        fn level(&self, _: f32) {}
        fn writing(&self) { self.0.send("writing".into()).unwrap(); }
        fn idle(&self) { self.0.send("idle".into()).unwrap(); }
        fn completed(&self, words: u32) { self.0.send(format!("completed {words}")).unwrap(); }
        fn failed(&self, message: String) { self.0.send(message).unwrap(); }
    }

    #[test]
    fn a_dictation_is_saved_before_the_screen_hears_about_it() {
        let dir = std::env::temp_dir().join(format!("sonor-app-test-{}", std::process::id()));
        let store = Store::load_from(dir.clone()).unwrap();
        let (tx, events) = mpsc::channel();
        for event in [
            EngineEvent::BarState(BarState::Recording),
            EngineEvent::BarState(BarState::Transcribing),
            EngineEvent::Completed { text: "Hello there".into(), duration_secs: 1.0, app: Some("Notepad".into()) },
            EngineEvent::BarState(BarState::Done),
            EngineEvent::BarState(BarState::Idle),
        ] {
            tx.send(event).unwrap();
        }
        drop(tx);
        let (log, seen) = mpsc::channel();
        forward(events, &store, &Log(log));
        assert_eq!(seen.try_iter().collect::<Vec<_>>(), ["listening", "writing", "completed 2", "idle"]);

        let saved = Store::load_from(dir.clone()).unwrap();
        std::fs::remove_dir_all(dir).unwrap();
        assert_eq!(saved.history()[0].text, "Hello there");
        assert_eq!(saved.words_this_week(), 2);
    }
}
