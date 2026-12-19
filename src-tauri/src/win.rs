//! Windows layer of the Tauri app. `sonor-platform` owns the hotkey, microphone,
//! speech recognition and paste. This file connects it to the text pipeline, the
//! saved data and the windows.

#![cfg(target_os = "windows")]

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

use sonor_cleanup::{process, PipelineContext};
use sonor_core::settings::Settings;
use sonor_core::{BarState, CleanupMode, EngineEvent, LlmCleaner, StatsSummary};
use sonor_platform::{DictationEngine, EngineControls, LocalLlmCleaner};

const OVERLAY_LABEL: &str = "whimpr_bar";

/// The local model takes about 0.1 s per word on a 4-core laptop, so longer
/// dictations use the rules.
const MAX_LLM_WORDS: usize = 40;
/// Covers loading the model as well as one cleanup.
const LLM_TIMEOUT: Duration = Duration::from_secs(10);
const DONE_VISIBLE: Duration = Duration::from_millis(400);
const ERROR_VISIBLE: Duration = Duration::from_secs(3);

static APP: OnceLock<AppHandle> = OnceLock::new();
static ENGINE: Mutex<Option<DictationEngine>> = Mutex::new(None);
static CONTROLS: OnceLock<EngineControls> = OnceLock::new();
static SETTINGS: OnceLock<Mutex<Settings>> = OnceLock::new();
static DICTIONARY: OnceLock<Mutex<sonor_core::DictionaryStore>> = OnceLock::new();
static STATS: OnceLock<Mutex<sonor_core::StatsStore>> = OnceLock::new();
static SNIPPETS: OnceLock<Mutex<sonor_core::SnippetStore>> = OnceLock::new();
static PROMPTS: OnceLock<Mutex<sonor_core::PromptStore>> = OnceLock::new();
static LLM: Mutex<Option<LocalLlmCleaner>> = Mutex::new(None);

/// A panic elsewhere must not stop dictation, so a poisoned lock is still used.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn support_dir() -> std::path::PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_default();
    let sonor = std::path::PathBuf::from(&base).join("Sonor");
    if !sonor.exists() {
        let _ = std::fs::create_dir_all(&sonor);
    }
    sonor
}
fn settings_path() -> std::path::PathBuf {
    support_dir().join("settings.json")
}
fn dict_path() -> std::path::PathBuf {
    support_dir().join("dictionary.json")
}
fn stats_path() -> std::path::PathBuf {
    support_dir().join("stats.json")
}
fn snippets_path() -> std::path::PathBuf {
    support_dir().join("snippets.json")
}
fn prompts_path() -> std::path::PathBuf {
    support_dir().join("prompts.json")
}

fn whisper_model_path() -> std::path::PathBuf {
    let dir = support_dir().join("models");
    for name in [
        "ggml-large-v3-turbo.bin",
        "ggml-medium.en.bin",
        "ggml-small.en.bin",
        "ggml-base.en.bin",
    ] {
        let p = dir.join(name);
        if p.exists() {
            return p;
        }
    }
    // Dynamic fallback: scan directory for ANY .bin Whisper model
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && p.extension().map_or(false, |ext| ext.eq_ignore_ascii_case("bin")) {
                eprintln!("[sonor:asr] auto-discovered custom Whisper model: {}", p.display());
                return p;
            }
        }
    }
    dir.join("ggml-base.en.bin")
}

fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

static BAR_VERSION: AtomicU64 = AtomicU64::new(0);

fn emit_bar(state: &'static str) {
    BAR_VERSION.fetch_add(1, Ordering::SeqCst);
    if let Some(app) = APP.get() {
        if let Some(w) = app.get_webview_window(OVERLAY_LABEL) {
            let _ = if state == "idle" { w.hide() } else { w.show() };
        }
        #[derive(Clone, serde::Serialize)]
        struct P {
            state: &'static str,
        }
        let _ = app.emit_to(OVERLAY_LABEL, "voiceflow://flowbar/state", P { state });
    }
}

