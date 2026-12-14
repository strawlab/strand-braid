#!/usr/bin/env bash
# Put a "Downloads" table at the top of the notes of a GitHub Release.
#
# Usage:
#   update-release-downloads.sh update
#       Rewrite the notes of the release $TAG of the repository $REPO (e.g.
#       "strawlab/strand-braid"), using the `gh` program, which needs a token
#       in $GH_TOKEN.
#   update-release-downloads.sh table BASE_URL
#       Read the names of a release's files from standard input, one per line,
#       and print the table. BASE_URL is what a file's name is appended to, to
#       give its download address. This is the part of `update` which can be
#       tried without a release.
#
# The table has one row per `strand-braid-*.zip` attached to the release, so
# that users see the downloads without expanding the collapsed "Assets" section
# of the release page. It is generated from the files which are attached, not
# from a list of what should be.
#
# The Linux, Windows and macOS packages are built and published by three
# separate workflows. Each runs `update` once it has published, so the table
# gains rows as the workflows finish. That is safe to do repeatedly: the table
# is kept between two marker comments, and `update` replaces what is between
# them and keeps the rest of the notes. The callers must not run two `update`s
# for one release at the same time (they share a `concurrency` group), since
# each reads the notes and writes them back.
set -euo pipefail

BEGIN_MARKER="<!-- BEGIN DOWNLOAD TABLE (auto-generated) -->"
END_MARKER="<!-- END DOWNLOAD TABLE (auto-generated) -->"

# The user-facing name of the platform a release zip is for, followed by a tab
# and "experimental" for a platform whose packages are experimental. Keep this
# in step with the packaging workflows.
platform_of() {
  case "$1" in
    strand-braid-ubuntu-2004-*) printf 'Ubuntu 20.04 (Focal)\t' ;;
    strand-braid-ubuntu-2204-*) printf 'Ubuntu 22.04 (Jammy)\t' ;;
    strand-braid-ubuntu-2404-*) printf 'Ubuntu 24.04 (Noble)\t' ;;
    strand-braid-ubuntu-2604-*) printf 'Ubuntu 26.04 (Resolute)\t' ;;
    strand-braid-debian-trixie-*) printf 'Debian 13 (Trixie)\t' ;;
    strand-braid-windows-x86_64-*) printf 'Windows (x86_64)\texperimental' ;;
    strand-braid-macos-aarch64-*) printf 'macOS (Apple Silicon)\texperimental' ;;
    *) printf 'Unknown\t' ;;
  esac
}

# Where a zip goes in the table: Linux first, then the experimental platforms.
order_of() {
  case "$1" in
    strand-braid-ubuntu-* | strand-braid-debian-*) echo 1 ;;
    strand-braid-windows-*) echo 2 ;;
    strand-braid-macos-*) echo 3 ;;
    *) echo 4 ;;
  esac
}

# Print the table for the file names on standard input.
print_table() {
  local base_url="$1"
  local names zips zip label note checksum any_experimental="" any_checksum=""
  names="$(cat)"
  zips="$(
    printf '%s\n' "$names" \
      | grep -E '^strand-braid-.*\.zip$' \
      | while read -r zip; do printf '%s %s\n' "$(order_of "$zip")" "$zip"; done \
      | LC_ALL=C sort \
      | cut -d' ' -f2-
  )" || true

  echo "$BEGIN_MARKER"
  echo "## Downloads"
  echo
  if [ -z "$zips" ]; then
    echo "No packages have been published for this release yet."
  else
    echo "| Download | Platform | Checksum |"
    echo "| :--- | :--- | :--- |"
    while read -r zip; do
      IFS=$'\t' read -r label note <<<"$(platform_of "$zip")"
      if [ -n "$note" ]; then
        label="$label, $note"
        any_experimental=1
      fi
      # A zip published before checksum files were, or whose checksum file
      # has not arrived, has none to link to.
      if printf '%s\n' "$names" | grep -qxF "$zip.sha256"; then
        checksum="[SHA-256](${base_url}/${zip}.sha256)"
        any_checksum=1
      else
        checksum=""
      fi
      echo "| [\`${zip}\`](${base_url}/${zip}) | ${label} | ${checksum} |"
    done <<<"$zips"
    echo
    echo "Each \`.zip\` has a \`README.txt\` with instructions."
    if [ -n "$any_checksum" ]; then
      echo
      echo "To check a download, put its checksum file in the same directory" \
        "and run \`sha256sum -c <name>.zip.sha256\` (on macOS," \
        "\`shasum -a 256 -c <name>.zip.sha256\`)."
    fi
    if [ -n "$any_experimental" ]; then
      echo
      echo "The packages marked experimental are new and much less tested" \
        "than the Linux packages. They are portable folders of unsigned" \
        "programs, without an installer."
    fi
  fi
  echo "$END_MARKER"
}

update() {
  : "${TAG:?set TAG to the release tag}"
  : "${REPO:?set REPO to the repository, e.g. strawlab/strand-braid}"
  local base_url="https://github.com/${REPO}/releases/download/${TAG}"
  local table_file rest_file body_file
  table_file="$(mktemp)"
  rest_file="$(mktemp)"
  body_file="$(mktemp)"

  gh release view "$TAG" --repo "$REPO" --json assets --jq '.assets[].name' \
    | print_table "$base_url" > "$table_file"

  # The current notes, with any table from an earlier run taken out and
  # leading blank lines trimmed.
  gh release view "$TAG" --repo "$REPO" --json body --jq .body \
    | sed '/<!-- BEGIN DOWNLOAD TABLE/,/<!-- END DOWNLOAD TABLE/d' \
    | sed '/./,$!d' > "$rest_file"

  cat "$table_file" > "$body_file"
  if [ -s "$rest_file" ]; then
    printf '\n\n' >> "$body_file"
    cat "$rest_file" >> "$body_file"
  fi

  gh release edit "$TAG" --repo "$REPO" --notes-file "$body_file"
  cat "$table_file"
  rm -f "$table_file" "$rest_file" "$body_file"
}

case "${1:-}" in
  update)
    [ "$#" -eq 1 ] || { echo "usage: $0 update" >&2; exit 2; }
    update
    ;;
  table)
    [ "$#" -eq 2 ] || { echo "usage: $0 table BASE_URL" >&2; exit 2; }
    print_table "$2"
    ;;
  *)
    echo "usage: $0 update | table BASE_URL" >&2
    exit 2
    ;;
esac
