# Peel Listen 1 on Windows

The default dictation constructor looks for a `peel-listen-1` directory beside
the configured Whisper model. Use
`DictationEngine::spawn_with_peel(peel_root, whisper_path, clean)` to pass
a different directory. `active_asr()` reports the selection after startup.
The Peel root contains `bpe.vocab` and a `71mb` directory with
`encoder.int8.onnx`, `decoder.int8.onnx`, `joiner.int8.onnx`, and `tokens.txt`.

## Ship the runtime

Place these two Windows x64 DLLs **beside the Sonor executable** before launching
it. Use the matching files from the official
[sherpa-onnx v2.0.4 shared Windows release](https://github.com/k2-fsa/sherpa-onnx/releases/download/v2.0.4/sherpa-onnx-v2.0.4-win-x64-shared-MT-Release-lib.tar.bz2).

- `sherpa-onnx-c-api.dll`
- `onnxruntime.dll`

The CPU path uses the C API and has no dependency on the archive's C++ API
wrapper `sherpa-onnx-cxx-api.dll` or separate provider helper
`onnxruntime_providers_shared.dll`. The app loads the native DLLs at process
startup. Peel verifies their loaded paths before creating the recognizer, so a
System32 copy of ONNX Runtime cannot be used for dictation.

Cargo stages the upstream DLLs in the profile directory and its `examples`
directory. Cargo test executables run from `deps`. For Windows model tests,
build the tests once and copy the two DLLs from the chosen profile directory to
its `deps` directory. This places the approved runtime ahead of any System32 copy.
Set `SONOR_TEST_PEEL_MODEL` and `SONOR_TEST_WHISPER_MODEL` to enable the ignored
model tests. The ignored release benchmark also uses FFmpeg to decode the corpus
before timing, and writes the reference and result TSV for scoring.
