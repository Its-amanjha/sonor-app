<img src="crates/sonor-app/icon/sonor.png" width="96" alt="Sonor icon">

# Sonor

Hold a key, talk, and your words appear where your cursor is. Sonor turns speech into text on your own PC. It doesn't send your voice or your text anywhere.

Sonor is for Windows and understands English. It is written in Rust, with a [Rune](https://github.com/anomalyco/rune) window.

## What it does

- **Works in any app.** Hold `Ctrl + Alt` (or `F8`), talk, and let go.
- **Tidies as you go.** It removes "um" and "uh", and writes "fifty three" as 53.
- **Learns your words.** Save the spelling of names and terms, or a short phrase that types a longer text.
- **Remembers what you said.** Search your past dictations, or turn history off. Audio is never saved.
- **Stays small.** It uses about 40 to 55 MB of memory while it waits. The speech model loads when you talk, which takes it to about 220 MB, and unloads after 20 seconds.

## Build it

You need [Rust](https://rustup.rs) 1.99 or newer, the Visual Studio C++ Build Tools, CMake and LLVM.

1. Clone the repository and build:

   ```
   git clone https://github.com/Its-amanjha/sonor-app
   cd sonor-app
   cargo build --release -p sonor-app
   ```

2. Download the speech model, [Peel Listen 1](https://huggingface.co/BananaPeelLabs/peel-listen-1) (71 MB version), into `%APPDATA%\Sonor\models\peel-listen-1`:

   ```
   peel-listen-1\
     bpe.vocab
     71mb\
       encoder.int8.onnx
       decoder.int8.onnx
       joiner.int8.onnx
       tokens.txt
   ```

3. Run `target\release\sonor.exe`. Keep the `.dll` files that the build puts beside it.

If Peel can't load, Sonor uses a Whisper model such as `ggml-base.en.bin` from `%APPDATA%\Sonor\models`.

## The code

| Folder | What it holds |
|---|---|
| `crates/sonor-app` | The window, floating bar, tray icon and settings |
| `crates/sonor-platform` | The hotkey, the dictation engine and pasting |
| `crates/sonor-audio` | The microphone |
| `crates/sonor-asr` | The speech models: Peel Listen 1 and Whisper |
| `crates/sonor-cleanup` | Filler words, numbers and the order of the text steps |
| `crates/sonor-core` | Saved settings, history, words and shortcuts |
| `bench` | Speed and accuracy tests |

Run the tests with `cargo test --workspace`.

## License

MIT. The Geist font is under the SIL Open Font License, and the number rules in `crates/sonor-cleanup/src/numbers.rs` come from Peel Listen 1 under Apache 2.0.
