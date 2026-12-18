#!/usr/bin/env bash
# Download and verify 50 LibriSpeech test-clean utterances for the Sonor benchmark.
#
#   bash bench/scripts/download_librispeech.sh
#
# What it does
#   1. Downloads test-clean.tar.gz from OpenSLR (about 346 MB) unless it is
#      already cached, and checks its MD5 against the value OpenSLR publishes
#      in http://www.openslr.org/resources/12/md5sum.txt
#       32fa31d27d2e1cad72775fee3f4849a9  test-clean.tar.gz
#   2. Extracts the corpus.
#   3. Picks 50 .flac files evenly spaced through the sorted file list, so the
#      clips span many speakers and chapters.
#   4. Checks each of the 50 clips against LibriSpeech's own per-file MD5 list
#      (test-clean.flac.md5, shipped inside the archive). If the archive does
#      not carry that list, it warns and keeps the archive MD5 as the only
#      integrity check.
#   5. Copies the 50 clips and writes a TSV manifest with the reference
#      transcript:
#         bench/data/librispeech/test-clean-50.tsv
#           id <TAB> relative path <TAB> reference transcript
#         bench/data/librispeech/clips/<id>.flac
#
# Nothing under bench/data/ is committed (it is in .gitignore). The audio is
# CC BY 4.0 (LibriSpeech, OpenSLR SLR12), so keep it out of the repository.
#
# Requirements: bash 4+, curl, md5sum, tar, awk, find. All ship with Git Bash.
# This script downloads data only when you run it; it installs nothing.

set -euo pipefail

ARCHIVE="test-clean.tar.gz"
ARCHIVE_URL="https://www.openslr.org/resources/12/${ARCHIVE}"
ARCHIVE_MD5="32fa31d27d2e1cad72775fee3f4849a9"
COUNT=50

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
bench_dir="$(cd "${here}/.." && pwd)"
data_dir="${SONOR_BENCH_DATA:-${bench_dir}/data}/librispeech"
archive_path="${data_dir}/${ARCHIVE}"
extract_dir="${data_dir}/extracted"
clips_dir="${data_dir}/clips"
manifest="${data_dir}/test-clean-${COUNT}.tsv"
corpus_dir="${extract_dir}/LibriSpeech/test-clean"
md5_manifest="${extract_dir}/LibriSpeech/test-clean.flac.md5"

mkdir -p "${data_dir}" "${clips_dir}"

# --- 1. archive: download if needed, verify MD5 -----------------------------
if [ -f "${archive_path}" ] && [ "$(md5sum "${archive_path}" | awk '{print $1}')" = "${ARCHIVE_MD5}" ]; then
  echo "Cached archive is valid: ${archive_path}"
else
  echo "Downloading ${ARCHIVE_URL} ..."
  curl --fail --location --progress-bar --output "${archive_path}.part" "${ARCHIVE_URL}"
  got="$(md5sum "${archive_path}.part" | awk '{print $1}')"
  if [ "${got}" != "${ARCHIVE_MD5}" ]; then
    rm -f "${archive_path}.part"
    echo "ERROR: MD5 mismatch for ${ARCHIVE}: expected ${ARCHIVE_MD5}, got ${got}" >&2
    exit 1
  fi
  mv "${archive_path}.part" "${archive_path}"
  echo "Archive MD5 verified."
fi

# --- 2. extract -------------------------------------------------------------
if [ ! -d "${corpus_dir}" ]; then
  echo "Extracting ${ARCHIVE} ..."
  mkdir -p "${extract_dir}"
  tar -xzf "${archive_path}" -C "${extract_dir}"
fi

if [ ! -d "${corpus_dir}" ]; then
  echo "ERROR: ${corpus_dir} not found after extraction" >&2
  exit 1
fi

# --- per-file checksum list (ships inside the archive; verified when present)
have_md5_list=0
if [ -f "${md5_manifest}" ]; then
  have_md5_list=1
else
  echo "WARNING: $(basename "${md5_manifest}") is not in this archive; only the archive MD5 can be checked." >&2
fi

# --- 3. pick 50 clips evenly spaced across the sorted file list ------------
mapfile -t flacs < <(find "${corpus_dir}" -name '*.flac' | sort)
total="${#flacs[@]}"
if [ "${total}" -lt "${COUNT}" ]; then
  echo "ERROR: found only ${total} flac files in ${corpus_dir}" >&2
  exit 1
fi
step=$(( total / COUNT ))

tmp_manifest="${manifest}.tmp"
: > "${tmp_manifest}"

# --- 4. copy, look up transcript, verify each clip's MD5 --------------------
for (( i = 0; i < COUNT; i++ )); do
  idx=$(( i * step ))
  src="${flacs[$idx]}"
  id="$(basename "${src}" .flac)"
  chapter_dir="$(dirname "${src}")"
  trans_file="${chapter_dir}/$(echo "${id}" | cut -d- -f1,2).trans.txt"

  if [ ! -f "${trans_file}" ]; then
    echo "ERROR: transcript file missing for ${id}: ${trans_file}" >&2
    exit 1
  fi

  text="$(awk -v key="${id}" '$1 == key { sub(/^[^ ]+ /, ""); print; exit }' "${trans_file}")"
  if [ -z "${text}" ]; then
    echo "ERROR: no reference transcript for ${id} in ${trans_file}" >&2
    exit 1
  fi

  dst="${clips_dir}/${id}.flac"
  cp "${src}" "${dst}"

  if [ "${have_md5_list}" = "1" ]; then
    # Per-file MD5: match on the file name, which is unique in LibriSpeech.
    expected="$(awk -v base="${id}.flac" '{ n = split($2, p, "/"); if (p[n] == base) { print $1; exit } }' "${md5_manifest}")"
    if [ -z "${expected}" ]; then
      echo "ERROR: ${id}.flac is not listed in $(basename "${md5_manifest}")" >&2
      exit 1
    fi
    got="$(md5sum "${dst}" | awk '{print $1}')"
    if [ "${got}" != "${expected}" ]; then
      echo "ERROR: MD5 mismatch for ${id}.flac: expected ${expected}, got ${got}" >&2
      exit 1
    fi
  fi

  rel="${src#${corpus_dir}/}"
  printf '%s\t%s\t%s\n' "${id}" "${rel}" "${text}" >> "${tmp_manifest}"
done

mv "${tmp_manifest}" "${manifest}"

if [ "${have_md5_list}" = "1" ]; then
  echo "Verified ${COUNT} clips (archive MD5 + per-clip MD5)."
else
  echo "Saved ${COUNT} clips (archive MD5 verified; per-clip MD5 list was not available)."
fi
echo "Clips:    ${clips_dir}"
echo "Manifest: ${manifest}"
