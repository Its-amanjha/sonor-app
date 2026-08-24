//! Windows platform layer for VoiceFlow: low-level keyboard hook for
//! push-to-talk (Right Ctrl), audio capture + Whisper ASR + cleanup + SendInput paste,
//! and Hub-facing settings/stats/dictionary/snippets/prompts functions.

#![cfg(target_os = "windows")]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::ProcessStatus::GetModuleBaseNameW;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    VK_CONTROL, VK_F8, VK_LCONTROL, VK_LMENU, VK_MENU, VK_RCONTROL, VK_RMENU, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    SetWindowsHookExW, TranslateMessage, HHOOK, KBDLLHOOKSTRUCT, MSG,
    WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use sonor_cleanup::CleanupProvider;
use sonor_core::cleanup::gates::{evaluate_gates, GateVerdict};
use sonor_core::{CleanupMode, StatsSummary};

const OVERLAY_LABEL: &str = "whimpr_bar";

static APP: OnceLock<AppHandle> = OnceLock::new();
static CLOCK: OnceLock<Instant> = OnceLock::new();
static RECORDING: AtomicBool = AtomicBool::new(false);
static CAPTURE: OnceLock<Mutex<Option<sonor_audio::CaptureHandle>>> = OnceLock::new();
static ASR: OnceLock<Arc<sonor_asr::WhisperEngine>> = OnceLock::new();
static SETTINGS: OnceLock<Mutex<sonor_core::Settings>> = OnceLock::new();
static DICTIONARY: OnceLock<Mutex<sonor_core::DictionaryStore>> = OnceLock::new();
static STATS: OnceLock<Mutex<sonor_core::StatsStore>> = OnceLock::new();
static SNIPPETS: OnceLock<Mutex<sonor_core::SnippetStore>> = OnceLock::new();
static PROMPTS: OnceLock<Mutex<sonor_core::PromptStore>> = OnceLock::new();
static LOCAL_WORKER: OnceLock<Mutex<Option<crate::local_llm::LocalWorker>>> = OnceLock::new();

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

fn emit_bar(state: &'static str) {
    if let Some(app) = APP.get() {
        if let Some(w) = app.get_webview_window(OVERLAY_LABEL) {
            if state == "recording" || state == "transcribing" || state == "done" {
                let _ = w.show();
            } else if state == "idle" {
                let _ = w.hide();
            }
        }
        #[derive(Clone, serde::Serialize)]
        struct P {
            state: &'static str,
        }
        let payload = P { state };
        let _ = app.emit_to(OVERLAY_LABEL, "voiceflow://flowbar/state", &payload);
        let _ = app.emit_to(OVERLAY_LABEL, "whimpr://flowbar/state", &payload);
    }
}

fn emit_waveform(bars: &[f32]) {
    if let Some(app) = APP.get() {
        #[derive(Clone, serde::Serialize)]
        struct WavePayload {
            bars: Vec<f32>,
        }
        let payload = WavePayload {
            bars: bars.to_vec(),
        };
        let _ = app.emit_to(OVERLAY_LABEL, "voiceflow://audio/waveform", &payload);
        let _ = app.emit_to(OVERLAY_LABEL, "whimpr://audio/waveform", &payload);
    }
}

static EVENT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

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

