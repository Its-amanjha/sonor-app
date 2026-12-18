//! `bench quick`: speech time and accuracy for one Whisper model.
//!
//! Loads the model through `sonor-asr` (the app's own `WhisperEngine`, so the
//! benchmark runs the same greedy `best_of = 1` settings that ship), feeds it
//! 16 kHz mono WAV clips, times each transcription, scores the transcript with
//! the shared WER rules, prints a table and writes JSON to
//! `bench/results/<date>-<commit>.json`.
//!
//! Transcripts are never printed or saved: the tool reports scores only.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail, Context, Result};
use serde_json::json;
use sonor_asr::WhisperEngine;

use crate::wav::read_audio_mono_16k;
use crate::wer::{word_error_rate_alternatives, WerCounts};

pub struct QuickArgs {
    pub model: PathBuf,
    pub clips: Option<PathBuf>,
    pub limit: Option<usize>,
    pub results_dir: PathBuf,
}

/// `kind` values used by the private dictation TSV (`dictation-sentences.tsv`).
const KINDS: [&str; 6] = ["plain", "name", "number", "code", "long", "whisper"];

struct Clip {
    id: String,
    audio: PathBuf,
    reference: Option<String>,
}

struct Row {
    id: String,
    audio_secs: f64,
    secs: f64,
    reference_words: Option<usize>,
    errors: Option<usize>,
    wer: Option<f64>,
}

/// The `bench/` folder this binary was built from.
pub fn bench_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// Default model: `F:\Sonar app\models\ggml-base.en.bin`, or `$SONOR_MODEL`.
pub fn default_model() -> PathBuf {
    if let Ok(value) = std::env::var("SONOR_MODEL") {
        if !value.trim().is_empty() {
            return PathBuf::from(value);
        }
    }
    bench_dir()
        .join("..")
        .join("..")
        .join("..")
        .join("models")
        .join("ggml-base.en.bin")
}

/// Default results folder: `bench/results`.
pub fn default_results_dir() -> PathBuf {
    bench_dir().join("results")
}

/// Public manifest if it has been downloaded, else the private sentence list.
pub fn default_manifest() -> Option<PathBuf> {
    let public = bench_dir()
        .join("data")
        .join("librispeech")
        .join("test-clean-50.tsv");
    if public.is_file() {
        return Some(public);
    }
    let private = bench_dir().join("private").join("sentences.tsv");
    if private.is_file() {
        return Some(private);
    }
    None
}

fn load_manifest(path: &Path) -> Result<Vec<Clip>> {
    let text =
        fs::read_to_string(path).with_context(|| format!("read manifest {}", path.display()))?;
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut clips = Vec::new();

    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut cols = line.split('\t');
        let id = cols.next().unwrap_or("").trim().to_string();
        let col1 = cols.next().unwrap_or("").trim();
        let col2 = cols.next().map(str::trim);
        if id.is_empty() || col1.is_empty() {
            continue;
        }

        let (audio, reference) = if KINDS.contains(&col1) {
            // Private dictation row: id, kind, sentence -> bench/private/<id>.wav
            (dir.join(format!("{id}.wav")), col2.map(str::to_string))
        } else {
            // Public LibriSpeech row: id, relative path, transcript
            let p = PathBuf::from(col1);
            let audio = if p.is_absolute() { p } else { dir.join(p) };
            (audio, col2.map(str::to_string))
        };

        clips.push(Clip {
            id,
            audio,
            reference: reference.filter(|r| !r.is_empty()),
        });
    }

    Ok(clips)
}

/// True when this binary was built with optimisations (`--release`).
fn is_release_build() -> bool {
    !cfg!(debug_assertions)
}

