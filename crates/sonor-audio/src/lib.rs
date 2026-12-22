//! Microphone capture and resampling for Sonor.

use std::collections::VecDeque;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig};

pub const WAVE_BARS: usize = 6;
const EMIT_INTERVAL: Duration = Duration::from_millis(33);
const LEVEL_GAIN: f32 = 14.0;

#[derive(Clone, Debug)]
pub struct CaptureResult {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

impl CaptureResult {
    pub fn duration_secs(&self) -> f32 {
        if self.sample_rate == 0 {
            return 0.0;
        }
        self.samples.len() as f32 / self.sample_rate as f32
    }

    /// Peak RMS of 20 ms windows in the original audio, before meter gain.
    pub fn peak_rms(&self) -> f32 {
        let window = (self.sample_rate as usize / 50).max(1);
        self.samples
            .chunks(window)
            .map(|samples| {
                rms(
                    samples.iter().map(|sample| sample * sample).sum(),
                    samples.len(),
                )
            })
            .fold(0.0, f32::max)
            .clamp(0.0, 1.0)
    }
}

fn rms(squares: f32, frames: usize) -> f32 {
    (squares / frames.max(1) as f32).sqrt()
}

/// Audio retained up to the end of the stream, including on a device error.
pub struct CaptureCompletion {
    pub audio: CaptureResult,
    pub error: Option<anyhow::Error>,
}

/// A running capture. Drop or stop it to release the microphone.
pub struct CaptureHandle {
    stop_tx: Sender<Result<()>>,
    join: Option<JoinHandle<Result<CaptureCompletion>>>,
}

impl CaptureHandle {
    pub fn stop(self) -> Option<CaptureResult> {
        self.finish().ok().map(|completed| completed.audio)
    }

    pub fn is_finished(&self) -> bool {
        self.join.as_ref().is_none_or(JoinHandle::is_finished)
    }