fn foreground_app() -> Option<String> {
    unsafe {
        let hwnd: HWND = GetForegroundWindow();
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let handle =
            OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, false, pid).ok()?;
        let mut buf = [0u16; 260];
        let len = GetModuleBaseNameW(handle, None, &mut buf);
        if len == 0 {
            return None;
        }
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

// ── Text injection: clipboard + Ctrl+V via SendInput ────────────────────────────

fn key_event(vk: u16, up: bool) -> INPUT {
    let mut ki = KEYBDINPUT {
        wVk: VIRTUAL_KEY(vk),
        ..Default::default()
    };
    if up {
        ki.dwFlags = KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0 { ki },
    }
}

pub fn paste_text(text: &str) -> anyhow::Result<()> {
    use arboard::Clipboard;
    let mut cb = Clipboard::new()?;
    cb.set_text(text.to_string())?;
    std::thread::sleep(Duration::from_millis(80));

    // Release Alt and Shift first so SendInput sends pure Ctrl+V instead of Ctrl+Alt+V
    let inputs = [
        key_event(VK_MENU.0, true),
        key_event(VK_LMENU.0, true),
        key_event(VK_RMENU.0, true),
        key_event(VK_CONTROL.0, false),
        key_event(VK_V.0, false),
        key_event(VK_V.0, true),
        key_event(VK_CONTROL.0, true),
    ];
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
    eprintln!("[sonor:win] pasted {} chars into active window", text.len());
    Ok(())
}

// ── Cleanup Engine (Snippets -> Rules / Local LLM / Cloud) ────────────────────────

fn clean_transcript(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let lower = trimmed.to_lowercase();
    let lower_clean = lower.trim_matches(|c: char| !c.is_alphanumeric()).trim();
    if matches!(
        lower_clean,
        "silence"
            | "music"
            | "applause"
            | "laughter"
            | "whispering"
            | "inaudible"
            | "blank_audio"
            | "thank you for watching"
            | "thanks for watching"
            | "thank you"
            | "you"
            | "subtitles by"
            | "bye"
    ) {
        return String::new();
    }

    // 1. Snippet Expansion Check
    if let Some(sm) = SNIPPETS.get() {
        let store = sm.lock().unwrap();
        let expanded = store.expand(trimmed);
        if expanded != trimmed {
            eprintln!("[voiceflow:win] expanded snippet: '{}' -> '{}'", trimmed, expanded);
            return expanded;
        }
    }

    let settings = current_settings();

    // 2. Local LLM Cleanup
    if matches!(settings.cleanup_mode, CleanupMode::Local) {
        if let Some(wm) = LOCAL_WORKER.get() {
            let mut worker_guard = wm.lock().unwrap();
            if worker_guard.is_none() {
                *worker_guard = crate::local_llm::spawn_default();
            }
            if let Some(w) = worker_guard.as_mut() {
                let system_prompt = if let Some(pm) = PROMPTS.get() {
                    pm.lock().unwrap().get_active_prompt().system_prompt.clone()
                } else {
                    "You are a helpful voice dictation assistant. Clean up verbal fillers and stutters while preserving the speaker's original meaning.".to_string()
                };

                match w.transform(&system_prompt, trimmed) {
                    Ok(cleaned) => {
                        let cleaned = cleaned.trim().to_string();
                        if !cleaned.is_empty() && matches!(evaluate_gates(trimmed, &cleaned), GateVerdict::Pass) {
                            eprintln!("[sonor:win] LLM cleaned: '{}'", cleaned);
                            return cleaned;
                        }
                    }
                    Err(e) => {
                        eprintln!("[sonor:win] local LLM clean error: {e}");
                    }
                }
            }
        }
    }

    // 3. Fallback / Default: Rule-based regex cleanup
    let provider = sonor_cleanup::RuleBasedProvider::new();
    match provider.cleanup(trimmed) {
        Ok(cleaned) => {
            if matches!(evaluate_gates(trimmed, &cleaned), GateVerdict::Pass) {
                cleaned
            } else {
                trimmed.to_string()
            }
        }
        Err(_) => trimmed.to_string(),
    }
}

fn record_dictation(text: &str, duration_secs: f32, app: Option<String>) {
    let words = sonor_core::stats::count_words(text);
    if words == 0 {
        return;
    }
    if let Some(m) = STATS.get() {
        let mut store = m.lock().unwrap();
        let duration_ms = (duration_secs.max(0.0) * 1000.0) as u32;
        let chars = text.chars().count() as u32;
        store.record(words, duration_ms, chars, unix_now(), text.to_string(), app);
        let _ = store.save(&stats_path());
    }
}

// ── Push-to-talk pipeline ───────────────────────────────────────────────────────

fn on_ptt_down() {
    if RECORDING.swap(true, Ordering::SeqCst) {
        return;
    }
    let start_time = Instant::now();
    let _ = CLOCK.set(start_time);
    emit_bar("recording");

    match sonor_audio::start(|bars| {
        emit_waveform(bars);
    }) {
        Ok(handle) => {
            if let Some(c) = CAPTURE.get() {
                *c.lock().unwrap() = Some(handle);
            }
        }
        Err(e) => {
            eprintln!("[sonor:win] mic capture start error: {e}");
        }
    }
}

fn on_ptt_up() {
    if !RECORDING.swap(false, Ordering::SeqCst) {
        return;
    }
    emit_bar("transcribing");

    let capture_handle = CAPTURE.get().and_then(|c| c.lock().unwrap().take());
    let app = foreground_app();

    std::thread::spawn(move || {
        let capture = match capture_handle {
            Some(h) => h.stop(),
            None => None,
        };

        let (raw_transcript, duration_secs) = if let Some(audio) = capture {
            let duration = audio.duration_secs();
            let pcm16k = sonor_audio::resample_to_16k(&audio.samples, audio.sample_rate);

            let asr = ASR.get_or_init(|| {
                let p = whisper_model_path();
                eprintln!("[sonor:win] loading whisper model from {:?}", p);
                Arc::new(sonor_asr::WhisperEngine::load(&p).expect("failed to load whisper model"))
            });

            match asr.transcribe(&pcm16k) {
                Ok(t) => {
                    eprintln!("[sonor:win] transcribed ({:.1}s audio): '{}'", duration, t.text);
                    (t.text, duration)
                }
                Err(e) => {
                    eprintln!("[sonor:win] whisper transcribe error: {e}");
                    (String::new(), duration)
                }
            }
        } else {
            (String::new(), 0.0)
        };

        if !raw_transcript.is_empty() {
            emit_bar("done");
            let text = clean_transcript(&raw_transcript);
            if !text.is_empty() {
                emit_dictation(&text, duration_secs);

                let is_self = app.as_deref().map(|a| {
                    let al = a.to_lowercase();
                    al.contains("sonor") || al.contains("sonor") || al.contains("sonor")
                }).unwrap_or(false);

                if !is_self {
                    if let Err(e) = paste_text(&text) {
                        eprintln!("[sonor:win] paste failed: {e}");
                    }
                }
                record_dictation(&text, duration_secs, app);
            }
        }

        std::thread::sleep(Duration::from_millis(400));
        emit_bar("idle");
    });
}

static CTRL_HELD: AtomicBool = AtomicBool::new(false);
static ALT_HELD: AtomicBool = AtomicBool::new(false);
static F8_HELD: AtomicBool = AtomicBool::new(false);

pub fn ptt_start() {
    on_ptt_down();
}

pub fn ptt_stop() {
    on_ptt_up();
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let vk = kb.vkCode as u16;

        let is_ctrl = vk == VK_CONTROL.0 || vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0 || vk == 0x11 || vk == 0xA2 || vk == 0xA3;
        let is_alt = vk == VK_MENU.0 || vk == VK_LMENU.0 || vk == VK_RMENU.0 || vk == 0x12 || vk == 0xA4 || vk == 0xA5;
        let is_f8 = vk == VK_F8.0 || vk == 0x77;

        match wparam.0 as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => {
                if is_ctrl {
                    CTRL_HELD.store(true, Ordering::SeqCst);
                }
                if is_alt {
                    ALT_HELD.store(true, Ordering::SeqCst);
                }
                if is_f8 {
                    F8_HELD.store(true, Ordering::SeqCst);
                }

                let combo_active = (CTRL_HELD.load(Ordering::SeqCst) && ALT_HELD.load(Ordering::SeqCst))
                    || F8_HELD.load(Ordering::SeqCst);

                if combo_active && !RECORDING.load(Ordering::SeqCst) {
                    eprintln!("[sonor:win] Push-to-Talk triggered (Ctrl+Alt down) -> RECORDING START");
                    on_ptt_down();
                }
            }
            WM_KEYUP | WM_SYSKEYUP => {
                if is_ctrl {
                    CTRL_HELD.store(false, Ordering::SeqCst);
                }
                if is_alt {
                    ALT_HELD.store(false, Ordering::SeqCst);
                }
                if is_f8 {
                    F8_HELD.store(false, Ordering::SeqCst);
                }

                let combo_active = (CTRL_HELD.load(Ordering::SeqCst) && ALT_HELD.load(Ordering::SeqCst))
                    || F8_HELD.load(Ordering::SeqCst);

                if !combo_active && RECORDING.load(Ordering::SeqCst) {
                    eprintln!("[sonor:win] Push-to-Talk released (Ctrl or Alt up) -> RECORDING STOP");
                    on_ptt_up();
                }
            }
            _ => {}
        }
    }
    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

