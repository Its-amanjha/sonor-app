//! Stdio client for the separate llama.cpp process.

use std::{
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::Duration,
};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use sonor_cleanup::{CleanupProvider, RuleBasedProvider};
use sonor_core::LlmCleaner;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

pub struct LocalLlmCleaner {
    command: Command,
    timeout: Duration,
    worker: Option<Worker>,
}

impl LocalLlmCleaner {
    /// Start the worker lazily. The request timeout includes model loading and
    /// both pipe operations. The next request replaces a failed worker.
    pub fn new(worker_bin: &Path, model: &Path, timeout: Duration) -> Self {
        let mut command = Command::new(worker_bin);
        command.arg(model);
        Self::from_command(command, timeout)
    }

    fn from_command(command: Command, timeout: Duration) -> Self {
        Self {
            command,
            timeout,
            worker: None,
        }
    }

    /// Clean up dictation without requiring callers to handle worker failures.
    pub fn transform_or_rules(&mut self, system_prompt: &str, text: &str) -> String {
        match self.transform(system_prompt, text) {
            Ok(cleaned) if !cleaned.trim().is_empty() => cleaned,
            _ => RuleBasedProvider::new()
                .cleanup(text)
                .unwrap_or_else(|_| text.to_owned()),
        }
    }
}

impl LlmCleaner for LocalLlmCleaner {
    fn transform(&mut self, system_prompt: &str, text: &str) -> Result<String> {
        let mut request = serde_json::to_vec(&Request {
            system: system_prompt,
            user: text,
            max_tokens: cleanup_token_budget(text)?,
        })?;
        request.push(b'\n');
        if self.worker.is_none() {
            self.worker = Some(Worker::spawn(&mut self.command)?);
        }
        let worker = self
            .worker
            .as_mut()
            .context("local LLM worker unavailable")?;
        let reply = match worker.request(request, self.timeout) {
            Ok(reply) => reply,
            Err(error) => {
                drop(self.worker.take());
                return Err(error);
            }
        };
        if let Some(error) = reply.error {
            bail!("local LLM worker rejected request: {error}");
        }
        Ok(reply.text)
    }
}

#[derive(Serialize)]
struct Request<'a> {
    system: &'a str,
    user: &'a str,
    max_tokens: i32,
}

// Allow for punctuation, long words, and text that uses more UTF-8 bytes per word.
// The worker checks the actual tokenized prompt against its context.
fn cleanup_token_budget(text: &str) -> Result<i32> {
    let words = text.split_whitespace().count();
    let estimate = words.saturating_mul(2).max(text.len().div_ceil(3));
    i32::try_from(estimate.saturating_add(32)).context("dictation exceeds cleanup token budget")
}

#[derive(Deserialize)]
struct Response {
    text: String,
    error: Option<String>,
}

struct Worker {
    child: Child,
    requests: Option<Sender<Vec<u8>>>,
    replies: Receiver<Result<Response>>,
    io: Option<JoinHandle<()>>,
}

impl Worker {
    fn spawn(command: &mut Command) -> Result<Self> {
        let child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .context("could not start local LLM worker")?;
        let (requests, request_rx) = mpsc::channel::<Vec<u8>>();
        let (reply_tx, replies) = mpsc::channel();
        let mut worker = Self {
            child,
            requests: Some(requests),
            replies,
            io: None,
        };

        let mut stdin = worker
            .child
            .stdin
            .take()
            .context("no local LLM worker stdin")?;
        let mut stdout = BufReader::new(
            worker
                .child
                .stdout
                .take()
                .context("no local LLM worker stdout")?,
        );
        worker.io = Some(
            thread::Builder::new()
                .name("sonor-llm-pipes".into())
                .spawn(move || {
                    let mut line = String::new();
                    while let Ok(request) = request_rx.recv() {
                        line.clear();
                        let reply = (|| {
                            stdin
                                .write_all(&request)
                                .context("could not write to local LLM worker")?;
                            stdin.flush().context("could not flush local LLM request")?;
                            if stdout
                                .read_line(&mut line)
                                .context("could not read local LLM reply")?
                                == 0
                            {
                                bail!("local LLM worker exited");
                            }
                            serde_json::from_str(&line)
                                .map_err(|_| anyhow!("invalid local LLM worker reply"))
                        })();
                        let failed = reply.is_err();
                        if reply_tx.send(reply).is_err() || failed {
                            break;
                        }
                    }
                })?,
        );
        Ok(worker)
    }

