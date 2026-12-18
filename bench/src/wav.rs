//! Audio readers for the benchmark: 16 kHz mono WAV (no external crates) and
//! FLAC (through `claxon`).
//!
//! The WAV side accepts the formats the private recordings use (16 kHz mono
//! 16-bit PCM) and 32-bit float PCM from audio editors. The FLAC side reads
//! the LibriSpeech test-clean clips. Anything else is rejected with a message
//! that says what to export.

use std::fs;
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};

/// Read a clip from disk: `.wav` or `.flac`, 16 kHz mono, as f32 samples.
pub fn read_audio_mono_16k(path: &Path) -> Result<Vec<f32>> {
    let bytes = fs::read(path).with_context(|| format!("read audio {}", path.display()))?;
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "wav" => read_wav_mono_16k(&bytes),
        "flac" => read_flac_mono_16k(&bytes),
        other => bail!("unsupported audio type .{other} (use .wav or .flac)"),
    }
}

/// Decode a FLAC file and return mono f32 samples at 16 kHz.
pub fn read_flac_mono_16k(bytes: &[u8]) -> Result<Vec<f32>> {
    let mut reader = claxon::FlacReader::new(bytes).map_err(|e| anyhow!("flac: {e}"))?;
    let info = reader.streaminfo();

    if info.sample_rate != 16_000 {
        bail!(
            "flac is {} Hz; the benchmark needs 16000 Hz (16 kHz mono)",
            info.sample_rate
        );
    }
    if info.bits_per_sample == 0 || info.bits_per_sample > 24 {
        bail!("unsupported flac bit depth {}", info.bits_per_sample);
    }
    let channels = info.channels.max(1) as usize;
    let scale = (1u32 << (info.bits_per_sample - 1)) as f32;

    let mut out = Vec::new();
    for (index, sample) in reader.samples().enumerate() {
        let value = sample.map_err(|e| anyhow!("flac decode: {e}"))?;
        // Interleaved channels: keep the first one.
        if index % channels == 0 {
            out.push(value as f32 / scale);
        }
    }

    Ok(out)
}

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

    /// CRC-8 as used by FLAC (x^8 + x^2 + x + 1).
    fn crc8(bytes: &[u8]) -> u8 {
        let mut crc = 0u8;
        for &b in bytes {
            crc ^= b;
            for _ in 0..8 {
                crc = if crc & 0x80 != 0 {
                    (crc << 1) ^ 0x07
                } else {
                    crc << 1
                };
            }
        }
        crc
    }

    /// CRC-16 as used by FLAC (x^16 + x^15 + x^2 + 1).
    fn crc16(bytes: &[u8]) -> u16 {
        let mut crc = 0u16;
        for &b in bytes {
            crc ^= (b as u16) << 8;
            for _ in 0..8 {
                crc = if crc & 0x8000 != 0 {
                    (crc << 1) ^ 0x8005
                } else {
                    crc << 1
                };
            }
        }
        crc
    }

    /// Build a tiny valid FLAC file by hand: one mono frame of a constant
    /// 16-bit sample. This lets the FLAC reader be tested without downloading
    /// anything.
    fn build_constant_flac(sample_rate_code: u8, bits: u32, blocksize: u16, value: i16) -> Vec<u8> {
        let sample_rate = match sample_rate_code {
            4 => 8_000,
            5 => 16_000,
            9 => 44_100,
            _ => 16_000,
        };
        let mut out = Vec::new();
        out.extend_from_slice(b"fLaC");

        // STREAMINFO metadata block (type 0), last block, 34 bytes.
        out.push(0x80);
        out.extend_from_slice(&[0, 0, 34]);
        let mut si = Vec::new();
        si.extend_from_slice(&blocksize.to_be_bytes()); // min block size
        si.extend_from_slice(&blocksize.to_be_bytes()); // max block size
        si.extend_from_slice(&[0, 0, 0]); // min frame size (unknown)
        si.extend_from_slice(&[0, 0, 0]); // max frame size (unknown)
        let packed: u64 = ((sample_rate as u64) << 44)
            | (((1u64) - 1) << 41) // channels - 1
            | (((bits as u64) - 1) << 36)
            | (blocksize as u64);
        si.extend_from_slice(&packed.to_be_bytes());
        si.extend_from_slice(&[0u8; 16]); // MD5 (not checked here)
        assert_eq!(si.len(), 34);
        out.extend_from_slice(&si);

        // Frame header.
        let mut header = Vec::new();
        header.push(0xFF);
        header.push(0xF8); // sync, fixed block size
        header.push((6 << 4) | sample_rate_code); // 8-bit block size, rate code
        let sample_size_code: u8 = match bits {
            8 => 1,
            12 => 2,
            16 => 4,
            20 => 5,
            24 => 6,
            _ => 4,
        };
        header.push(sample_size_code << 1); // mono, no reserved bits
        header.push(0x00); // frame number 0
        header.push((blocksize - 1) as u8);
        let hcrc = crc8(&header);
        header.push(hcrc);

        let mut frame = header.clone();
        // Constant subframe: 1 padding bit, 6-bit type 000000, 1 wasted bit = 0,
        // then the 16-bit value.
        frame.push(0x00);
        frame.extend_from_slice(&value.to_be_bytes());

        let fcrc = crc16(&frame);
        frame.extend_from_slice(&fcrc.to_be_bytes());
        out.extend_from_slice(&frame);

        out
    }

    #[test]
    fn reads_a_flac_file_without_downloading_one() {
        let bytes = build_constant_flac(5, 16, 16, 4096);
        let pcm = super::read_flac_mono_16k(&bytes).expect("valid flac");
        assert_eq!(pcm.len(), 16);
        for sample in &pcm {
            assert!((sample - 0.125).abs() < 1e-4, "sample: {sample}");
        }
    }

    #[test]
    fn flac_rejects_wrong_sample_rate() {
        let bytes = build_constant_flac(9, 16, 16, 4096);
        let err = super::read_flac_mono_16k(&bytes).unwrap_err().to_string();
        assert!(err.contains("16000"), "message: {err}");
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
