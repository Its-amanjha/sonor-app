//! Memory and load time of Peel: cargo run --release --example memory -- <peel folder> <clip.wav>
use sonor_asr::PeelEngine;
use sonor_core::{AsrEngine, AudioClip};
use std::time::{Duration, Instant};

#[repr(C)]
#[derive(Default)]
struct Counters { size: u32, faults: u32, sizes: [usize; 8], private: usize }
#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> isize;
    fn K32GetProcessMemoryInfo(process: isize, counters: *mut Counters, size: u32) -> i32;
}
fn show(label: &str) {
    let mut c = Counters::default();
    let size = std::mem::size_of::<Counters>() as u32;
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, size) };
    println!("{label:<18} private {:>4} MB, working {:>4} MB", c.private >> 20, c.sizes[1] >> 20);
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let wav = std::fs::read(&args[2])?;
    let pcm16k: Vec<f32> = wav[44..].chunks_exact(2).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0).collect();
    let clip = AudioClip { duration_secs: pcm16k.len() as f32 / 16000.0, pcm16k, peak_rms: 0.1 };
    show("start");
    for round in 1..=4 {
        let at = Instant::now();
        let engine = PeelEngine::load(args[1].as_ref())?;
        let load = at.elapsed();
        show("loaded");
        let at = Instant::now();
        let text = engine.transcribe(&clip)?;
        println!("round {round}: load {} ms, {:.1} s of speech in {} ms, {} words", load.as_millis(), clip.duration_secs, at.elapsed().as_millis(), text.split_whitespace().count());
        show("after speech");
        drop(engine);
        std::thread::sleep(Duration::from_secs(1));
        show("unloaded");
    }
    Ok(())
}
