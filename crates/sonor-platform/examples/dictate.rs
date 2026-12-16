#[cfg(windows)]
fn main() -> anyhow::Result<()> {
    use std::{io, path::PathBuf, thread};

    use anyhow::Context;
    use sonor_core::EngineEvent;
    use sonor_platform::DictationEngine;

    let model = std::env::args_os().nth(1).map(PathBuf::from)
        .context("usage: cargo run -p sonor-platform --example dictate -- <whisper-model.bin>")?;
    let (engine, events) = DictationEngine::spawn(model, |text, _| text.trim().to_owned())?;
    let reporter = thread::spawn(move || {
        while let Ok(event) = events.recv() {
            match event {
                EngineEvent::BarState(state) => eprintln!("{state:?}"),
                EngineEvent::Completed { duration_secs, .. } => {
                    eprintln!("Completed {duration_secs:.1}s dictation");
                }
                EngineEvent::Failed { message } => eprintln!("{message}"),
                EngineEvent::Level(_) => {}
            }
        }
    });

    eprintln!("Focus a Notepad window. Hold F8 to dictate, then release it to paste.");
    eprintln!("Press Enter in this console to stop.");
    let input = io::stdin().read_line(&mut String::new());
    engine.shutdown();
    let _ = reporter.join();
    input?;
    Ok(())
}

#[cfg(not(windows))]
fn main() {
    eprintln!("The dictation example requires Windows.");
}