/// Hide the bar after `delay`, unless its state changes first.
fn hide_bar_after(delay: Duration) {
    let version = BAR_VERSION.load(Ordering::SeqCst);
    std::thread::spawn(move || {
        std::thread::sleep(delay);
        if BAR_VERSION.load(Ordering::SeqCst) == version {
            emit_bar("idle");
        }
    });
}

fn emit_waveform(bars: &VecDeque<f32>) {
    if let Some(app) = APP.get() {
        #[derive(Clone, serde::Serialize)]
        struct WavePayload {
            bars: Vec<f32>,
        }
        let bars = bars.iter().copied().collect();
        let _ = app.emit_to(OVERLAY_LABEL, "voiceflow://audio/waveform", WavePayload { bars });
    }
}

static EVENT_ID: AtomicU64 = AtomicU64::new(1);

fn emit_dictation(text: &str, duration_secs: f32) {
    if let Some(app) = APP.get() {
        #[derive(Clone, serde::Serialize)]
        struct DictationPayload {
            id: u64,
            text: String,
            duration_secs: f32,
        }
        let id = EVENT_ID.fetch_add(1, Ordering::SeqCst);
        let payload = DictationPayload {
            id,
            text: text.to_string(),
            duration_secs,
        };
        let _ = app.emit("sonor://dictation/completed", &payload);
        let _ = app.emit("voiceflow://dictation/completed", &payload);
    }
}

fn emit_failure(message: &str) {
    eprintln!("[sonor] {message}");
    if let Some(app) = APP.get() {
        #[derive(Clone, serde::Serialize)]
        struct FailurePayload<'a> {
            message: &'a str,
        }
        let _ = app.emit("sonor://dictation/failed", FailurePayload { message });
    }
}

// ── Text cleanup ────────────────────────────────────────────────────────────────

/// `None` when the worker program or the model file is missing.
fn new_llm() -> Option<LocalLlmCleaner> {
    let worker = crate::local_llm::worker_bin_path()?;
    let model = crate::local_llm::model_path();
    model
        .exists()
        .then(|| LocalLlmCleaner::new(&worker, &model, LLM_TIMEOUT))
}

fn clean_transcript(raw: &str, peak_rms: f32) -> String {
    let settings = current_settings();
    let mut context = PipelineContext {
        mode: settings.cleanup_mode,
        level: settings.cleanup_level,
        dictionary: DICTIONARY.get().map(|m| lock(m).clone()).unwrap_or_default(),
        snippets: SNIPPETS.get().map(|m| lock(m).clone()).unwrap_or_default(),
        ..Default::default()
    };
    if let Some(prompts) = PROMPTS.get() {
        context.system_prompt = lock(prompts).get_active_prompt().system_prompt.clone();
    }

    if settings.cleanup_mode != CleanupMode::Local || raw.split_whitespace().count() > MAX_LLM_WORDS {
        return process(raw, peak_rms, &context, None).text;
    }
    let mut llm = lock(&LLM);
    if llm.is_none() {
        *llm = new_llm();
    }
    let cleaner = llm.as_mut().map(|cleaner| cleaner as &mut dyn LlmCleaner);
    process(raw, peak_rms, &context, cleaner).text
}

fn record_dictation(text: &str, duration_secs: f32, app: Option<String>) {
    let words = sonor_core::stats::count_words(text);
    if words == 0 {
        return;
    }
    let keep_history = current_settings().keep_history;
    if let Some(m) = STATS.get() {
        let mut store = lock(m);
        let duration_ms = (duration_secs.max(0.0) * 1000.0) as u32;
        let chars = text.chars().count() as u32;
        store.record_kept(words, duration_ms, chars, unix_now(), text.to_string(), app, keep_history);
        if let Err(error) = store.save(&stats_path()) {
            emit_failure(&format!("Could not save dictation history: {error}"));
        }
    }
}

// ── Dictation engine ────────────────────────────────────────────────────────────

pub fn ptt_start() {
    if let Some(controls) = CONTROLS.get() {
        if let Err(error) = controls.start_recording() {
            emit_failure(&error.to_string());
        }
    }
}

pub fn ptt_stop() {
    if let Some(controls) = CONTROLS.get() {
        if let Err(error) = controls.stop_recording() {
            emit_failure(&error.to_string());
        }
    }
}