    pub fn finish(mut self) -> Result<CaptureCompletion> {
        let _ = self.stop_tx.send(Ok(()));
        self.join
            .take()
            .context("microphone capture already stopped")?
            .join()
            .map_err(|_| anyhow!("microphone thread stopped unexpectedly"))?
    }
}

impl Drop for CaptureHandle {
    fn drop(&mut self) {
        if let Some(join) = self.join.take() {
            let _ = self.stop_tx.send(Ok(()));
            let _ = join.join();
        }
    }
}

/// The names of the connected microphones.
pub fn microphones() -> Result<Vec<String>> {
    let devices = cpal::default_host()
        .input_devices()
        .context("could not list the microphones")?;
    let mut names: Vec<String> = Vec::new();
    for name in devices.filter_map(|device| device.name().ok()) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    Ok(names)
}

/// The microphone called `name`, or the Windows default when it is not connected.
fn find_device(name: Option<&str>) -> Result<Device> {
    let host = cpal::default_host();
    let named = name.and_then(|name| {
        let mut devices = host.input_devices().ok()?;
        devices.find(|device| device.name().is_ok_and(|found| found == name))
    });
    named
        .or_else(|| host.default_input_device())
        .context("no default input device")
}

/// Open the chosen or default input stream and report throttled rolling RMS levels.
pub fn start<F>(microphone: Option<String>, on_bars: F) -> Result<CaptureHandle>
where
    F: Fn(&[f32]) + Send + 'static,
{
    let (stop_tx, stop_rx) = channel();
    let (ready_tx, ready_rx) = channel();
    let error_tx = stop_tx.clone();
    let join = thread::Builder::new()
        .name("sonor-microphone".into())
        .spawn(move || {
            let samples = Arc::new(Mutex::new(Vec::new()));
            let started = open_stream(microphone.as_deref(), Arc::clone(&samples), error_tx, on_bars);
            let (stream, sample_rate) = match started {
                Ok(started) => started,
                Err(error) => {
                    let _ = ready_tx.send(Err(error));
                    return Err(anyhow!("could not open microphone"));
                }
            };
            if ready_tx.send(Ok(())).is_err() {
                return Err(anyhow!("capture owner exited during microphone startup"));
            }

            let status = stop_rx
                .recv()
                .context("microphone control channel closed")
                .and_then(|status| status);
            drop(stream);
            let error = status
                .err()
                .or_else(|| stop_rx.try_iter().find_map(Result::err));
            finish_capture(&samples, sample_rate, error)
        })?;

    match ready_rx.recv() {
        Ok(Ok(())) => Ok(CaptureHandle {
            stop_tx,
            join: Some(join),
        }),
        result => {
            let _ = join.join();
            result.context("capture thread exited before starting")??;
            Err(anyhow!("capture thread did not start"))
        }
    }
}

fn finish_capture(
    buffer: &Mutex<Vec<f32>>,
    sample_rate: u32,
    error: Option<anyhow::Error>,
) -> Result<CaptureCompletion> {
    let samples = std::mem::take(
        &mut *buffer
            .lock()
            .map_err(|_| anyhow!("microphone sample buffer unavailable"))?,
    );
    Ok(CaptureCompletion {
        audio: CaptureResult {
            samples,
            sample_rate,
        },
        error,
    })
}

fn open_stream<F>(
    microphone: Option<&str>,
    samples: Arc<Mutex<Vec<f32>>>,
    error_tx: Sender<Result<()>>,
    on_bars: F,
) -> Result<(Stream, u32)>
where
    F: Fn(&[f32]) + Send + 'static,
{
    let device = find_device(microphone)?;
    let supported = device
        .default_input_config()
        .context("no default input config")?;
    let config = supported.config();

    macro_rules! build {
        ($sample:ty) => {
            build_stream::<$sample, _>(&device, &config, samples, error_tx, on_bars)
        };
    }
    let stream = match supported.sample_format() {
        SampleFormat::I8 => build!(i8),
        SampleFormat::I16 => build!(i16),
        SampleFormat::I32 => build!(i32),
        SampleFormat::I64 => build!(i64),
        SampleFormat::U8 => build!(u8),
        SampleFormat::U16 => build!(u16),
        SampleFormat::U32 => build!(u32),
        SampleFormat::U64 => build!(u64),
        SampleFormat::F32 => build!(f32),
        SampleFormat::F64 => build!(f64),
        other => return Err(anyhow!("unsupported sample format {other:?}")),
    }
    .context("could not build microphone stream")?;
    stream.play().context("could not start microphone stream")?;
    Ok((stream, config.sample_rate.0))
}

fn build_stream<T, F>(
    device: &Device,
    config: &StreamConfig,
    samples: Arc<Mutex<Vec<f32>>>,
    error_tx: Sender<Result<()>>,
    on_bars: F,
) -> Result<Stream, cpal::BuildStreamError>
where
    T: SizedSample + Sample,
    f32: FromSample<T>,
    F: Fn(&[f32]) + Send + 'static,
{
    let channels = usize::from(config.channels).max(1);
    let mut ring = VecDeque::from([0.0; WAVE_BARS]);
    let mut last_emit = Instant::now();
    let buffer_error = error_tx.clone();
    device.build_input_stream(
        config,
        move |data: &[T], _| {
            let Ok(mut buffer) = samples.lock() else {
                let _ = buffer_error.send(Err(anyhow!("microphone sample buffer unavailable")));
                return;
            };
            let first = buffer.len();
            downmix(data, channels, &mut buffer);
            if last_emit.elapsed() >= EMIT_INTERVAL {
                last_emit = Instant::now();
                let frames = &buffer[first..];
                let level = rms(
                    frames.iter().map(|sample| sample * sample).sum(),
                    frames.len(),
                );
                drop(buffer);
                ring.pop_front();
                ring.push_back((level * LEVEL_GAIN).clamp(0.0, 1.0));
                on_bars(ring.make_contiguous());
            }
        },
        move |error| {
            let _ = error_tx.send(Err(anyhow!("microphone stream failed: {error}")));
        },
        None,
    )
}

fn downmix<T: Sample>(data: &[T], channels: usize, output: &mut Vec<f32>)
where
    f32: FromSample<T>,
{
    output.extend(data.chunks_exact(channels).map(|frame| {
        frame
            .iter()
            .map(|&sample| sample.to_sample::<f32>())
            .sum::<f32>()
            / channels as f32
    }));
}

/// Resample mono input to 16 kHz, low-pass filtering before downsampling.
pub fn resample_to_16k(input: &[f32], src_rate: u32) -> Vec<f32> {
    const DST: u32 = 16_000;
    if src_rate == DST || src_rate == 0 || input.is_empty() {
        return input.to_vec();
    }

    let taps = (src_rate > DST).then(|| low_pass(src_rate));
    let sample_at = |center: usize| {
        if let Some(taps) = &taps {
            let radius = taps.len() / 2;
            taps.iter()
                .enumerate()
                .map(|(i, &tap)| {
                    let index = (center + i).saturating_sub(radius).min(input.len() - 1);
                    input[index] * tap
                })
                .sum()
        } else {
            input[center.min(input.len() - 1)]
        }
    };
    let output_len =
        (input.len() as u64 * u64::from(DST) + u64::from(src_rate) / 2) / u64::from(src_rate);
    (0..output_len)
        .map(|i| {
            let numerator = i * u64::from(src_rate);
            let index = (numerator / u64::from(DST)) as usize;
            let a = sample_at(index);
            let remainder = numerator % u64::from(DST);
            if remainder == 0 {
                return a;
            }
            let fraction = remainder as f32 / DST as f32;
            a + (sample_at(index + 1) - a) * fraction
        })
        .collect()
}

fn low_pass(sample_rate: u32) -> Vec<f32> {
    // A Blackman-windowed sinc with a transition band centered at 7.4 kHz.
    let radius = (sample_rate / 500) as i32;
    let cutoff = 7_400.0 / sample_rate as f64;
    let mut taps: Vec<_> = (-radius..=radius)
        .map(|n| {
            let phase = std::f64::consts::PI * f64::from(n);
            let sinc = if n == 0 {
                2.0 * cutoff
            } else {
                (2.0 * cutoff * phase).sin() / phase
            };
            let angle = phase / f64::from(radius);
            (sinc * (0.42 + 0.5 * angle.cos() + 0.08 * (2.0 * angle).cos())) as f32
        })
        .collect();
    let sum: f32 = taps.iter().sum();
    taps.iter_mut().for_each(|tap| *tap /= sum);
    taps
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Opens no stream, so nothing is recorded.
    #[test]
    #[ignore = "requires a microphone"]
    fn finds_a_microphone_by_name_and_replaces_a_missing_one() {
        let names = microphones().unwrap();
        println!("{names:?}");
        for name in &names {
            assert_eq!(find_device(Some(name)).unwrap().name().unwrap(), *name);
        }
        let default = find_device(None).unwrap().name().unwrap();
        assert_eq!(find_device(Some("unplugged")).unwrap().name().unwrap(), default);
    }

    #[test]
    fn stream_failure_retains_already_recorded_samples() {
        let buffer = Mutex::new(vec![0.2, -0.3, 0.4]);
        let result = finish_capture(&buffer, 48_000, Some(anyhow!("device disconnected"))).unwrap();
        assert_eq!(result.audio.samples, [0.2, -0.3, 0.4]);
        assert_eq!(result.audio.sample_rate, 48_000);
        assert_eq!(result.error.unwrap().to_string(), "device disconnected");
    }

    #[test]
    fn rejects_10khz_alias_when_downsampling_48khz() {
        let input: Vec<_> = (0..48_000)
            .map(|i| (std::f32::consts::TAU * 10_000.0 * i as f32 / 48_000.0).sin())
            .collect();
        let output = resample_to_16k(&input, 48_000);
        let interior = &output[100..output.len() - 100];
        let rms = (interior.iter().map(|x| x * x).sum::<f32>() / interior.len() as f32).sqrt();
        assert!(rms < 0.02, "aliased tone RMS = {rms}");
    }

    #[test]
    fn preserves_a_voice_band_tone_when_downsampling() {
        let input: Vec<_> = (0..48_000)
            .map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / 48_000.0).sin())
            .collect();
        let output = resample_to_16k(&input, 48_000);
        let interior = &output[100..output.len() - 100];
        let level = rms(
            interior.iter().map(|sample| sample * sample).sum(),
            interior.len(),
        );
        assert!((level - std::f32::consts::FRAC_1_SQRT_2).abs() < 0.01);
    }

    #[test]
    fn downmixes_unsigned_and_float_samples_to_normalized_mono() {
        let mut output = Vec::new();
        downmix(&[0u16, 32768, 32768, 32768], 2, &mut output);
        downmix(&[-0.5f64, 1.0], 2, &mut output);
        assert_eq!(output, [-0.5, 0.0, 0.25]);
    }

    #[test]
    fn peak_rms_measures_the_loudest_window_without_meter_gain() {
        let audio = CaptureResult {
            samples: [vec![0.1; 320], vec![0.5; 320], vec![0.0; 160]].concat(),
            sample_rate: 16_000,
        };
        assert!((audio.peak_rms() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn resample_48k_to_16k_thirds_the_length() {
        let input = vec![0.0f32; 48_000];
        let out = resample_to_16k(&input, 48_000);
        assert!((out.len() as i64 - 16_000).abs() <= 1);
    }

    #[test]
    fn resample_noop_at_16k() {
        let input = vec![0.1f32, 0.2, 0.3];
        assert_eq!(resample_to_16k(&input, 16_000), input);
    }
}
