//! Peel Listen 1 offline transcription, using its 71 MB model.

use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    sync::Mutex,
};

use anyhow::{anyhow, ensure, Context, Result};
use sherpa_onnx::{
    OfflineModelConfig, OfflineRecognizer, OfflineRecognizerConfig, OfflineTransducerModelConfig,
};
use sonor_core::{AsrEngine, AudioClip};
use windows::{
    core::PCWSTR,
    Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW},
};

const RATE: usize = 16_000;
const MIN_PIECE: usize = 15 * RATE;
const MAX_PIECE: usize = 25 * RATE;
const QUIET_WINDOW: usize = RATE / 5;

pub struct PeelEngine {
    recognizer: Mutex<OfflineRecognizer>,
}

impl PeelEngine {
    /// Load the 71 MB model from a Peel Listen 1 distribution directory.
    pub fn load(root: &Path) -> Result<Self> {
        let model = root.join("71mb");
        let tokens = model_file(&model.join("tokens.txt"))?;
        let token_table = std::fs::read_to_string(&tokens).context("could not read Peel tokens")?;
        validate_tokens(&token_table)?;
        let config = OfflineRecognizerConfig {
            model_config: OfflineModelConfig {
                transducer: OfflineTransducerModelConfig {
                    encoder: Some(model_file(&model.join("encoder.int8.onnx"))?),
                    decoder: Some(model_file(&model.join("decoder.int8.onnx"))?),
                    joiner: Some(model_file(&model.join("joiner.int8.onnx"))?),
                    ..Default::default()
                },
                tokens: Some(tokens),
                bpe_vocab: Some(model_file(&root.join("bpe.vocab"))?),
                model_type: Some("transducer".into()),
                modeling_unit: Some("bpe".into()),
                provider: Some("cpu".into()),
                num_threads: 2,
                ..Default::default()
            },
            decoding_method: Some("modified_beam_search".into()),
            max_active_paths: 4,
            ..Default::default()
        };
        check_runtime()?;
        let recognizer = OfflineRecognizer::create(&config)
            .context("sherpa-onnx could not load Peel Listen 1")?;
        Ok(Self {
            recognizer: Mutex::new(recognizer),
        })
    }
}

impl AsrEngine for PeelEngine {
    fn name(&self) -> &str {
        "Peel Listen 1"
    }

    fn transcribe(&self, clip: &AudioClip) -> Result<String> {
        if clip.pcm16k.is_empty() || clip.pcm16k.iter().all(|&sample| sample == 0.0) {
            return Ok(String::new());
        }
        let recognizer = self
            .recognizer
            .lock()
            .map_err(|_| anyhow!("Peel recognizer unavailable"))?;
        let mut result = String::new();
        let mut padding = Vec::new();
        for piece in pieces(&clip.pcm16k) {
            let samples = if piece.len() < RATE {
                padding.clear();
                padding.extend_from_slice(piece);
                padding.resize(RATE, 0.0);
                &padding
            } else {
                piece
            };
            let stream = recognizer.create_stream();
            stream.accept_waveform(RATE as i32, samples);
            recognizer.decode(&stream);
            let decoded = stream
                .get_result()
                .context("Peel recognition returned no result")?;
            let text = tidy(&decoded.text);
            if !text.is_empty() {
                if !result.is_empty() {
                    result.push(' ');
                }
                result.push_str(&text);
            }
        }
        Ok(result)
    }
}

fn model_file(path: &Path) -> Result<String> {
    let metadata = std::fs::File::open(path)
        .with_context(|| format!("could not open Peel model file {}", path.display()))?
        .metadata()
        .with_context(|| format!("could not read Peel model file {}", path.display()))?;
    ensure!(
        metadata.is_file() && metadata.len() != 0,
        "invalid Peel model file {}",
        path.display()
    );
    let path = path
        .to_str()
        .context("Peel model path is not valid UTF-8")?;
    ensure!(
        !path.contains('\0'),
        "Peel model path contains a NUL character"
    );
    Ok(path.to_owned())
}

// Sherpa can terminate the process on malformed symbol-table lines. Reject
// these before handing the file to the native recognizer.
fn validate_tokens(table: &str) -> Result<()> {
    let mut symbols = std::collections::HashSet::new();
    let mut count = 0;
    for line in table.lines() {
        let mut fields = line.split_whitespace();
        let Some(token) = fields.next() else { continue };
        ensure!(
            fields.next().and_then(|id| id.parse::<usize>().ok()) == Some(count)
                && fields.next().is_none()
                && symbols.insert(token),
            "invalid Peel token table at token {count}"
        );
        count += 1;
    }
    ensure!(
        count > 1 && symbols.contains("<blk>"),
        "invalid Peel token table"
    );
    Ok(())
}