fn handle_events(events: Receiver<EngineEvent>) {
    let mut bars = VecDeque::from([0.0; sonor_audio::WAVE_BARS]);
    for event in events {
        match event {
            EngineEvent::BarState(BarState::Recording) => {
                bars.iter_mut().for_each(|bar| *bar = 0.0);
                emit_bar("recording");
            }
            EngineEvent::BarState(BarState::Transcribing) => emit_bar("transcribing"),
            EngineEvent::BarState(BarState::Done) => emit_bar("done"),
            // Leave "done" on screen long enough to read.
            EngineEvent::BarState(BarState::Idle) => hide_bar_after(DONE_VISIBLE),
            EngineEvent::BarState(BarState::Error) => {
                emit_bar("error");
                hide_bar_after(ERROR_VISIBLE);
            }
            EngineEvent::Level(level) => {
                bars.pop_front();
                bars.push_back(level);
                emit_waveform(&bars);
            }
            EngineEvent::Completed { text, duration_secs, app } => {
                record_dictation(&text, duration_secs, app);
                emit_dictation(&text, duration_secs);
            }
            EngineEvent::Failed { message } => emit_failure(&message),
        }
    }
}

/// Load the settings, and move an API key from an old file into the Windows
/// credential store.
fn load_settings() -> Settings {
    let path = settings_path();
    let loaded = Settings::load_checked(&path);
    if let Some(warning) = loaded.warning() {
        eprintln!("[sonor] {warning}");
    }
    let mut settings = loaded.settings;
    settings.openai_api_key = None;
    if let Some(key) = loaded.legacy_api_key {
        let stored = keyring::Entry::new("com.voiceflow.app", "openai_api_key")
            .and_then(|entry| match entry.get_password() {
                // A key saved from the Settings screen is newer.
                Ok(existing) if !existing.trim().is_empty() => Ok(()),
                _ => entry.set_password(&key),
            })
            .is_ok();
        if !stored || Settings::remove_legacy_api_key(&path).is_err() {
            eprintln!("[sonor] could not move the API key out of settings.json");
        }
    }
    settings
}

// ── Public surface ──────────────────────────────────────────────────────────────

pub fn install(app: AppHandle) {
    let _ = APP.set(app);
    let _ = SETTINGS.set(Mutex::new(load_settings()));
    let _ = DICTIONARY.set(Mutex::new(sonor_core::DictionaryStore::load(&dict_path())));
    let stats = sonor_core::StatsStore::load_checked(&stats_path());
    if let Some(warning) = stats.warning() {
        eprintln!("[sonor] {warning}");
    }
    let _ = STATS.set(Mutex::new(stats.store));
    let _ = SNIPPETS.set(Mutex::new(sonor_core::SnippetStore::load_or_default(&snippets_path())));
    let _ = PROMPTS.set(Mutex::new(sonor_core::PromptStore::load_or_default(&prompts_path())));

    // Load the cleanup model before the first dictation needs it.
    if current_settings().cleanup_mode == CleanupMode::Local {
        std::thread::spawn(|| {
            let mut llm = lock(&LLM);
            *llm = new_llm();
            if let Some(cleaner) = llm.as_mut() {
                if let Err(error) = cleaner.transform("Reply with OK.", "OK") {
                    eprintln!("[sonor] cleanup model warm-up failed: {error:#}");
                }
            }
        });
    }

    match DictationEngine::spawn(whisper_model_path(), clean_transcript) {
        Ok((engine, events)) => {
            let _ = CONTROLS.set(engine.controls());
            *lock(&ENGINE) = Some(engine);
            std::thread::spawn(move || handle_events(events));
        }
        Err(error) => {
            emit_failure(&format!("Could not start dictation: {error:#}"));
            emit_bar("error");
        }
    }
}

/// Release the keyboard hook and stop the cleanup worker before the app exits.
pub fn shutdown() {
    drop(lock(&ENGINE).take());
    drop(lock(&LLM).take());
}

pub fn current_settings() -> sonor_core::Settings {
    SETTINGS
        .get()
        .map(|m| lock(m).clone())
        .unwrap_or_default()
}