    fn request(&mut self, request: Vec<u8>, timeout: Duration) -> Result<Response> {
        self.requests
            .as_ref()
            .context("local LLM worker stopped")?
            .send(request)
            .map_err(|_| anyhow!("local LLM worker exited"))?;
        match self.replies.recv_timeout(timeout) {
            Ok(reply) => reply,
            Err(RecvTimeoutError::Timeout) => Err(anyhow!("local LLM worker timed out")),
            Err(RecvTimeoutError::Disconnected) => Err(anyhow!("local LLM worker exited")),
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Terminating the child closes both pipe endpoints and interrupts IO
        // even if it is stuck writing a request before the worker reads it.
        let _ = self.child.kill();
        let _ = self.child.wait();
        drop(self.requests.take());
        if let Some(io) = self.io.take() {
            let _ = io.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cleaner() -> LocalLlmCleaner {
        let mut command = Command::new("powershell.exe");
        command.args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            r#"
            while ($null -ne ($line = [Console]::ReadLine())) {
                $request = ConvertFrom-Json $line
                if ($request.system -eq 'stall') { Start-Sleep -Seconds 30 }
                if ($request.system -eq 'reject') {
                    [Console]::WriteLine('{"text":"","error":"prompt too long"}')
                } else {
                    [Console]::WriteLine('{"text":"ready"}')
                }
            }
        "#,
        ]);
        LocalLlmCleaner::from_command(command, Duration::from_secs(5))
    }

    #[test]
    fn cleanup_budget_grows_with_dictation_length_and_accounts_for_unbroken_text() {
        let short = cleanup_token_budget("Some dictated words").unwrap();
        let long = cleanup_token_budget(&"word ".repeat(441)).unwrap();
        assert!(short < 400);
        assert!(long > 800);
        assert!(cleanup_token_budget(&"漢".repeat(441)).unwrap() > 441);
    }

    #[test]
    fn timeout_reaps_worker_falls_back_to_rules_and_restarts() {
        let mut cleaner = cleaner();
        assert_eq!(cleaner.transform("", "first").unwrap(), "ready");
        cleaner.timeout = Duration::from_millis(150);
        let raw = "um, please send the notes";
        let fallback = RuleBasedProvider::new().cleanup(raw).unwrap();
        let start = std::time::Instant::now();
        assert_eq!(cleaner.transform_or_rules("stall", raw), fallback);
        assert!(start.elapsed() >= cleaner.timeout);
        assert!(start.elapsed() < Duration::from_secs(5));
        assert!(cleaner.worker.is_none());
        cleaner.timeout = Duration::from_secs(5);
        assert_eq!(cleaner.transform("", "after timeout").unwrap(), "ready");
    }

    #[test]
    fn killed_worker_fails_request_and_next_request_restarts_it() {
        let mut cleaner = cleaner();
        assert_eq!(cleaner.transform("", "first").unwrap(), "ready");
        let child = &mut cleaner.worker.as_mut().unwrap().child;
        child.kill().unwrap();
        child.wait().unwrap();

        assert!(cleaner.transform("", "after kill").is_err());
        assert!(cleaner.worker.is_none());
        assert_eq!(cleaner.transform("", "with fresh worker").unwrap(), "ready");
    }

    #[test]
    fn request_error_leaves_worker_running() {
        let mut cleaner = cleaner();
        assert_eq!(cleaner.transform("", "first").unwrap(), "ready");
        let id = cleaner.worker.as_ref().unwrap().child.id();
        let error = cleaner.transform("reject", "too long").unwrap_err();
        assert!(error.to_string().contains("prompt too long"));
        assert_eq!(cleaner.transform("", "after rejection").unwrap(), "ready");
        assert_eq!(cleaner.worker.as_ref().unwrap().child.id(), id);
    }
}
