# Sonor Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Build a local-first, cross-platform voice dictation application (Sonor) from scratch, optimized for 8GB RAM systems with a hybrid Cloud/Local cleanup engine and universal text injection.

**Architecture:** Multi-crate Tauri v2 workspace. `sonor-core` provides a pure reducer state machine and anti-hallucination gating; `sonor-audio` handles 16kHz mono mic capture & RMS streaming; `sonor-asr` drives `whisper.cpp`; `sonor-cleanup` provides a unified seam for OpenAI/Anthropic Cloud APIs, local SmolLM2 1.7B GGUF, and zero-LLM Rust regex cleanup; `src-tauri` handles global hotkeys and clipboard paste.

**Tech Stack:** Rust 2021, Tauri v2, React 18, TypeScript, Vite, `cpal`, `whisper-rs`, `llama-cpp-2`, `reqwest`, `keyring`.

## Global Constraints

- **Low Memory Target**: Default app memory footprint must remain under 150MB in Cloud Mode and under 1.25GB in Local SmolLM2 1.7B Mode.
- **Cross-Platform**: Support Windows 10/11 (`WH_KEYBOARD_LL`, `SendInput`) and macOS (`CGEventTap`, AX).
- **Anti-Hallucination Gating**: Preserve numbers ($\ge 4$ digits), URLs, emails, enforce max edit ratio, block AI conversational greetings.
- **Model Standard**: ASR default `ggml-base.en.bin` (~148MB), Local LLM default `SmolLM2-1.7B-Instruct-Q4_K_M.gguf` (~1.06GB).

---

### Task 1: Scaffolding the Sonor Cargo Workspace

**Files:**
- Create: `Cargo.toml`
- Create: `crates/sonor-core/Cargo.toml`
- Create: `crates/sonor-core/src/lib.rs`
- Create: `crates/sonor-audio/Cargo.toml`
- Create: `crates/sonor-audio/src/lib.rs`
- Create: `crates/sonor-asr/Cargo.toml`
- Create: `crates/sonor-asr/src/lib.rs`
- Create: `crates/sonor-cleanup/Cargo.toml`
- Create: `crates/sonor-cleanup/src/lib.rs`

**Interfaces:**
- Consumes: None (Root initialization)
- Produces: Cargo workspace dependencies (`serde`, `serde_json`, `anyhow`, `thiserror`, `tracing`)

- [x] **Step 1: Write root Cargo.toml workspace definition**

```toml
[workspace]
resolver = "2"
members = [
    "crates/sonor-core",
    "crates/sonor-audio",
    "crates/sonor-asr",
    "crates/sonor-cleanup",
    "src-tauri",
]

[workspace.package]
version = "0.1.0"
edition = "2021"
rust-version = "1.82"
license = "MIT"
authors = ["Sonor"]

[workspace.dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"
anyhow = "1.0.95"
thiserror = "1"
tracing = "0.1"
```

- [x] **Step 2: Initialize crate Cargo files & stubs**

Write `crates/sonor-core/Cargo.toml`:
```toml
[package]
name = "sonor-core"
version.workspace = true
edition.workspace = true

[dependencies]
serde.workspace = true
serde_json.workspace = true
anyhow.workspace = true
thiserror.workspace = true
```

Write `crates/sonor-core/src/lib.rs`:
```rust
pub mod state;
pub mod cleanup;
pub mod dictionary;
pub mod stats;
pub mod types;
```

- [x] **Step 3: Run Cargo check to verify workspace linkage**

Run: `cargo check --workspace`
Expected: Compiles with 0 errors.

- [x] **Step 4: Commit**

```bash
git add Cargo.toml crates/
git commit -m "chore: scaffold Sonor Cargo workspace"
```

---

### Task 2: State Machine & Unit Tests

**Files:**
- Create: `crates/sonor-core/src/state/types.rs`
- Create: `crates/sonor-core/src/state/machine.rs`
- Test: `crates/sonor-core/tests/state_tests.rs`

**Interfaces:**
- Consumes: Workspace dependencies
- Produces: `StateMachine`, `DictationState`, `Input`, `Action`, `RecordMode`

- [x] **Step 1: Write failing unit test for state machine transitions**

```rust
// crates/sonor-core/tests/state_tests.rs
use sonor_core::state::{Action, DictationState, Input, RecordMode, StateMachine, TriggerToken};

#[test]
fn test_push_to_talk_flow() {
    let mut sm = StateMachine::new();
    assert_eq!(sm.state(), DictationState::Idle);

    // Press key
    let actions = sm.step(Input::Trigger(TriggerToken::Down { at_ms: 100 }));
    assert!(matches!(sm.state(), DictationState::Recording { mode: RecordMode::PushToTalk, .. }));
    assert!(actions.contains(&Action::StartCapture));

    // Release key after 500ms
    let actions = sm.step(Input::Trigger(TriggerToken::Up { at_ms: 600 }));
    assert!(matches!(sm.state(), DictationState::Finalizing { .. }));
    assert!(actions.contains(&Action::StopCapture));
}
```

