# bench

Benchmark tool and scoring code for Sonor (`plans/06-pi-inf.md`).

Status (round 2): the scoring code and `bench quick` compile and their tests
pass. Build with the shared target folder (the tool links Whisper):

```
CARGO_TARGET_DIR="F:\Sonar app\target-pi-inf" cargo test -p sonor-bench -j 2
CARGO_TARGET_DIR="F:\Sonar app\target-pi-inf" cargo build -p sonor-bench -j 2 --release
```

Use the **release** binary (`target-pi-inf/release/bench.exe`) for timings; the
debug build runs whisper.cpp unoptimized and `bench quick` refuses to save
results from it. Bench-only dependencies: `claxon` 0.4.3 (Apache-2.0, FLAC
decoding) and `whisper-rs` 0.16.0 (Unlicense, only to silence whisper.cpp's
stdout logging until codex's branch silences it itself).

## What is here

```
bench/
  Cargo.toml               lib (sonor_bench) + bin (bench)
  dictation-sentences.tsv  the 20 private dictation sentences (source of truth)
  dictation-sentences.md   the same list, readable, with what each line tests
  MODELS.md                English model research: Rust library, Windows, size, license
  src/
    lib.rs                 re-exports normalize + word error rate
    normalize.rs           the one normalization function + unit tests
    wer.rs                 word error rate + unit tests
    wav.rs                 16 kHz mono WAV and FLAC (claxon) readers + tests
    quick.rs               `bench quick`: speech time and accuracy + tests
    main.rs                command line: `quick` (built), `full` (not built yet)
  tests/
    wer_api.rs             public API tests + the 20-sentence file check
  scripts/
    download_librispeech.sh  50 verified test-clean clips -> bench/data/librispeech/
    prepare_private.sh       copies the 20 sentences into bench/private/
```

## Scoring rules (`src/normalize.rs`)

Every reference transcript and every model hypothesis goes through the same
function before words are compared:

1. lowercase;
2. punctuation is dropped, turned into a word, or a word break:
   - apostrophes join (`don't` → `dont`), comma between digits joins
     (`1,000` → `1000`), period between digits becomes `point`
     (`3.5` → `3 point 5`), period between letters becomes `dot`
     (`main.rs` → `main dot rs`);
   - `@` → `at`, `%` → `percent`, `/` → `slash`, `&` → `and`, and a currency
     sign in front of a number moves behind it (`$41,500` → `41500 dollars`);
   - anything else is a word break (`well-known` → `well known`,
     `9:45` → `9 45`);
3. abbreviations take their spoken form (`Mr.` → `mister`, `Dr.` → `doctor`,
   `Mrs.` → `missus`, `Ms.` → `miss`, ...);
4. number words become digits (`twenty one` → `21`, `one hundred and five` →
   `105`, `nineteen eighty four` → `1984`), but separate spoken numbers stay
   separate (`seven thirty` → `7 30` so it matches `7:30`; `one two three` →
   `1 2 3`);
5. whitespace collapsed.

These pairs all score 0 errors and are asserted in `tests/wer_api.rs`:
`at seven thirty` / `at 7:30`, `one two three` / `1 2 3`, `12 percent` / `12%`,
`41,500 dollars` / `$41,500`, `mister smith` / `Mr. Smith`,
`Dr. Mensah` / `Doctor Mensah`, `main dot rs` / `main.rs`, the spoken email and
`anastasia.kowalski@example.com`, `feature slash hotkey paste` /
`feature/hotkey-paste`.

A reference may list several accepted spellings, separated by `||`
(`word_error_rate_alternatives`); the closest one scores.

WER is the Levenshtein alignment of `(substitutions + deletions + insertions) /
reference words`. Per-utterance counts are in `Wer`; a whole set is scored by
summing counts first, which is how WER is reported.

## `bench quick`

```
target/release/bench.exe quick [--model PATH] [--clips MANIFEST] [--limit N] [--results-dir DIR]
```

- Default model: `F:\Sonar app\models\ggml-base.en.bin` (override with
  `--model` or `$SONOR_MODEL`).
- Default manifest: `bench/data/librispeech/test-clean-50.tsv` if present,
  else `bench/private/sentences.tsv`.
- Runs the model through `sonor-asr`'s `WhisperEngine`, i.e. the app's real
  settings (greedy, `best_of = 1`, `no_context`, single segment).
- Clips are 16 kHz mono WAV or FLAC (FLAC through `claxon` 0.4.3, Apache-2.0),
  so both the private recordings and the LibriSpeech `.flac` clips work.
- Refuses to run (and never saves results) from a debug build; build with
  `--release`. The JSON records the commit, model file and byte size, thread
  count, cold start and the power fields (currently `unknown`).
- Prints a table (audio seconds, transcribe seconds, real-time factor, errors,
  WER), the median / p95 / slowest-5%-mean time, the cold-start run (not
  counted), and writes `bench/results/<date>-<commit>.json`.
- Transcripts are never printed or saved.

Manifest format: `id <TAB> kind-or-path <TAB> reference text`.
- Private row: `id <TAB> name|number|code|long|whisper|plain <TAB> sentence`,
  audio at `<manifest dir>/<id>.wav`.
- Public row: `id <TAB> relative/path.flac <TAB> transcript`,
  audio at `<manifest dir>/<relative path>`.
- Reference text may hold alternatives separated by `||`.

## Downloading the public clips

```
bash bench/scripts/download_librispeech.sh
```

Downloads `test-clean.tar.gz` (about 346 MB) from OpenSLR, checks the archive
MD5 (`32fa31d27d2e1cad72775fee3f4849a9`), extracts it, picks 50 evenly spaced
utterances, checks each against LibriSpeech's per-file MD5 list when the
archive ships it, and writes `bench/data/librispeech/test-clean-50.tsv`
(id, relative path, transcript). Nothing under `bench/data/` is committed.

## Private clips

The 20 sentences the user may record are in `dictation-sentences.tsv` /
`dictation-sentences.md`. Recorded files belong in `bench/private/`, which is
git-ignored. The benchmark prints scores only, never a transcript from that
folder.

## Not built yet (rest of the plan)

- `bench full`, other models (parakeet-rs is approved for `bench/` only and is
  not wired in yet), thread-count sweep (2/4/6/8), idle memory/CPU, start time
  and installed size.
- 5 / 15 / 30 s speech-time clips (concatenated or recorded) — `quick`
  currently times whatever clips are in the manifest.
- Baseline numbers, the model comparison and `bench/REPORT.md`.
- Model downloads (see `MODELS.md`).
- Power mode / plugged-in detection (the JSON fields are `unknown` for now).
