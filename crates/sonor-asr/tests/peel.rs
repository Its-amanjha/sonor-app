#![cfg(windows)]

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

use anyhow::{ensure, Context, Result};
use sonor_asr::PeelEngine;
use sonor_core::{AsrEngine, AudioClip};

fn clip(samples: Vec<f32>) -> AudioClip {
    AudioClip {
        duration_secs: samples.len() as f32 / 16_000.0,
        pcm16k: samples,
        peak_rms: 0.0,
    }
}

fn peel() -> Result<PeelEngine> {
    let root = std::env::var_os("SONOR_TEST_PEEL_MODEL").context("set SONOR_TEST_PEEL_MODEL")?;
    PeelEngine::load(Path::new(&root))
}

#[test]
#[ignore = "requires SONOR_TEST_PEEL_MODEL and Windows English speech synthesis"]
fn peel_handles_subsecond_speech_and_silence() -> Result<()> {
    let engine = peel()?;
    assert!(engine.transcribe(&clip(vec![0.0; 8_000]))?.is_empty());
    assert!(engine.transcribe(&clip(vec![0.0; 32_000]))?.is_empty());
    assert!(engine.transcribe(&clip(vec![1e-7; 16_000]))?.is_empty());

    let speech = r#"
        Add-Type -AssemblyName System.Speech
        $speaker = [System.Speech.Synthesis.SpeechSynthesizer]::new()
        $stream = [System.IO.MemoryStream]::new()
        $format = [System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(
            16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,
            [System.Speech.AudioFormat.AudioChannel]::Mono)
        $speaker.SetOutputToAudioStream($stream, $format)
        $speaker.Speak('Hello.')
        $samples = $stream.ToArray()
        [Console]::OpenStandardOutput().Write($samples, 0, $samples.Length)
    "#;
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", speech])
        .output()?;
    ensure!(
        output.status.success() && output.stderr.is_empty(),
        "speech synthesis failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let pcm: Vec<_> = output
        .stdout
        .chunks_exact(2)
        .map(|bytes| f32::from(i16::from_le_bytes([bytes[0], bytes[1]])) / 32768.0)
        .collect();
    let first = pcm
        .iter()
        .position(|x| x.abs() > 0.001)
        .context("empty synthesis")?;
    let last = pcm
        .iter()
        .rposition(|x| x.abs() > 0.001)
        .context("empty synthesis")?;
    let spoken = &pcm[first.saturating_sub(320)..(last + 321).min(pcm.len())];
    ensure!(
        spoken.len() < 16_000,
        "short fixture is {} samples",
        spoken.len()
    );
    let text = engine.transcribe(&clip(spoken.to_vec()))?;
    assert!(text.to_lowercase().contains("hello"), "{text}");
    Ok(())
}

#[test]
#[ignore = "release benchmark, requires SONOR_TEST_PEEL_MODEL and ffmpeg"]
fn peel_librispeech_50_release() -> Result<()> {
    ensure!(!cfg!(debug_assertions), "use a release test binary");
    let data = std::env::var_os("SONOR_PEEL_BENCH_MANIFEST")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"F:\Sonar app\bench-data\librispeech\clips-50.tsv"));
    let output_path = std::env::var_os("SONOR_PEEL_BENCH_OUTPUT")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"F:\Sonar app\bench-data\results\peel-rust.tsv"));
    let root = data.parent().context("manifest needs a parent directory")?;
    let manifest = std::fs::read_to_string(&data)?;
    let mut clips = Vec::new();
    for line in manifest.lines().filter(|line| !line.trim().is_empty()) {
        let mut fields = line.splitn(3, '\t');
        let id = fields.next().context("missing clip id")?;
        let path = root.join(fields.next().context("missing clip filename")?);
        let reference = fields.next().context("missing reference")?;
        let decoded = Command::new("ffmpeg")
            .args(["-v", "error", "-i"])
            .arg(path)
            .args(["-f", "f32le", "-ac", "1", "-ar", "16000", "pipe:1"])
            .output()?;
        ensure!(
            decoded.status.success(),
            "ffmpeg failed for {id}: {}",
            String::from_utf8_lossy(&decoded.stderr)
        );
        let pcm = decoded
            .stdout
            .chunks_exact(4)
            .map(|x| f32::from_le_bytes([x[0], x[1], x[2], x[3]]))
            .collect();
        clips.push((id, reference, clip(pcm)));
    }
    ensure!(clips.len() == 50, "expected 50 benchmark clips");
    let engine = peel()?;
    engine.transcribe(&clips[0].2)?;
    let mut rows = String::new();
    let mut timings = Vec::new();
    for (id, reference, clip) in &clips {
        let start = Instant::now();
        let result = engine.transcribe(clip)?;
        timings.push((start.elapsed(), *id));
        rows.push_str(&format!("{id}\t{reference}\t{result}\n"));
    }
    timings.sort_unstable();
    let median = (timings[24].0.as_secs_f64() + timings[25].0.as_secs_f64()) / 2.0;
    let (slowest, id) = timings[49];
    std::fs::write(output_path, rows)?;
    println!(
        "Peel 71 MB, 2 threads, 50 clips: median {median:.3}s, slowest {:.3}s ({id})",
        slowest.as_secs_f64()
    );
    Ok(())
}
