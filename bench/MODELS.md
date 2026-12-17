# English speech models: Rust libraries, Windows, size, license

Research for `plans/06-pi-inf.md` section 4. Nothing here has been built or
downloaded yet (round 1: no Rust, CMake or C++ tools on the PC). Every
"Windows" entry is what the upstream project documents; each one has to be
confirmed with a real build before the model comparison starts, as the plan
requires.

The test PC is an Intel i5-1145G7 (4 cores, 8 threads), 16 GB RAM, Intel Iris
Xe graphics, Windows 11. Only CPU inference matters; published GPU speeds are
ignored.

## Summary

| Model | Rust library | Windows | Download size | License (library / model) | Source |
|---|---|---|---|---|---|
| Whisper `base.en` | `whisper-rs` 0.16.0 (binds `whisper.cpp`) | Supported; needs CMake + a C++ toolchain (MSVC + Clang, or MSYS2 gcc) | 148 MB (142 MiB) `ggml-base.en.bin` | Unlicense (crate) / MIT (whisper.cpp and OpenAI weights) | https://huggingface.co/ggerganov/whisper.cpp/tree/main · https://crates.io/crates/whisper-rs |
| Whisper `small.en` | same `whisper-rs` 0.16.0 | same | 488 MB (466 MiB) `ggml-small.en.bin` | Unlicense / MIT | https://huggingface.co/ggerganov/whisper.cpp/tree/main · https://crates.io/crates/whisper-rs |
| Parakeet TDT 0.6B v2 int8 — **approved for `bench/` only** | `parakeet-rs` 0.5.0, ONNX Runtime via `ort` 2.0 (optionally pure-Rust `burn`) | Windows x64 builds; an early MSVC runtime mismatch (`esaxx-rs` `/MT` vs `ort` `/MD`, issue #46) was fixed in PR #48 and confirmed by the reporter; `ort` fetches prebuilt ONNX Runtime by default | 661 MB int8: `encoder-model.int8.onnx` 652,184,014 B + `decoder_joint-model.int8.onnx` 8,998,286 B + `vocab.txt` 9,384 B + `config.json` | MIT OR Apache-2.0 (crate) / CC-BY-4.0 (model, attribution required) | https://huggingface.co/istupakov/parakeet-tdt-0.6b-v2-onnx · https://github.com/altunenes/parakeet-rs |
| Moonshine (current English version) — **not approved now** | `moonshine-rs` 0.2.9 (binds the `libmoonshine` C API; ONNX Runtime inside) | Windows x86_64: prebuilt `moonshine.lib` + `onnxruntime.dll` next to the exe (build time download, no C++ tools), or fully static built from source with CMake ≥ 3.22 + a C++20 compiler | Batch English: `tiny-en` ≈ 71 MB, `base-en` ≈ 238 MB. Current streaming English models (`tiny`/`base`/`small`/`medium-streaming`) have no size published in the sources checked → read from the model manifest at download time | MIT (crate and all English models incl. streaming; only the legacy non-streaming non-English models are under a non-commercial community license) | https://github.com/moonshine-ai/moonshine · https://github.com/ghchinoy/moonshine-rs |
| Nemotron Speech Streaming EN 0.6B (int4) — **approved** | `parakeet-rs` 0.5.0 `Nemotron` streaming API (also `jisuno-asr`); ONNX Runtime, cache-aware FastConformer-RNNT | Same ONNX Runtime path as parakeet-rs on Windows x64; an int4 CPU ONNX recipe exists in `microsoft/olive-recipes` and a weight-only int4 build exists at `lokkju/nemotron-speech-streaming-en-0.6b-int4` | ≈ 0.4–0.6 GB expected for 0.6 B params at int4; exact bytes not published in the sources checked → read after download | NVIDIA Open Model License (HF model card; commercial use allowed). The NIM card for the same model says OpenMDW 1.1 — keep the card PDF with the model files | https://huggingface.co/nvidia/nemotron-speech-streaming-en-0.6b · https://github.com/microsoft/olive-recipes/tree/main/nvidia-nemotron-speech-streaming-en-0.6b |

## Notes per model

### Whisper `base.en` and `small.en`
- Same library and same ggml file format, so one code path covers both; only
  the file path changes.
- `whisper-rs` is already the family the app uses today (`crates/sonor-asr`),
  so these two are the baseline and the cheapest to compare.
- Run Whisper with the app's real settings, not the crate example's: greedy
  sampling with `best_of = 1`, the same thread count and the same flags as
  `crates/sonor-asr` (`WhisperEngine`). Beam size 5 makes Whisper slower and
  would not match what ships, so the benchmark calls `WhisperEngine` directly
  through `sonor-asr` instead of building its own `FullParams`.
- Pinned file identity (OpenAI/ggerganov Hugging Face repo, MIT):
  - `ggml-base.en.bin`, 147,964,211 B (142 MiB), SHA-1
    `137c40403d78fd54d454da0f9bd998f78703390c`, SHA-256
    `a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002`.
  - `ggml-small.en.bin`, 487,614,201 B (466 MiB), SHA-1
    `db8a495a91d927739e50b3fc1cc4c6b8f6c2d022`.
  - Record both values in the model download step so a swapped file cannot
    silently change the result table.
- GPU flags (`cuda`, `vulkan`, `intel-sycl`) are optional features; the CPU
  build uses none (and may use `openmp`).

### Parakeet TDT 0.6B v2 int8
- The int8 encoder is ~652 MB and fits in RAM comfortably next to the app; the
  ONNX Runtime side is the only binary the app must ship besides models.
- The 2026-12 ONNX update notes a fix for an int8 accuracy regression on CPUs
  without VNNI. The Core i5-1145G7 (Tiger Lake) **does** support AVX-512 VNNI,
  so that regression does not apply to this PC; still pin the export
  revision/date in the results JSON so a later re-export cannot silently
  change the numbers.
- Known int8 gotcha reported for other builds: per-tensor int8 quantization in
  the encoder can skip stretches of speech. If the LibriSpeech WER looks
  impossible, check the export before blaming the app.
- License: CC-BY-4.0 requires attribution (model card); the crate is
  MIT OR Apache-2.0.

### Moonshine — not adding `moonshine-rs` yet (decision r2)
- Decision: `moonshine-rs` is very new (0.2.x, single maintainer) and its
  build script downloads prebuilt binaries from GitHub Releases, which is not
  acceptable for the shipped app's build. It is not added as a dependency now.
  The model stays in the comparison list only as a reference row unless the
  user revisits this decision.
- The "current English version" today is the streaming family; the old
  non-streaming `tiny-en`/`base-en` pair is still what `moonshine-rs`'s batch
  API loads. Test the current English model (streaming `base` or `small`) and
  note which `ModelArch` was used.
- `moonshine-rs` is young (0.2.x, single maintainer, ~2 GitHub stars). Treat
  it as a research path only; if Moonshine wins, codex may need to consider
  the C API directly.
- Prebuilt Windows binary is dynamically linked to `onnxruntime.dll`; the
  installed-size benchmark must count that DLL.

### Nemotron Speech Streaming EN 0.6B
- Streaming-only design: the encoder is cache-aware and processes fixed
  chunks. For the app's "release key → text" measurement, the clip is fed in
  chunks and the final text is taken after the last chunk, which adds a fixed
  tail latency. Report that tail separately from model compute time.
- The paper the plan cites picked it for real-time English on CPU; the
  Microsoft Olive CPU int4 recipe reports > 2 RTFx on 4 cores of an Intel
  Core Ultra 7 165H, which is not this laptop, so it is only a reason to try.
- License: the NVIDIA model card says commercial use is allowed under the
  NVIDIA Open Model License, so it can be tested and shipped. (The NIM model
  card for the same model says OpenMDW 1.1; either way commercial use is
  allowed. Keep the model card PDF with the model files.)

## Decisions from round 2
- `parakeet-rs` is approved for `bench/` only (not for `crates/sonor-asr`).
- `moonshine-rs` is not added for now (too new, downloads prebuilt binaries).
- Nemotron Speech Streaming EN 0.6B can be tested: its model card allows
  commercial use under the NVIDIA Open Model License.
- Whisper is benchmarked through `sonor-asr` (`WhisperEngine`), i.e. greedy
  sampling with `best_of = 1`, not beam search.

## Order of checking once the tools are installed
1. Build a throwaway binary in `bench/` against each library in turn. Record
   the exact crate version, feature flags and whether it compiles on Windows
   x64 with MSVC. Any library that does not build is dropped from the table and
   reported.
2. Download one model per library into `F:\Sonar app\models\` (never into the
   repo), record its byte size, SHA and license file name.
3. Then, and only then, run the timed comparison with `BENCH-RUNNING` set, the
   laptop plugged in, the same power mode, and the first run discarded as the
   cold start.

## Not verified in round 1 (no tools, no downloads)
- No crate has been compiled; no model file has been downloaded.
- Sizes for the Moonshine streaming models and the Nemotron int4 build are
  estimates to be replaced with measured byte counts.
- Windows support claims are from upstream documentation and issue threads
  only.
