//! Minimal 16 kHz mono WAV reader for the benchmark. No external crates.
//!
//! Accepts the formats the private recordings use (16 kHz mono 16-bit PCM) and
//! 32-bit float PCM from audio editors. Anything else is rejected with a
//! message that says what to export.

use anyhow::{anyhow, bail, Result};

/// Read a WAV file and return samples as mono f32 at 16 kHz.
pub fn read_wav_mono_16k(bytes: &[u8]) -> Result<Vec<f32>> {
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        bail!("not a RIFF/WAVE file");
    }

    let mut pos = 12usize;
    let mut fmt: Option<WavFmt> = None;
    let mut data: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([bytes[pos + 4], bytes[pos + 5], bytes[pos + 6], bytes[pos + 7]])
            as usize;
        let body_start = pos + 8;
        let body_end = body_start
            .checked_add(size)
            .ok_or_else(|| anyhow!("wav chunk size overflow"))?;
        if body_end > bytes.len() {
            bail!("truncated wav chunk");
        }
        let body = &bytes[body_start..body_end];

        if id == b"fmt " {
            if body.len() < 16 {
                bail!("wav fmt chunk too short");
            }
            let format = u16::from_le_bytes([body[0], body[1]]);
            let channels = u16::from_le_bytes([body[2], body[3]]);
            let sample_rate = u32::from_le_bytes([body[4], body[5], body[6], body[7]]);
            let bits = u16::from_le_bytes([body[14], body[15]]);
            fmt = Some(WavFmt {
                format,
                channels,
                sample_rate,
                bits,
            });
        } else if id == b"data" {
            data = Some(body);
        }

        pos = body_end + (size % 2); // chunks are word aligned
    }

    let fmt = fmt.ok_or_else(|| anyhow!("wav has no fmt chunk"))?;
    let data = data.ok_or_else(|| anyhow!("wav has no data chunk"))?;

    if fmt.sample_rate != 16_000 {
        bail!(
            "wav is {} Hz; export it at 16000 Hz (16 kHz mono)",
            fmt.sample_rate
        );
    }
    if fmt.channels == 0 {
        bail!("wav reports zero channels");
    }

    let channels = fmt.channels as usize;
    let frame_bytes = match (fmt.format, fmt.bits) {
        (1, 16) => channels * 2,
        (3, 32) => channels * 4,
        (f, b) => bail!(
            "unsupported wav format {f} with {b} bits per sample (use 16-bit PCM or 32-bit float)"
        ),
    };

    if data.len() % frame_bytes != 0 {
        bail!("wav data is not a whole number of frames");
    }

    let frames = data.len() / frame_bytes;
    let mut out = Vec::with_capacity(frames);

    for frame in 0..frames {
        let base = frame * frame_bytes;
        let sample = match (fmt.format, fmt.bits) {
            (1, 16) => {
                (i16::from_le_bytes([data[base], data[base + 1]]) as f32) / 32_768.0
            }
            (3, 32) => f32::from_le_bytes([
                data[base],
                data[base + 1],
                data[base + 2],
                data[base + 3],
            ]),
            _ => unreachable!(),
        };
        // Channel 0 only: the benchmark clips are mono; a stereo file's left
        // channel is enough for a speech score, and saving one channel keeps
        // memory low.
        out.push(sample);
    }

    Ok(out)
}

struct WavFmt {
    format: u16,
    channels: u16,
    sample_rate: u32,
    bits: u16,
}

#[cfg(test)]
mod tests {
    use super::read_wav_mono_16k;

    fn build_wav(sample_rate: u32, channels: u16, samples: &[i16]) -> Vec<u8> {
        let data_len = (samples.len() * 2) as u32;
        let mut out = Vec::new();
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&(sample_rate * channels as u32 * 2).to_le_bytes());
        out.extend_from_slice(&(channels * 2).to_le_bytes());
        out.extend_from_slice(&16u16.to_le_bytes());
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for s in samples {
            out.extend_from_slice(&s.to_le_bytes());
        }
        out
    }

    #[test]
    fn reads_pcm16_mono_16k() {
        let bytes = build_wav(16_000, 1, &[0, 16_384, -16_384, 32_767]);
        let pcm = read_wav_mono_16k(&bytes).expect("valid wav");
        assert_eq!(pcm.len(), 4);
        assert!((pcm[0] - 0.0).abs() < 1e-6);
        assert!((pcm[1] - 0.5).abs() < 1e-4);
        assert!((pcm[2] + 0.5).abs() < 1e-4);
    }

    #[test]
    fn rejects_wrong_sample_rate() {
        let bytes = build_wav(44_100, 1, &[0, 0]);
        let err = read_wav_mono_16k(&bytes).unwrap_err().to_string();
        assert!(err.contains("16000"), "message: {err}");
    }

    #[test]
    fn rejects_non_wav() {
        let err = read_wav_mono_16k(b"not a wav file at all").unwrap_err().to_string();
        assert!(err.contains("RIFF/WAVE"), "message: {err}");
    }

    #[test]
    fn stereo_takes_first_channel() {
        // frames: (100, -100), (200, -200)
        let bytes = build_wav(16_000, 2, &[100, -100, 200, -200]);
        let pcm = read_wav_mono_16k(&bytes).expect("valid wav");
        assert_eq!(pcm.len(), 2);
        assert!(pcm[0] > 0.0);
        assert!(pcm[1] > 0.0);
    }
}
