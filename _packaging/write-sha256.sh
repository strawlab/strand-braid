#!/usr/bin/env bash
# Write the SHA-256 checksum of a release file beside it.
#
# Usage: write-sha256.sh FILE
#
# Writes FILE.sha256, a one-line checksum file in the format of `sha256sum`:
# the checksum, two spaces, and the file's name without its directory. Someone
# who has downloaded both files into one directory checks the download with
#
#     sha256sum -c FILE.sha256          (Linux, Git Bash on Windows)
#     shasum -a 256 -c FILE.sha256      (macOS)
#
# The packaging jobs for Linux, Windows and macOS all use this script, so the
# three write the same format whichever checksum program their runner has.
set -euo pipefail

if [ "$#" -ne 1 ]; then
  echo "usage: $0 FILE" >&2
  exit 2
fi
file="$1"
if [ ! -f "$file" ]; then
  echo "$0: $file: no such file" >&2
  exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
  output="$(sha256sum "$file")"
elif command -v shasum >/dev/null 2>&1; then
  output="$(shasum -a 256 "$file")"
else
  echo "$0: neither sha256sum nor shasum found" >&2
  exit 1
fi

# The checksum is the first word. (Both programs put a backslash before it if
# the file name has a backslash or a newline in it; a release file's has not.)
checksum="${output%% *}"
if [[ ! "$checksum" =~ ^[0-9a-f]{64}$ ]]; then
  echo "$0: unexpected checksum output for $file: $output" >&2
  exit 1
fi

printf '%s  %s\n' "$checksum" "$(basename "$file")" > "$file.sha256"
cat "$file.sha256"
