#!/usr/bin/env bash
# Prepare bench/private/ for the user's own dictation recordings.
#
#   bash bench/scripts/prepare_private.sh
#
# Copies the 20 dictation sentences into bench/private/sentences.tsv and
# prints a recording sheet. Record each sentence once as
# bench/private/<id>.wav (16 kHz mono WAV); nothing in bench/private/ is
# committed, and the benchmark tool never opens the audio to print it.
#
# This runs locally and touches nothing outside bench/private/.

set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
bench_dir="$(cd "${here}/.." && pwd)"
private_dir="${bench_dir}/private"

mkdir -p "${private_dir}"
cp "${bench_dir}/dictation-sentences.tsv" "${private_dir}/sentences.tsv"

echo "Saved ${private_dir}/sentences.tsv"
echo
echo "Record each sentence into ${private_dir}/<id>.wav (16 kHz mono WAV):"
echo
awk -F'\t' '!/^#/ && NF >= 3 { printf "  %s  [%s]  %s\n", $1, $2, $3 }' "${bench_dir}/dictation-sentences.tsv"
echo
echo "Rows marked 'whisper' should be whispered; the 'long' row should be read at a normal pace."
