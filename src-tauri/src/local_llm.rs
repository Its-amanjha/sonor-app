//! Spawns and talks to the local-LLM cleanup worker (a separate process, so
//! llama.cpp and whisper.cpp never link into the same binary). One JSON request
//! per line over stdio: `{messages: [...]}` -> `{text: "..."}`.

use std::path::PathBuf;
#[cfg(not(target_os = "windows"))]
use std::{
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

#[cfg(not(target_os = "windows"))]
pub struct LocalWorker {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

#[cfg(not(target_os = "windows"))]
impl LocalWorker {
    pub fn spawn(worker_bin: &Path, model: &Path) -> anyhow::Result<Self> {
        let mut child = Command::new(worker_bin)
            .arg(model)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("no stdin"))?;
        let stdout = BufReader::new(child.stdout.take().ok_or_else(|| anyhow::anyhow!("no stdout"))?);
        Ok(Self { child, stdin, stdout })
    }

    /// Send one cleanup request (messages array) and read the response (blocks until line received).
    pub fn cleanup(&mut self, messages: &[serde_json::Value]) -> anyhow::Result<String> {
        let req = serde_json::json!({ "messages": messages, "max_tokens": 400 });
        let mut line = serde_json::to_string(&req)?;
        line.push('\n');
        self.stdin.write_all(line.as_bytes())?;
        self.stdin.flush()?;

        let mut resp = String::new();
        if self.stdout.read_line(&mut resp)? == 0 {
            anyhow::bail!("local worker closed");
        }
        let v: serde_json::Value = serde_json::from_str(&resp)?;
        if let Some(err) = v.get("error").and_then(|e| e.as_str()) {
            anyhow::bail!("local llm: {err}");
        }
        Ok(v.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string())
    }

    /// Helper to run a system prompt + user text turn
    pub fn transform(&mut self, system_prompt: &str, text: &str) -> anyhow::Result<String> {
        let messages = vec![
            serde_json::json!({ "role": "system", "content": system_prompt }),
            serde_json::json!({ "role": "user", "content": text }),
        ];
        self.cleanup(&messages)
    }
}

#[cfg(not(target_os = "windows"))]
impl Drop for LocalWorker {
    fn drop(&mut self) {
        let _ = self.child.kill();
    }
}

/// Platform application-support dir: `%APPDATA%\VoiceFlow` on Windows,
/// `~/Library/Application Support/VoiceFlow` on macOS.
fn app_support_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var("APPDATA").unwrap_or_default();
        let sonor = PathBuf::from(&base).join("Sonor");
        if !sonor.exists() {
            let _ = std::fs::create_dir_all(&sonor);
        }
        sonor
    }
    #[cfg(not(target_os = "windows"))]
    {
        let home = std::env::var("HOME").unwrap_or_default();
        let sonor = PathBuf::from(&home).join("Library/Application Support/Sonor");
        if !sonor.exists() {
            let _ = std::fs::create_dir_all(&sonor);
        }
        sonor
    }
}

/// Find the worker binary: next to the app executable (bundled), else the dev target dir.
pub fn worker_bin_path() -> Option<PathBuf> {
    let names = if cfg!(target_os = "windows") {
        vec!["sonor-llm-worker.exe", "voiceflow-llm-worker.exe"]
    } else {
        vec!["sonor-llm-worker", "voiceflow-llm-worker"]
    };

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in &names {
                let cand = dir.join(name);
                if cand.exists() {
                    return Some(cand);
                }
            }
        }
    }

    // Dev fallback
    #[cfg(target_os = "windows")]
    {
        let dev_dir = std::env::current_dir().unwrap_or_default();
        for profile in &["debug", "release"] {
            for name in &names {
                let cand = dev_dir.join("target").join(profile).join(name);
                if cand.exists() {
                    return Some(cand);
                }
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let home = std::env::var("HOME").unwrap_or_default();
        for name in &names {
            let dev = PathBuf::from(&home).join("VoiceFlow/target/release").join(name);
            if dev.exists() {
                return Some(dev);
            }
            let dev_alt = PathBuf::from(&home).join("WhimprFlow/target/release").join(name);
            if dev_alt.exists() {
                return Some(dev_alt);
            }
        }
    }
    None
}

/// The local cleanup model path (same models dir as whisper/ASR).
pub fn model_path() -> PathBuf {
    let dir = app_support_dir().join("models");
    for name in [
        "SmolLM2-1.7B-Instruct-Q4_K_M.gguf",
        "smollm2-1.7b-instruct-q4_k_m.gguf",
        "SmolLM2-1.7B-Instruct.gguf",
        "qwen2.5-1.5b-instruct-q4_k_m.gguf",
        "qwen3-4b-instruct-2507-q4_k_m.gguf",
    ] {
        let p = dir.join(name);
        if p.exists() {
            return p;
        }
    }
    // Also check alternate models paths if exists
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var("APPDATA").unwrap_or_default();
        for sub in ["VoiceFlow", "WhimprFlow"] {
            let alt = PathBuf::from(&base).join(sub).join("models");
            for name in [
                "SmolLM2-1.7B-Instruct-Q4_K_M.gguf",
                "smollm2-1.7b-instruct-q4_k_m.gguf",
                "SmolLM2-1.7B-Instruct.gguf",
                "qwen2.5-1.5b-instruct-q4_k_m.gguf",
                "qwen3-4b-instruct-2507-q4_k_m.gguf",
            ] {
                let p = alt.join(name);
                if p.exists() {
                    return p;
                }
            }
        }
    }
    // Dynamic fallback: scan directory for ANY .gguf file
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && p.extension().map_or(false, |ext| ext.eq_ignore_ascii_case("gguf")) {
                eprintln!("[sonor:llm] auto-discovered custom GGUF model: {}", p.display());
                return p;
            }
        }
    }
    dir.join("SmolLM2-1.7B-Instruct-Q4_K_M.gguf")
}

#[cfg(not(target_os = "windows"))]
/// Spawn the worker if both the binary and the model are present.
pub fn spawn_default() -> Option<LocalWorker> {
    let bin = worker_bin_path()?;
    let model = model_path();
    if !model.exists() {
        eprintln!("[voiceflow] local model not found at {}", model.display());
        return None;
    }
    match LocalWorker::spawn(&bin, &model) {
        Ok(w) => {
            eprintln!("[voiceflow] local LLM worker started ({})", bin.display());
            Some(w)
        }
        Err(e) => {
            eprintln!("[voiceflow] local LLM worker failed to start: {e}");
            None
        }
    }
}
