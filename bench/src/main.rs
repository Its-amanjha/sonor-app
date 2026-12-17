//! Sonor benchmark entry point.
//!
//! The `quick` and `full` benchmark modes described in `plans/06-pi-inf.md`
//! are not implemented yet. The scoring code (text normalization and word
//! error rate) lives in the library crate `sonor_bench` so it can be tested
//! on its own; this binary is the shell the benchmark modes will hang off.
//!
//! NOT COMPILED yet (round 1: no Rust toolchain installed).

fn main() {
    println!("sonor-bench");
    println!("  `quick` and `full` modes are not implemented yet.");
    println!("  Scoring code today: normalize, word_error_rate, corpus_word_error_rate.");
    println!("  Run `cargo test -p sonor-bench` to check it.");
}