fn module_path(name: PCWSTR) -> Result<PathBuf> {
    let module = unsafe { GetModuleHandleW(name) }.context("Peel runtime DLL is not loaded")?;
    let mut buffer = vec![0; 32_768];
    let length = unsafe { GetModuleFileNameW(module, &mut buffer) } as usize;
    ensure!(
        length > 0 && length < buffer.len(),
        "could not get the Peel runtime DLL path"
    );
    PathBuf::from(OsString::from_wide(&buffer[..length]))
        .canonicalize()
        .context("could not resolve the Peel runtime DLL path")
}

fn check_runtime() -> Result<()> {
    use windows::core::w;
    let sherpa = module_path(w!("sherpa-onnx-c-api.dll"))?;
    let onnx = module_path(w!("onnxruntime.dll"))?;
    let exe = std::env::current_exe()?.canonicalize()?;
    ensure!(
        sherpa.parent() == exe.parent() && onnx.parent() == exe.parent(),
        "Peel needs its bundled DLLs beside the executable (loaded sherpa-onnx from {} and ONNX Runtime from {})",
        sherpa.display(), onnx.display(),
    );
    Ok(())
}

fn pieces(mut samples: &[f32]) -> impl Iterator<Item = &[f32]> {
    std::iter::from_fn(move || {
        if samples.is_empty() {
            return None;
        }
        let cut = if samples.len() > MAX_PIECE {
            // Match Peel's 200 ms mean-square windows at 100 ms intervals.
            // Choose the first minimum and cut at its center.
            let window = &samples[MIN_PIECE..MAX_PIECE];
            let mut best = (f32::INFINITY, 0);
            for offset in (0..window.len() - QUIET_WINDOW).step_by(QUIET_WINDOW / 2) {
                let energy = window[offset..offset + QUIET_WINDOW]
                    .iter()
                    .map(|s| s * s)
                    .sum();
                if energy < best.0 {
                    best = (energy, offset);
                }
            }
            MIN_PIECE + best.1 + QUIET_WINDOW / 2
        } else {
            samples.len()
        };
        let (piece, remainder) = samples.split_at(cut);
        samples = remainder;
        Some(piece)
    })
}

fn tidy(raw: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    let mut remaining = raw.trim_start();
    while !remaining.is_empty() {
        if let Some(marker) = remaining.strip_prefix('<').and_then(|rest| {
            let end = rest.find(|c: char| c == '>' || c == '<' || c.is_whitespace())?;
            (end > 0 && rest.as_bytes()[end] == b'>').then(|| &rest[..end])
        }) {
            if let Some(last) = words.last_mut() {
                match marker {
                    "cap" => {
                        if let Some(index) = last.find(|c: char| c.is_ascii_lowercase()) {
                            last[index..index + 1].make_ascii_uppercase();
                        }
                    }
                    "upp" => *last = last.to_uppercase(),
                    "." => last.push('.'),
                    "," => last.push(','),
                    "?" => last.push('?'),
                    _ => {}
                }
            }
            remaining = remaining[marker.len() + 2..].trim_start();
        } else {
            let first = remaining.chars().next().map_or(1, char::len_utf8);
            let end = remaining[first..]
                .find(|c: char| c == '<' || c.is_whitespace())
                .map_or(remaining.len(), |index| first + index);
            words.push(remaining[..end].to_owned());
            remaining = remaining[end..].trim_start();
        }
    }
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_adjacent_marks_and_discards_control_tokens() {
        assert_eq!(
            tidy("hey<cap> peel <cap><,> nasa<upp><.> <unk> really<?>"),
            "Hey Peel, NASA. really?"
        );
        assert_eq!(tidy("<cap> <upp> <,> <.> <?> <unk> <blk>"), "");
        assert_eq!(tidy("'hello<cap> fifty three"), "'Hello fifty three");
        assert_eq!(tidy("normal words"), "normal words");
    }

    #[test]
    fn split_uses_center_of_quiet_window_without_dropping_samples() {
        let mut samples = vec![1.0; 27 * RATE];
        samples[20 * RATE..20 * RATE + QUIET_WINDOW].fill(0.0);
        let chunks: Vec<_> = pieces(&samples).collect();
        assert_eq!(chunks[0].len(), 20 * RATE + QUIET_WINDOW / 2);
        assert_eq!(chunks.concat(), samples);
    }
}
