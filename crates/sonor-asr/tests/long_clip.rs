#![cfg(windows)]

use std::{num::NonZeroUsize, path::PathBuf, process::Command};

use sonor_asr::{PeelEngine, WhisperEngine};
use sonor_core::{AsrEngine, AudioClip};

fn long_clip() -> AudioClip {
    // Produce original speech in memory so the test needs neither a microphone nor a recording.
    let speech = r#"
        Add-Type -AssemblyName System.Speech
        $speaker = [System.Speech.Synthesis.SpeechSynthesizer]::new()
        $stream = [System.IO.MemoryStream]::new()
        $format = [System.Speech.AudioFormat.SpeechAudioFormatInfo]::new(
            16000, [System.Speech.AudioFormat.AudioBitsPerSample]::Sixteen,
            [System.Speech.AudioFormat.AudioChannel]::Mono)
        $speaker.SetOutputToAudioStream($stream, $format)
        $speaker.Rate = -1
        $speaker.Speak('A silver compass points to the old lighthouse. ' +
            ('The harbor is quiet this morning. Small boats are waiting by the wooden pier. ' * 5) +
            'Three yellow balloons floated over the garden. ' +
            ('The harbor is quiet this morning. Small boats are waiting by the wooden pier. ' * 5) +
            'At the end, a purple telescope was hidden beneath the stairs.')
        $binary = [Console]::OpenStandardOutput()
        $samples = $stream.ToArray()
        $binary.Write($samples, 0, $samples.Length)
    "#;
    let output = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", speech])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        output.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let pcm16k: Vec<_> = output
        .stdout
        .chunks_exact(2)
        .map(|bytes| f32::from(i16::from_le_bytes([bytes[0], bytes[1]])) / 32768.0)
        .collect();
    let duration_secs = pcm16k.len() as f32 / 16_000.0;
    assert!(
        duration_secs > 30.0,
        "fixture is only {duration_secs:.1} seconds"
    );

    AudioClip {
        pcm16k,
        duration_secs,
        peak_rms: 0.0,
    }
}

#[test]
#[ignore = "requires SONOR_TEST_WHISPER_MODEL and the Windows English speech synthesizer"]
fn transcribes_spoken_markers_across_thirty_seconds() {
    let model = PathBuf::from(std::env::var_os("SONOR_TEST_WHISPER_MODEL").unwrap());
    let clip = long_clip();
    let duration_secs = clip.duration_secs;
    let engine = WhisperEngine::load_with_threads(&model, NonZeroUsize::new(4).unwrap()).unwrap();
    let transcript = AsrEngine::transcribe(&engine, &clip)
        .unwrap()
        .to_lowercase();
    let start = transcript.find("silver compass");
    let middle = transcript.find("yellow balloons");
    let end = transcript.find("purple telescope");
    assert!(
        matches!((start, middle, end), (Some(a), Some(b), Some(c)) if a < b && b < c),
        "missing or out-of-order markers in {duration_secs:.1}s fixture: {transcript}"
    );
    for phrase in ["is quiet this morning", "small boats are waiting"] {
        assert_eq!(
            transcript.matches(phrase).count(),
            10,
            "{phrase} in {transcript}"
        );
    }
    println!("Verified {duration_secs:.1}s of synthesized speech across Whisper windows");
}

#[test]
#[ignore = "requires SONOR_TEST_PEEL_MODEL and the Windows English speech synthesizer"]
fn peel_preserves_phrases_across_the_85_second_clip() {
    let root = PathBuf::from(std::env::var_os("SONOR_TEST_PEEL_MODEL").unwrap());
    let engine = PeelEngine::load(&root).unwrap();
    let clip = long_clip();
    let transcript = engine.transcribe(&clip).unwrap().to_lowercase();
    let start = transcript.find("silver compass");
    let middle = transcript.find("yellow balloons");
    let end = transcript.find("purple telescope");
    assert!(
        matches!((start, middle, end), (Some(a), Some(b), Some(c)) if a < b && b < c),
        "missing or out-of-order markers in {:.1}s clip: {transcript}",
        clip.duration_secs
    );
    for phrase in ["is quiet this morning", "small boats are waiting"] {
        assert_eq!(
            transcript.matches(phrase).count(),
            10,
            "{phrase} in {transcript}"
        );
    }
    println!(
        "Peel preserved the markers and repetitions in {:.1}s of speech",
        clip.duration_secs
    );
}
