# 20 dictation sentences (private set)

The user records these; the recordings stay in `bench/private/`, which is
ignored by git. The machine-readable copy is `bench/dictation-sentences.tsv` and
the two must keep the same text.

Record each one once as `bench/private/<id>.wav` (16 kHz mono WAV), then run
`bash bench/scripts/prepare_private.sh` to copy the list next to the recordings.
Read each sentence as written. Punctuation and number spelling do not affect the
score: the scorer normalizes both sides (lowercase, no punctuation, numbers
written one way) before comparing words.

| # | Tests | Sentence |
|---|---|---|
| 01 | names | Send the invoice to Priya Raghunathan at Halcyon Labs. |
| 02 | names | Book a table for four at Giovanni's on Thursday at seven thirty. |
| 03 | numbers | The quarterly total came to 41,500 dollars after the 12 percent discount. |
| 04 | numbers | Version 2.4.1 fixes issue 813 and cuts startup time to 180 milliseconds. |
| 05 | code terms | Run cargo test on the sonor core crate and paste the last ten lines. |
| 06 | code terms | Rename the branch to feature slash hotkey paste, then push it to origin. |
| 07 | code terms | The API key lives in the Windows credential store, never in a JSON file. |
| 08 | code terms | Open main dot rs in src tauri and comment out the tray icon block. |
| 09 | code terms | Set CARGO_TARGET_DIR to the shared target folder before you build. |
| 10 | code terms | Merge pull request 42 once the CI checks pass. |
| 11 | numbers | The latency is under 200 milliseconds on my laptop. |
| 12 | code terms | Send the report to anastasia dot kowalski at example dot com. |
| 13 | names | Add a note for Dr. Mensah and copy Mei-Ling on the email. |
| 14 | numbers | Remind me to call the dentist at 555 0142 before noon tomorrow. |
| 15 | numbers | The meeting moved to 9:45 in the Alder room on the second floor. |
| 16 | code terms | Add a comma after the word JSON and delete the period at the end. |
| 17 | plain | Deploy the staging server, then check the logs for any warnings. |
| 18 | numbers | I need twenty four copies of the contract signed by Friday. |
| 19 | one long sentence | When the build finishes, please run the full benchmark, save the results to the bench results folder, and send me the median and the slowest five percent for every model we tested this week. |
| 20 | whisper it | Remember to water the plants before we leave. |

## What this set covers
- **Names** (01, 02, 13): Priya Raghunathan, Halcyon Labs, Giovanni's, Dr. Mensah, Mei-Ling, Alder.
- **Numbers** (03, 04, 11, 14, 15, 18): 41,500 / 12 percent, version 2.4.1 / 813 / 180 ms, 200 ms, 555 0142, 9:45, twenty four.
- **Code and technical terms** (05–10, 12, 16): cargo test, branch names with "slash", API key, main.rs, src-tauri, CARGO_TARGET_DIR, pull request 42, an email spoken as "dot", JSON, comma and period.
- **One long sentence** (19): about 45 words, one breath, several commas.
- **One whisper** (20): same speaker, quiet voice — shows whether a model loses soft speech.
- **Two plain control sentences** (17) so a failure is not only about names or digits.

## Recording notes
- One take per sentence, no edits, leave about half a second of silence at each end.
- Keep the microphone, distance and room the same for all 20.
- Sentence 20 is the only one to whisper; all others at normal dictation loudness.
