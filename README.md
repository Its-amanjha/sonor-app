# 🎙️ Sonor

**Sonor** is a blazing fast, 100% on-device voice dictation and acoustic velocity engine built with **Rust**, **Tauri v2**, and **Whisper**.

Hold your push-to-talk key (**`Ctrl + Alt`** or **`F8`**), speak naturally, and clean, formatted text instantly lands wherever your cursor is — with zero cloud latency and complete data privacy.

---

## ✨ Features

- ⚡ **Sub-Second Local Latency (~150ms)**: Multi-threaded AVX2/AVX-512 SIMD Whisper execution running directly on your CPU cores with zero network delay.
- 🔒 **100% Private & Offline**: Zero audio or text ever leaves your device. Works completely on airplanes, trains, or offline environments.
- 🎯 **Universal Push-to-Talk (`Ctrl + Alt`)**: Speak directly into any application (VS Code, Chrome, Discord, Slack, Obsidian, Terminal, etc.).
- 📝 **In-App Scratchpad**: Distraction-free voice canvas to brain-dump long paragraphs, track live reading metrics, and export with one click.
- 📊 **Real-Time Telemetry & Insights**: Dynamic Words-Per-Minute gauge, 16-week consistency rhythm heatmap, and foreground application usage analytics.
- 📚 **Personal Vocabulary & Snippets**: Custom word mappings, phonetic mishear overrides, and dynamic snippet expansion (`/shrug`, `/meeting`, etc.).
- 🎨 **Minimalist Obsidian UI**: High-end typography, emerald acoustic wave branding, and sleek dark mode overlays.

---

## 🏗️ Architecture

Sonor is structured as a modular Rust workspace:

```
crates/
  sonor-core/        State machine, dictionary, telemetry, and snippet expansion
  sonor-audio/       CPAL low-latency microphone capture & 16kHz resampling
  sonor-asr/         whisper.cpp engine bindings with SIMD acceleration
  sonor-cleanup/     Deterministic rules, punctuation gates, and LLM transform adapters
  sonor-llm-worker/  Local SmolLM2 GGUF worker via llama.cpp
src-tauri/           Native Windows Win32 keyboard hooks, SendInput injection & Tauri IPC
ui/                  React 18 + TypeScript + Vite modern dashboard and floating overlay
```

---

## 🚀 Getting Started

### Prerequisites
- **Node.js** (v18+)
- **Rust** (stable toolchain)
- **C++ Build Tools** (MSVC on Windows / Xcode on macOS)

### Quick Start

1. **Clone the repository**:
   ```bash
   git clone https://github.com/your-username/sonor.git
   cd sonor
   ```

2. **Install frontend dependencies**:
   ```bash
   cd ui
   npm install
   cd ..
   ```

3. **Download Models**:
   Place the Whisper ASR and SmolLM2 GGUF models in your local App Data directory:
   * **Whisper ASR**: `%APPDATA%\Sonor\models\ggml-base.en.bin`
   * **SmolLM2 LLM**: `%APPDATA%\Sonor\models\SmolLM2-1.7B-Instruct-Q4_K_M.gguf`

4. **Run in Development Mode**:
   ```bash
   npx @tauri-apps/cli dev
   ```

5. **Build Release Binary**:
   ```bash
   npx @tauri-apps/cli build
   ```

---

## ⌨️ Controls & Shortcuts

| Action | Shortcut | Description |
| :--- | :--- | :--- |
| **Push-to-Talk** | `Ctrl + Alt` | Hold to speak, release to insert text |
| **Alternative Hotkey** | `F8` | Single-key push-to-talk toggle |
| **Open Hub** | System Tray / Taskbar | Access Insights, Scratchpad, Snippets, and Dictionary |

---

## 📄 License

MIT License. Designed and built with high-velocity engineering.