fn spawn_hook_thread() {
    std::thread::spawn(|| unsafe {
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), None, 0);
        if let Ok(h) = hook {
            eprintln!("[sonor:win] keyboard hook successfully active (HHOOK={:?})", h);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).into() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        } else {
            eprintln!("[sonor:win] failed to install keyboard hook: {:?}", hook.err());
        }
    });
}

// ── Public surface ──────────────────────────────────────────────────────────────

pub fn install(app: AppHandle) {
    let _ = APP.set(app);
    let _ = CLOCK.set(Instant::now());
    let _ = CAPTURE.set(Mutex::new(None));
    let _ = SETTINGS.set(Mutex::new(sonor_core::Settings::load(&settings_path())));
    let _ = DICTIONARY.set(Mutex::new(sonor_core::DictionaryStore::load(&dict_path())));
    let _ = STATS.set(Mutex::new(sonor_core::StatsStore::load(&stats_path())));
    let _ = SNIPPETS.set(Mutex::new(sonor_core::SnippetStore::load_or_default(&snippets_path())));
    let _ = PROMPTS.set(Mutex::new(sonor_core::PromptStore::load_or_default(&prompts_path())));
    let _ = LOCAL_WORKER.set(Mutex::new(None));

    // Pre-warm the Whisper model in background
    std::thread::spawn(|| {
        let p = whisper_model_path();
        if p.exists() {
            eprintln!("[sonor:win] pre-warming whisper model from {:?}", p);
            let _ = ASR.get_or_init(|| {
                Arc::new(sonor_asr::WhisperEngine::load(&p).expect("failed to load whisper model"))
            });
            eprintln!("[sonor:win] whisper model pre-warmed successfully");
        }
        // Also prewarm local LLM if model exists
        if let Some(wm) = LOCAL_WORKER.get() {
            let mut guard = wm.lock().unwrap();
            *guard = crate::local_llm::spawn_default();
        }
    });

    spawn_hook_thread();
    eprintln!("[sonor:win] keyboard hook installed (push-to-talk: Ctrl + Alt / F8)");
}