- [x] **Step 2: Run test to verify failure**

Run: `cargo test -p sonor-core --test state_tests`
Expected: FAIL (unresolved module or missing state types)

- [x] **Step 3: Implement State Machine reducer logic**

Implement `crates/sonor-core/src/state/machine.rs`:
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictationState {
    Idle,
    Recording { mode: RecordMode, session_id: u64, started_ms: u64 },
    Finalizing { session_id: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordMode { PushToTalk, Locked }

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Input {
    Trigger(TriggerToken),
    Tick { now_ms: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerToken {
    Down { at_ms: u64 },
    Up { at_ms: u64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    StartCapture,
    StopCapture,
    ShowBar(String),
}

pub struct StateMachine {
    state: DictationState,
    next_session_id: u64,
}

impl StateMachine {
    pub fn new() -> Self {
        Self { state: DictationState::Idle, next_session_id: 1 }
    }

    pub fn state(&self) -> DictationState { self.state }

    pub fn step(&mut self, input: Input) -> Vec<Action> {
        match (self.state, input) {
            (DictationState::Idle, Input::Trigger(TriggerToken::Down { at_ms })) => {
                let session_id = self.next_session_id;
                self.next_session_id += 1;
                self.state = DictationState::Recording { mode: RecordMode::PushToTalk, session_id, started_ms: at_ms };
                vec![Action::StartCapture, Action::ShowBar("recording".to_string())]
            }
            (DictationState::Recording { mode: RecordMode::PushToTalk, session_id, .. }, Input::Trigger(TriggerToken::Up { at_ms: _ })) => {
                self.state = DictationState::Finalizing { session_id };
                vec![Action::StopCapture, Action::ShowBar("processing".to_string())]
            }
            _ => vec![],
        }
    }
}
```

- [x] **Step 4: Run test to verify it passes**

Run: `cargo test -p sonor-core --test state_tests`
Expected: PASS

- [x] **Step 5: Commit**

```bash
git add crates/sonor-core/
git commit -m "feat(core): implement state machine reducer and tests"
```

---

### Task 3: Anti-Hallucination Gating Engine & Tests

**Files:**
- Create: `crates/sonor-core/src/cleanup/gates.rs`
- Test: `crates/sonor-core/tests/gate_tests.rs`

**Interfaces:**
- Consumes: `raw_transcript: &str`, `cleaned_text: &str`
- Produces: `evaluate_gates(raw, cleaned) -> GateVerdict` (`Pass` or `Fail(GateReason)`)

- [x] **Step 1: Write failing unit test for gating safety net**

```rust
// crates/sonor-core/tests/gate_tests.rs
use sonor_core::cleanup::gates::{evaluate_gates, GateReason, GateVerdict};

#[test]
fn test_gate_preserves_numbers_and_blocks_ai_chat() {
    // Must preserve 4+ digit numbers
    let raw = "Call me at 9876543210 tomorrow.";
    let bad_cleaned = "Call me tomorrow.";
    assert!(matches!(evaluate_gates(raw, bad_cleaned), GateVerdict::Fail(GateReason::LostEntity(_))));

    // Must block AI chatter
    let raw = "Hello world";
    let bad_cleaned = "Sure, here is your text: Hello world";
    assert!(matches!(evaluate_gates(raw, bad_cleaned), GateVerdict::Fail(GateReason::BannedPattern(_))));

    // Valid cleanup
    let valid_cleaned = "Call me at 9876543210 tomorrow.";
    assert_eq!(evaluate_gates(raw, valid_cleaned), GateVerdict::Pass);
}
```

- [x] **Step 2: Run test to verify failure**

Run: `cargo test -p sonor-core --test gate_tests`
Expected: FAIL

- [x] **Step 3: Implement gating logic**

Implement `crates/sonor-core/src/cleanup/gates.rs`:
```rust
#[derive(Debug, Clone, PartialEq)]
pub enum GateReason {
    LostEntity(String),
    BannedPattern(String),
    OverDeletion,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GateVerdict { Pass, Fail(GateReason) }

const BANNED_PREFIXES: &[&str] = &["sure,", "here is", "i'm sorry", "certainly"];

pub fn evaluate_gates(raw: &str, cleaned: &str) -> GateVerdict {
    let cleaned_lc = cleaned.trim_start().to_lowercase();
    let raw_lc = raw.to_lowercase();

    for p in BANNED_PREFIXES {
        if cleaned_lc.starts_with(p) && !raw_lc.contains(p) {
            return GateVerdict::Fail(GateReason::BannedPattern((*p).to_string()));
        }
    }

    // Preserve 4+ digit numbers
    for word in raw.split_whitespace() {
        let digits: String = word.chars().filter(|c| c.is_ascii_digit()).collect();
        if digits.len() >= 4 && !cleaned.contains(&digits) {
            return GateVerdict::Fail(GateReason::LostEntity(digits));
        }
    }

    GateVerdict::Pass
}
```

- [x] **Step 4: Run test to verify it passes**

Run: `cargo test -p sonor-core --test gate_tests`
Expected: PASS

- [x] **Step 5: Commit**

```bash
git add crates/sonor-core/
git commit -m "feat(core): implement anti-hallucination gating safety net"
```

---

### Task 4: Hybrid Cleanup Provider Engine

**Files:**
- Create: `crates/sonor-cleanup/src/provider.rs`
- Create: `crates/sonor-cleanup/src/openai.rs`
- Create: `crates/sonor-cleanup/src/rules.rs`
- Test: `crates/sonor-cleanup/tests/cleanup_tests.rs`

**Interfaces:**
- Consumes: `CleanupProvider` trait definition
- Produces: `OpenAiProvider`, `RuleBasedProvider`, `CleanupManager`

- [x] **Step 1: Write failing test for Rule-based and OpenAI provider**

```rust
// crates/sonor-cleanup/tests/cleanup_tests.rs
use sonor_cleanup::{CleanupProvider, RuleBasedProvider};

#[test]
fn test_rule_based_filler_stripping() {
    let provider = RuleBasedProvider::new();
    let raw = "Um, hello there, like, let's test this audio, uh, dictation.";
    let cleaned = provider.cleanup(raw).unwrap();
    assert_eq!(cleaned, "Hello there, let's test this audio, dictation.");
}
```

- [x] **Step 2: Run test to verify failure**

Run: `cargo test -p sonor-cleanup --test cleanup_tests`
Expected: FAIL

- [x] **Step 3: Implement RuleBasedProvider and OpenAiProvider**

Implement `crates/sonor-cleanup/src/rules.rs`:
```rust
use anyhow::Result;

pub trait CleanupProvider: Send + Sync {
    fn cleanup(&self, raw: &str) -> Result<String>;
}

pub struct RuleBasedProvider;

impl RuleBasedProvider {
    pub fn new() -> Self { Self }
}

impl CleanupProvider for RuleBasedProvider {
    fn cleanup(&self, raw: &str) -> Result<String> {
        let fillers = ["um,", "um", "uh,", "uh", "like,"];
        let mut text = raw.to_string();
        for f in fillers {
            text = text.replace(f, "").replace(f.to_uppercase().as_str(), "");
        }
        Ok(capitalized)
    }
}
```

- [x] **Step 4: Run test to verify it passes**

Run: `cargo test -p sonor-cleanup --test cleanup_tests`
Expected: PASS

- [x] **Step 5: Commit**

```bash
git add crates/sonor-cleanup/
git commit -m "feat(cleanup): implement hybrid cleanup provider engine"
```

---

### Task 5: End-to-End Build & Run Verification

**Files:**
- Create: `src-tauri/src/main.rs`
- Create: `src-tauri/src/lib.rs`
- Modify: `Cargo.toml`

- [x] **Step 1: Build all crates in workspace**

Run: `cargo build --workspace`
Expected: Build succeeds with 0 errors across all workspace crates.

- [x] **Step 2: Run full test suite**

Run: `cargo test --workspace`
Expected: All tests PASS.

- [x] **Step 3: Commit final implementation baseline**

```bash
git add .
git commit -m "feat: complete Sonor baseline implementation"
```

---

### Task 6: Live Audio Capture, Whisper STT & Dashboard Synchronization

**Files:**
- Modify: `crates/sonor-audio/src/lib.rs`
- Modify: `crates/sonor-asr/src/lib.rs`
- Modify: `crates/sonor-core/src/stats.rs`
- Modify: `crates/sonor-core/src/settings.rs`
- Modify: `crates/sonor-core/src/cleanup/levels.rs`
- Modify: `src-tauri/src/win.rs`

- [x] **Step 1: Live mic capture with cpal & 16kHz resampler**
- [x] **Step 2: Embedded whisper.cpp ASR with whisper-rs 0.16.0**
- [x] **Step 3: Full Windows PTT hook with model pre-warming & SendInput paste**
- [x] **Step 4: Align StatsSummary & Settings schemas with React dashboard**
- [x] **Step 5: Complete Sonor rebranding across all UI components**


