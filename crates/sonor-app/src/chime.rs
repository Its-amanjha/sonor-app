//! Two soft notes that say "I am listening". Made here, so there is no sound file to ship.

use std::sync::OnceLock;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
use windows::core::PCWSTR;

const RATE: u32 = 44_100;
/// Pitch and length in seconds.
const NOTES: [(f32, f32); 2] = [(660.0, 0.05), (880.0, 0.07)];
/// Quiet, because the open microphone can hear it.
const LOUDNESS: f32 = 0.10;

/// Returns at once. A PC without speakers stays silent.
pub fn play() {
    // Windows reads this while it plays, so it stays in memory.
    static SOUND: OnceLock<Vec<u8>> = OnceLock::new();
    let sound = SOUND.get_or_init(wav);
    // SAFETY: with SND_MEMORY the first argument points to a whole WAV file, and `sound` is never freed.
    let _ = unsafe { PlaySoundW(PCWSTR(sound.as_ptr().cast()), HMODULE::default(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT) };
}

fn wav() -> Vec<u8> {
    let samples = NOTES.into_iter().flat_map(|(pitch, length)| {
        let count = (length * RATE as f32) as u32;
        (0..count).map(move |i| {
            // Starts and ends at zero, so there is no click.
            let shape = (std::f32::consts::PI * i as f32 / count as f32).sin();
            let wave = (std::f32::consts::TAU * pitch * i as f32 / RATE as f32).sin();
            (wave * shape * LOUDNESS * f32::from(i16::MAX)) as i16
        })
    });
    let data: Vec<u8> = samples.flat_map(i16::to_le_bytes).collect();
    let size = data.len() as u32;
    let mut file = Vec::with_capacity(44 + data.len());
    file.extend(b"RIFF");
    file.extend((36 + size).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16u32.to_le_bytes());
    // Plain samples, one channel.
    file.extend([1u16, 1].map(u16::to_le_bytes).concat());
    file.extend([RATE, RATE * 2].map(u32::to_le_bytes).concat());
    file.extend([2u16, 16].map(u16::to_le_bytes).concat());
    file.extend(b"data");
    file.extend(size.to_le_bytes());
    file.extend(data);
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sound_is_a_short_quiet_wav_file() {
        let file = wav();
        assert_eq!((&file[..4], &file[8..12], &file[36..40]), (&b"RIFF"[..], &b"WAVE"[..], &b"data"[..]));
        assert_eq!(u32::from_le_bytes(file[4..8].try_into().unwrap()) as usize, file.len() - 8);
        assert_eq!(u32::from_le_bytes(file[40..44].try_into().unwrap()) as usize, file.len() - 44);
        let samples: Vec<i16> = file[44..].chunks(2).map(|pair| i16::from_le_bytes([pair[0], pair[1]])).collect();
        assert!(samples.len() < RATE as usize / 5, "shorter than a fifth of a second");
        let loudest = samples.iter().map(|sample| sample.unsigned_abs()).max().unwrap();
        assert!((2_500..3_400).contains(&loudest), "{loudest}");
        if let Some(path) = std::env::var_os("SONOR_CHIME_FILE") {
            std::fs::write(path, file).unwrap();
        }
    }
}
