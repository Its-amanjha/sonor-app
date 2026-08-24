# Sonor — Design Specification

**Author**: User & AI Assistant  
**Date**: 2026-08-09  
**Status**: Approved & Implemented  
**Project Name**: **Sonor**  
**Target Platform**: Windows 10/11 & macOS  
**Resource Target**: Optimized for 8GB RAM Systems (Total App Memory Footprint: ~150MB – 1.25GB RAM)

---

## 1. Executive Summary

**Sonor** is a blazing-fast, 100% on-device voice dictation and acoustic velocity engine built from scratch. When triggered via a global push-to-talk hotkey (`Ctrl + Alt` or `F8`), Sonor records mic audio, transcribes speech on-device using a lightweight Whisper model, cleans filler words and spoken self-corrections using a local LLM engine (SmolLM2-1.7B GGUF) or cloud APIs, and pastes the cleaned text directly into whichever desktop application has focus.

---

## 2. Architecture & Subsystems

Sonor follows a modular multi-crate Tauri v2 architecture designed for safety, performance, and low memory usage:

```
                              ┌────────────────────────┐
                              │ Global Hotkey Trigger  │
                              └───────────┬────────────┘
                                          ▼
┌──────────────────────────────────────────────────────────────────────────────────┐
│ Sonor Tauri Core Shell (src-tauri)                                               │
│  - Hosts Floating Bar Overlay & Hub Dashboard                                    │
│  - Manages Windows Low-Level Hook (win.rs) & macOS CGEventTap (hotkey.rs)        │
└─────────────────────────────────────────┬────────────────────────────────────────┘
                                          ▼
┌──────────────────────────────────────────────────────────────────────────────────┐
│ crates/sonor-core (Pure Reducer State Machine & Gating)                          │
│  - States: Idle -> Recording -> Processing -> Done / Error                       │
│  - Anti-hallucination Gating (preserves numbers, URLs, emails, edit ceilings)    │
└─────────────────────────────────────────┬────────────────────────────────────────┘
                                          ▼
┌─────────────────────────────────────────┼────────────────────────────────────────┐
│ Audio Stream & Meter                    │ Speech Recognition (ASR)               │
│ crates/sonor-audio                      │ crates/sonor-asr                       │
│ - Mic capture via cpal @ 16kHz mono     │ - whisper.cpp engine (ggml-base.en)    │
│ - RMS amplitude stream for waveform UI  │ - ~148MB RAM footprint                 │
└─────────────────────────────────────────┴────────────────────────────────────────┘
                                          ▼
┌──────────────────────────────────────────────────────────────────────────────────┐
│ Hybrid Cleanup Provider Engine (crates/sonor-cleanup)                            │
│  - Cloud Mode: OpenAI / Anthropic / OpenRouter API (0 MB Local RAM)              │
│  - Local Offline Mode (Default): SmolLM2-1.7B-Instruct-Q4_K_M.gguf (~1.2 GB RAM) │
│  - Rule Engine Mode: Built-in Rust regex engine (0 MB RAM, Instant Fallback)     │
└─────────────────────────────────────────┬────────────────────────────────────────┘
                                          ▼
┌──────────────────────────────────────────────────────────────────────────────────┐
│ Native Clipboard & Injection (src-tauri/src/win.rs)                              │
│  - Copies cleaned text to clipboard and triggers Cmd+V / Ctrl+V keystroke        │
└──────────────────────────────────────────────────────────────────────────────────┘
```

---

## 3. Subsystem Detailed Specifications

### A. State Machine (`crates/sonor-core/src/state`)
* **States**: `Idle`, `Recording { mode, session_id }`, `Finalizing`, `Done`, `Error`.
* **Transitions**:
  * **Push-to-Talk (Hold)**: Press hotkey $\rightarrow$ Start Recording. Release hotkey $\rightarrow$ Stop & Process.
  * **Hands-Free Lock**: Double-tap hotkey $\rightarrow$ Lock Recording state until explicit Stop or hotkey re-press.
  * **Session Cap**: Max 20 minutes with warning notification at 19 minutes.

### B. Speech Recognition (`crates/sonor-asr`)
* Engine: Embedded `whisper.cpp` (`whisper-rs` bindings).
* Recommended Model: `ggml-base.en.bin` (~148MB RAM).
* Alternative Models: `ggml-tiny.en.bin` (~75MB RAM) or `ggml-small.en.bin` (~460MB RAM).