pub fn run_quick(args: &QuickArgs) -> Result<()> {
    // Timings from a debug build are meaningless (whisper.cpp runs
    // unoptimised), so quick mode refuses to run or save results from one.
    if !is_release_build() {
        bail!(
            "bench quick refuses to run in a debug build (timings would be meaningless and must not be saved). Build with: cargo build -p sonor-bench --release"
        );
    }

    if !args.model.is_file() {
        bail!(
            "model file not found: {} (pass --model <path>)",
            args.model.display()
        );
    }

    let manifest = match &args.clips {
        Some(path) => path.clone(),
        None => default_manifest().ok_or_else(|| {
            anyhow!(
                "no clip manifest found. Run bench/scripts/download_librispeech.sh, \
                 or record the private set (bench/scripts/prepare_private.sh)"
            )
        })?,
    };

    let mut clips = load_manifest(&manifest)?;
    if let Some(limit) = args.limit {
        clips.truncate(limit);
    }

    // Load every clip up front so a bad file fails before the model is loaded.
    let mut ready: Vec<(Clip, Vec<f32>)> = Vec::new();
    let mut skipped: Vec<String> = Vec::new();
    for clip in clips {
        if !clip.audio.is_file() {
            skipped.push(format!("{}: audio not found", clip.id));
            continue;
        }
        match read_audio_mono_16k(&clip.audio) {
            Ok(pcm) if !pcm.is_empty() => ready.push((clip, pcm)),
            Ok(_) => skipped.push(format!("{}: empty audio", clip.id)),
            Err(e) => skipped.push(format!("{}: {e}", clip.id)),
        }
    }

    if ready.is_empty() {
        bail!(
            "no usable clips in {} ({} skipped{})",
            manifest.display(),
            skipped.len(),
            skipped
                .first()
                .map(|s| format!("; first: {s}"))
                .unwrap_or_default()
        );
    }

    let model_bytes = fs::metadata(&args.model)?.len();
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(0);

    // whisper.cpp logs every token to stdout by default; send its logs to the
    // logging hooks (nowhere, since no log backend is enabled) so the table is
    // readable. Safe to call more than once.
    whisper_rs::install_logging_hooks();

    let load_started = Instant::now();
    let engine = WhisperEngine::load(&args.model)
        .with_context(|| format!("load model {}", args.model.display()))?;
    let model_load_secs = load_started.elapsed().as_secs_f64();

    // Cold start: the first transcribe on this model is reported separately
    // and left out of the timed runs.
    let (first_clip, first_pcm) = &ready[0];
    let cold_started = Instant::now();
    let first_text = engine.transcribe(first_pcm)?;
    let cold_start_secs = cold_started.elapsed().as_secs_f64();
    let _ = first_text;

    // Timed runs.
    let mut rows: Vec<Row> = Vec::new();
    let mut scored_clips = 0usize;
    let mut total_reference_words = 0usize;
    let mut total_counts = WerCounts::default();

    for (clip, pcm) in &ready {
        let started = Instant::now();
        let transcript = engine.transcribe(pcm)?;
        let text = transcript.text;
        let secs = started.elapsed().as_secs_f64();
        let audio_secs = pcm.len() as f64 / 16_000.0;

        let (reference_words, errors, wer) = match &clip.reference {
            Some(reference) => {
                let score = word_error_rate_alternatives(reference, &text);
                scored_clips += 1;
                total_reference_words += score.reference_words;
                total_counts.substitutions += score.counts.substitutions;
                total_counts.deletions += score.counts.deletions;
                total_counts.insertions += score.counts.insertions;
                (
                    Some(score.reference_words),
                    Some(score.counts.errors()),
                    Some(score.wer),
                )
            }
            None => (None, None, None),
        };

        rows.push(Row {
            id: clip.id.clone(),
            audio_secs,
            secs,
            reference_words,
            errors,
            wer,
        });
    }

    // Corpus WER: sum errors and reference words over the scored clips, using
    // each clip's best accepted spelling.
    let corpus_wer = if total_reference_words > 0 {
        Some(total_counts.errors() as f64 / total_reference_words as f64)
    } else {
        None
    };

    let mut times: Vec<f64> = rows.iter().map(|r| r.secs).collect();
    times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median_secs = median(&times);
    let p95_secs = nearest_rank(&times, 0.95);
    let slowest_5pct_mean_secs = slowest_mean(&times, 0.05);
    let total_audio_secs: f64 = rows.iter().map(|r| r.audio_secs).sum();
    let total_secs: f64 = rows.iter().map(|r| r.secs).sum();

    // --- table ---------------------------------------------------------
    println!(
        "model: {} ({} bytes)  threads: {}  clips: {}",
        args.model
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "?".to_string()),
        model_bytes,
        threads,
        rows.len()
    );
    println!(
        "model load: {:.3}s  cold start (not counted): {:.3}s  first clip: {}",
        model_load_secs, cold_start_secs, first_clip.id
    );
    println!();
    println!(
        "{:<16} {:>9} {:>9} {:>7} {:>9} {:>7}",
        "clip", "audio_s", "secs", "rtf", "errors", "wer"
    );
    for row in &rows {
        let rtf = if row.secs > 0.0 {
            row.audio_secs / row.secs
        } else {
            0.0
        };
        let errors = row
            .errors
            .map(|e| e.to_string())
            .unwrap_or_else(|| "-".to_string());
        let wer = row
            .wer
            .map(|w| format!("{:.1}%", w * 100.0))
            .unwrap_or_else(|| "-".to_string());
        println!(
            "{:<16} {:>9.2} {:>9.3} {:>7.1} {:>9} {:>7}",
            row.id, row.audio_secs, row.secs, rtf, errors, wer
        );
    }
    println!();
    println!(
        "transcribe secs: median {:.3}  p95 {:.3}  slowest-5%-mean {:.3}  total {:.3}",
        median_secs, p95_secs, slowest_5pct_mean_secs, total_secs
    );
    println!(
        "audio secs: {:.2}  real-time factor (total audio / total transcribe): {:.1}x",
        total_audio_secs,
        if total_secs > 0.0 {
            total_audio_secs / total_secs
        } else {
            0.0
        }
    );
    if corpus_wer.is_some() {
        println!(
            "accuracy: {} clips, {} reference words, {} errors, corpus WER {:.2}%",
            scored_clips,
            total_reference_words,
            total_counts.errors(),
            corpus_wer.unwrap_or(0.0) * 100.0
        );
    } else {
        println!("accuracy: no reference text for these clips, WER not scored");
    }
    if !skipped.is_empty() {
        println!();
        println!("skipped {} clip(s):", skipped.len());
        for line in skipped.iter().take(10) {
            println!("  {line}");
        }
        if skipped.len() > 10 {
            println!("  ... and {} more", skipped.len() - 10);
        }
    }

    // --- JSON ----------------------------------------------------------
    fs::create_dir_all(&args.results_dir)
        .with_context(|| format!("create {}", args.results_dir.display()))?;
    let (date_stamp, iso) = clock();
    let commit = git_commit_short();
    let path = args.results_dir.join(format!("{date_stamp}-{commit}.json"));

    let json_rows: Vec<_> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.id,
                "audio_secs": round3(r.audio_secs),
                "secs": round4(r.secs),
                "rtf": if r.secs > 0.0 { round2(r.audio_secs / r.secs) } else { 0.0 },
                "reference_words": r.reference_words,
                "errors": r.errors,
                "wer": r.wer,
            })
        })
        .collect();

    let document = json!({
        "mode": "quick",
        "date": iso,
        "commit": commit,
        "model": {
            "file": args.model.file_name().map(|n| n.to_string_lossy().to_string()),
            "bytes": model_bytes,
        },
        "threads": threads,
        "power": { "plugged_in": "unknown", "power_mode": "unknown" },
        "manifest": manifest.display().to_string(),
        "cold_start": { "clip": first_clip.id, "secs": round4(cold_start_secs) },
        "model_load_secs": round4(model_load_secs),
        "summary": {
            "clips": rows.len(),
            "total_audio_secs": round3(total_audio_secs),
            "total_secs": round4(total_secs),
            "median_secs": round4(median_secs),
            "p95_secs": round4(p95_secs),
            "slowest_5pct_mean_secs": round4(slowest_5pct_mean_secs),
            "corpus_wer": corpus_wer,
            "corpus_reference_words": total_reference_words,
            "corpus_errors": total_counts.errors(),
        },
        "clips": json_rows,
    });

    fs::write(&path, serde_json::to_string_pretty(&document)? + "\n")
        .with_context(|| format!("write {}", path.display()))?;
    println!();
    println!("results: {}", path.display());

    Ok(())
}

