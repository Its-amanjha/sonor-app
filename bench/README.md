# bench

Benchmark tool and scoring code for Sonor (`plans/06-pi-inf.md`).

**Status: NOT COMPILED.** Round 1 has no Rust, CMake or C++ tools on the PC, so
nothing in this folder has been built or run yet. Once the tools exist:

```
CARGO_TARGET_DIR="F:\Sonar app\target" cargo test -p sonor-bench
```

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
    main.rs                entry point stub (`quick`/`full` modes not built yet)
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
2. punctuation dropped — apostrophes join (`don't` → `dont`), comma between
   digits joins (`1,000` → `1000`), period between digits becomes `point`
   (`3.5` → `3 point 5`), anything else is a word break (`well-known` →
   `well known`);
3. number words become digits (`twenty one` → `21`, `three point five` →
   `3 point 5`, `nineteen eighty four` → `1984`);
4. whitespace collapsed.

WER is the Levenshtein alignment of `(substitutions + deletions + insertions) /
reference words`. Per-utterance counts are in `Wer`; a whole set is scored by
summing counts first (`corpus_word_error_rate`), which is how WER is reported.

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

- `bench quick` and `bench full`, JSON results under `bench/results/`, the
  printed table, `BENCH-RUNNING` handling.
- Baseline numbers, the model comparison itself and `bench/REPORT.md`.
- Model downloads (see `MODELS.md`) and confirming each Rust library builds on
  Windows before any timing.