### C. Hybrid Cleanup Engine (`crates/sonor-cleanup`)
* **Unified Seam**: `pub trait CleanupProvider { fn cleanup(&self, raw: &str, ctx: &CleanupContext) -> Result<String>; }`
* **Providers**:
  1. `OpenAiProvider`: Speaks OpenAI-compatible JSON API format. Compatible with OpenAI (`gpt-4o-mini`), Groq (`llama-3.1-8b-instant`), and OpenRouter. Keys stored in OS Keychain.
  2. `LocalLlmWorker`: IPC worker running `llama.cpp` with `SmolLM2-1.7B-Instruct-Q4_K_M.gguf`.
  3. `RuleBasedProvider`: Pure Rust regex parser stripping fillers (`"um"`, `"uh"`, `"like"`), capitalizing sentences, and trimming whitespace.
* **Deterministic Gating (`gates.rs`)**:
  * Verifies must-preserve entities (digit sequences $\ge 4$, URLs, emails).
  * Enforces maximum edit distance ratio.
  * Rejects conversational AI greetings (*"Sure, here is your text"*).

### D. User Interface (`ui/`)
* **Floating Status Bar (`ui/src/overlay`)**: Transparent, frameless lozenge anchored at the bottom-center of the screen. Animated live RMS waveform.
* **Main Dashboard Hub (`ui/src/hub`)**:
  * Dictation history & word count stats.
  * Personal dictionary manager (custom words and mishears).
  * Settings manager (Cleanup mode toggle, API key configuration, Model file path selection).

---

## 4. Model Installation Guide

### Model Files Required:
1. **Whisper Base ASR Model**: `ggml-base.en.bin` (~148 MB)
2. **SmolLM2 1.7B Local LLM Model**: `SmolLM2-1.7B-Instruct-Q4_K_M.gguf` (~1.06 GB)

### Directory Locations:
* **Windows**: `%APPDATA%\Sonor\models\` (e.g. `C:\Users\<YourUser>\AppData\Roaming\Sonor\models\`)
* **macOS**: `~/Library/Application Support/Sonor/models/`

### Download Commands:

#### Windows (PowerShell):
```powershell
# Create models directory
New-Item -ItemType Directory -Force -Path "$env:APPDATA\Sonor\models"

# Download Whisper Base ASR Model (~148 MB)
Invoke-WebRequest -Uri "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin" -OutFile "$env:APPDATA\Sonor\models\ggml-base.en.bin"

# Download SmolLM2 1.7B Local LLM Model (~1.06 GB)
Invoke-WebRequest -Uri "https://huggingface.co/HuggingFaceTB/SmolLM2-1.7B-Instruct-GGUF/resolve/main/smollm2-1.7b-instruct-q4_k_m.gguf" -OutFile "$env:APPDATA\Sonor\models\SmolLM2-1.7B-Instruct-Q4_K_M.gguf"
```

#### macOS (Terminal):
```bash
# Create models directory
mkdir -p "$HOME/Library/Application Support/Sonor/models"

# Download Whisper Base ASR Model (~148 MB)
curl -L "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin" -o "$HOME/Library/Application Support/Sonor/models/ggml-base.en.bin"

# Download SmolLM2 1.7B Local LLM Model (~1.06 GB)
curl -L "https://huggingface.co/HuggingFaceTB/SmolLM2-1.7B-Instruct-GGUF/resolve/main/smollm2-1.7b-instruct-q4_k_m.gguf" -o "$HOME/Library/Application Support/Sonor/models/SmolLM2-1.7B-Instruct-Q4_K_M.gguf"
```

---

## 5. Verification & Testing Plan

1. **Unit Tests**:
   * State Machine transition tests (`crates/sonor-core/src/state/machine.rs`).
   * Gating safety net tests (`crates/sonor-core/src/cleanup/gates.rs`).
   * Rule-based filler stripping tests.
2. **Integration Verification**:
   * Hotkey trigger $\rightarrow$ Audio recording $\rightarrow$ Whisper ASR transcription $\rightarrow$ Hybrid cleanup $\rightarrow$ Clipboard injection.
3. **Resource Benchmark**:
   * Confirm idle RAM footprint is under 150MB with Cloud mode, and under 1.25GB with SmolLM2 1.7B Local mode.