fn median(sorted: &[f64]) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let n = sorted.len();
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    }
}

/// Nearest-rank percentile on an ascending slice.
fn nearest_rank(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = ((p * sorted.len() as f64).ceil() as usize).clamp(1, sorted.len());
    sorted[rank - 1]
}

/// Mean of the slowest `fraction` of runs (at least one run).
fn slowest_mean(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let count = ((sorted.len() as f64 * fraction).ceil() as usize).clamp(1, sorted.len());
    let slice = &sorted[sorted.len() - count..];
    slice.iter().sum::<f64>() / slice.len() as f64
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}
fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}
fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

fn git_commit_short() -> String {
    std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(bench_dir())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

/// (YYYYMMDD, ISO-8601 UTC timestamp) from the system clock.
fn clock() -> (String, String) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let days = secs.div_euclid(86_400);
    let tod = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let (hh, mm, ss) = (tod / 3600, (tod % 3600) / 60, tod % 60);
    (
        format!("{y:04}{m:02}{d:02}"),
        format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z"),
    )
}

/// Days since 1970-01-01 to (year, month, day). Howard Hinnant's algorithm.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::{civil_from_days, median, nearest_rank, slowest_mean};

    // Release builds are allowed, so this check exists only in debug builds.
    #[cfg(debug_assertions)]
    #[test]
    fn debug_builds_are_refused_before_touching_the_model() {
        // `cargo test` builds in debug, so quick mode must refuse here without
        // needing a model file.
        let args = super::QuickArgs {
            model: std::path::PathBuf::from("does-not-exist.bin"),
            clips: None,
            limit: None,
            results_dir: std::path::PathBuf::from("unused-results"),
        };
        let err = super::run_quick(&args).unwrap_err().to_string();
        assert!(err.contains("debug build"), "message: {err}");
        assert!(err.contains("--release"), "message: {err}");
        assert!(!args.results_dir.exists(), "no results folder may be created");
    }

    #[test]
    fn statistics_are_right_on_a_small_set() {
        let mut values = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
        values.sort_by(|a, b| a.partial_cmp(b).unwrap());
        assert!((median(&values) - 5.5).abs() < 1e-9);
        assert!((nearest_rank(&values, 0.95) - 10.0).abs() < 1e-9);
        assert!((slowest_mean(&values, 0.05) - 10.0).abs() < 1e-9);
    }

    #[test]
    fn single_value_is_handled() {
        let values = [0.25];
        assert!((median(&values) - 0.25).abs() < 1e-9);
        assert!((nearest_rank(&values, 0.95) - 0.25).abs() < 1e-9);
        assert!((slowest_mean(&values, 0.05) - 0.25).abs() < 1e-9);
    }

    #[test]
    fn civil_dates_are_right() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(19_000), (2022, 1, 8));
        // 2024-02-29 (leap day)
        assert_eq!(civil_from_days(19_782), (2024, 2, 29));
    }
}