pub fn current_settings() -> sonor_core::Settings {
    SETTINGS
        .get()
        .map(|m| m.lock().unwrap().clone())
        .unwrap_or_default()
}

pub fn update_settings(new: sonor_core::Settings) {
    if let Some(m) = SETTINGS.get() {
        let mut s = m.lock().unwrap();
        *s = new.clone();
        let _ = s.save(&settings_path());
    }
}

pub fn rebuild_providers() {}

pub fn stats_summary(tz_offset_minutes: i32) -> StatsSummary {
    STATS
        .get()
        .map(|m| m.lock().unwrap().summary(tz_offset_minutes, unix_now()))
        .unwrap_or_else(|| sonor_core::StatsStore::default().summary(tz_offset_minutes, unix_now()))
}

pub fn history(limit: usize) -> Vec<sonor_core::HistoryItem> {
    STATS
        .get()
        .map(|m| m.lock().unwrap().history(limit))
        .unwrap_or_default()
}

pub fn dictionary_entries() -> Vec<crate::hotkey::DictEntryDto> {
    DICTIONARY
        .get()
        .map(|m| {
            m.lock()
                .unwrap()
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
        let mut store = m.lock().unwrap();
        store.add(correct, mishears, sonor_core::DictSource::Manual);
        let _ = store.save(&dict_path());
    }
}

pub fn dictionary_remove(correct: &str) {
    if let Some(m) = DICTIONARY.get() {
        let mut store = m.lock().unwrap();
        if store.remove(correct) {
            let _ = store.save(&dict_path());
        }
    }
}

#[allow(dead_code)]
pub fn dictionary_learn(correct: String, mishears: Vec<String>) {
    if let Some(m) = DICTIONARY.get() {
        let mut store = m.lock().unwrap();
        store.add(correct, mishears, sonor_core::DictSource::Auto);
        let _ = store.save(&dict_path());
    }
}

// ── Snippets API ───────────────────────────────────────────────────────────────

pub fn get_snippets() -> Vec<sonor_core::Snippet> {
    SNIPPETS
        .get()
        .map(|m| m.lock().unwrap().snippets.clone())
        .unwrap_or_default()
}

pub fn save_snippet(snippet: sonor_core::Snippet) {
    if let Some(m) = SNIPPETS.get() {
        let mut store = m.lock().unwrap();
        store.add_or_update(snippet);
        let _ = store.save(&snippets_path());
    }
}

pub fn delete_snippet(id: &str) -> bool {
    if let Some(m) = SNIPPETS.get() {
        let mut store = m.lock().unwrap();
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
        .map(|m| m.lock().unwrap().clone())
        .unwrap_or_default()
}

pub fn save_prompt(preset: sonor_core::PromptPreset) {
    if let Some(m) = PROMPTS.get() {
        let mut store = m.lock().unwrap();
        store.add_or_update(preset);
        let _ = store.save(&prompts_path());
    }
}

pub fn delete_prompt(id: &str) -> bool {
    if let Some(m) = PROMPTS.get() {
        let mut store = m.lock().unwrap();
        let res = store.remove(id);
        let _ = store.save(&prompts_path());
        res
    } else {
        false
    }
}

pub fn set_active_prompt(id: &str) -> bool {
    if let Some(m) = PROMPTS.get() {
        let mut store = m.lock().unwrap();
        let res = store.set_active(id.to_string());
        let _ = store.save(&prompts_path());
        res
    } else {
        false
    }
}

pub fn test_llm_transform(system_prompt: &str, text: &str) -> Result<String, String> {
    if let Some(wm) = LOCAL_WORKER.get() {
        let mut guard = wm.lock().unwrap();
        if guard.is_none() {
            *guard = crate::local_llm::spawn_default();
        }
        if let Some(w) = guard.as_mut() {
            return w.transform(system_prompt, text).map_err(|e| e.to_string());
        }
    }
    Err("Local LLM worker not available. Ensure model is in %APPDATA%\\VoiceFlow\\models".to_string())
}
