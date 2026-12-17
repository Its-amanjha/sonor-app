//! Sonor benchmark entry point.
//!
//! Modes:
//!   bench quick [--model PATH] [--clips MANIFEST] [--limit N] [--results-dir DIR]
//!       speech time and accuracy for one Whisper model on the WAV clips in a
//!       manifest (LibriSpeech public manifest or the private sentence list)
//!   bench full
//!       not implemented yet

use std::path::PathBuf;

use anyhow::{bail, Result};

use sonor_bench::quick::{self, QuickArgs};

fn main() {
    if let Err(err) = run() {
        eprintln!("bench: {err:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();

    match args.first().map(String::as_str) {
        Some("quick") => {
            let parsed = parse_quick_args(&args[1..])?;
            quick::run_quick(&parsed)
        }
        Some("full") => {
            bail!("`bench full` is not implemented yet (see plans/06-pi-inf.md)")
        }
        Some("-h") | Some("--help") | None => {
            print_usage();
            Ok(())
        }
        Some(other) => bail!("unknown mode `{other}` (try `bench quick` or `bench full`)"),
    }
}

fn parse_quick_args(args: &[String]) -> Result<QuickArgs> {
    let mut parsed = QuickArgs {
        model: quick::default_model(),
        clips: None,
        limit: None,
        results_dir: quick::default_results_dir(),
    };

    let mut i = 0;
    while i < args.len() {
        let flag = args[i].as_str();
        let value = args.get(i + 1).map(|s| s.as_str());
        match flag {
            "--model" => {
                let v = value.ok_or_else(|| anyhow::anyhow!("--model needs a path"))?;
                parsed.model = PathBuf::from(v);
                i += 2;
            }
            "--clips" => {
                let v = value.ok_or_else(|| anyhow::anyhow!("--clips needs a manifest path"))?;
                parsed.clips = Some(PathBuf::from(v));
                i += 2;
            }
            "--limit" => {
                let v = value.ok_or_else(|| anyhow::anyhow!("--limit needs a number"))?;
                parsed.limit = Some(v.parse::<usize>().map_err(|_| {
                    anyhow::anyhow!("--limit needs a number, got `{v}`")
                })?);
                i += 2;
            }
            "--results-dir" => {
                let v = value.ok_or_else(|| anyhow::anyhow!("--results-dir needs a path"))?;
                parsed.results_dir = PathBuf::from(v);
                i += 2;
            }
            other => bail!("unknown option `{other}` for `bench quick`"),
        }
    }

    Ok(parsed)
}

fn print_usage() {
    println!("sonor-bench");
    println!();
    println!("usage:");
    println!("  bench quick [--model PATH] [--clips MANIFEST] [--limit N] [--results-dir DIR]");
    println!("      speech time and accuracy for one Whisper model (default model:");
    println!("      {})", quick::default_model().display());
    println!();
    println!("  bench full");
    println!("      not implemented yet");
    println!();
    println!("The clip manifest is a TSV with: id, kind or relative audio path, reference text.");
    println!("Public LibriSpeech manifest: bench/data/librispeech/test-clean-50.tsv");
    println!("Private sentence list:      bench/private/sentences.tsv (wavs next to it)");
}