pub fn update_settings(new: sonor_core::Settings) {
    if let Some(m) = SETTINGS.get() {
        let mut s = lock(m);
        *s = new.clone();
        let _ = s.save(&settings_path());
    }
}

pub fn rebuild_providers() {}

pub fn stats_summary(tz_offset_minutes: i32) -> StatsSummary {
    STATS
        .get()
        .map(|m| lock(m).summary(tz_offset_minutes, unix_now()))
        .unwrap_or_else(|| sonor_core::StatsStore::default().summary(tz_offset_minutes, unix_now()))
}

pub fn history(limit: usize) -> Vec<sonor_core::HistoryItem> {
    STATS
        .get()
        .map(|m| lock(m).history(limit))
        .unwrap_or_default()
}

pub fn dictionary_entries() -> Vec<crate::hotkey::DictEntryDto> {
    DICTIONARY
        .get()
        .map(|m| {
            lock(m)
                .entries
                .iter()
                .map(|e| crate::hotkey::DictEntryDto {
                    correct: e.correct.clone(),
                    mishears: e.mishears.clone(),
                    auto: matches!(e.source, sonor_core::DictSource::Auto),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn dictionary_add(correct: String, mishears: Vec<String>) {
    if let Some(m) = DICTIONARY.get() {
        let mut store = lock(m);
        store.add(correct, mishears, sonor_core::DictSource::Manual);
        let _ = store.save(&dict_path());
    }
}

pub fn dictionary_remove(correct: &str) {
    if let Some(m) = DICTIONARY.get() {
        let mut store = lock(m);
        if store.remove(correct) {
            let _ = store.save(&dict_path());
        }
    }
}

#[allow(dead_code)]
pub fn dictionary_learn(correct: String, mishears: Vec<String>) {
    if let Some(m) = DICTIONARY.get() {
        let mut store = lock(m);
        store.add(correct, mishears, sonor_core::DictSource::Auto);
        let _ = store.save(&dict_path());
    }
}

// ── Snippets API ───────────────────────────────────────────────────────────────

pub fn get_snippets() -> Vec<sonor_core::Snippet> {
    SNIPPETS
        .get()
        .map(|m| lock(m).snippets.clone())
        .unwrap_or_default()
}

pub fn save_snippet(snippet: sonor_core::Snippet) {
    if let Some(m) = SNIPPETS.get() {
        let mut store = lock(m);
        store.add_or_update(snippet);
        let _ = store.save(&snippets_path());
    }
}

pub fn delete_snippet(id: &str) -> bool {
    if let Some(m) = SNIPPETS.get() {
        let mut store = lock(m);
        let res = store.remove(id);
        let _ = store.save(&snippets_path());
        res
    } else {
        false
    }
}

// ── Prompts API ───────────────────────────────────────────────────────────────

pub fn get_prompts() -> sonor_core::PromptStore {
    PROMPTS
        .get()
        .map(|m| lock(m).clone())
        .unwrap_or_default()
}

pub fn save_prompt(preset: sonor_core::PromptPreset) {
    if let Some(m) = PROMPTS.get() {
        let mut store = lock(m);
        store.add_or_update(preset);
        let _ = store.save(&prompts_path());
    }
}

pub fn delete_prompt(id: &str) -> bool {
    if let Some(m) = PROMPTS.get() {
        let mut store = lock(m);
        let res = store.remove(id);
        let _ = store.save(&prompts_path());
        res
    } else {
        false
    }
}

pub fn set_active_prompt(id: &str) -> bool {
    if let Some(m) = PROMPTS.get() {
        let mut store = lock(m);
        let res = store.set_active(id.to_string());
        let _ = store.save(&prompts_path());
        res
    } else {
        false
    }
}

pub fn test_llm_transform(system_prompt: &str, text: &str) -> Result<String, String> {
    let mut llm = lock(&LLM);
    if llm.is_none() {
        *llm = new_llm();
    }
    match llm.as_mut() {
        Some(cleaner) => cleaner
            .transform(system_prompt, text)
            .map_err(|error| format!("{error:#}")),
        None => Err("The cleanup model or its worker program is missing. Put the .gguf file in %APPDATA%\\Sonor\\models.".to_string()),
    }
}
