#!/usr/bin/env bash
# Print the CHANGELOG.md sections for a release: its own version plus any
# versions in between that were never released on their own.
#   packaging/release-notes.sh 0.2.19 0.2.17   (new version, last release)
set -euo pipefail
new="${1#v}"
prev="${2#v}"
awk -v new="$new" -v prev="$prev" '
  /^## / {
    if ($2 == prev) exit
    if ($2 == new) { on = 1; next }   # the release title already says it
  }
  on { print }
' CHANGELOG.md | sed -e '/./,$!d'
