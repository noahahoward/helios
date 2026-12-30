#!/bin/bash
# Copies the licence texts of everything inside the app into App/Resources/ThirdParty, where the About window shows them.
#
#   scripts/third-party.sh           copy
#   scripts/third-party.sh --check   fail if the copies are missing or out of date
set -euo pipefail
cd "$(dirname "$0")/.."
from=Engines/out/licenses
to=App/Resources/ThirdParty
[ -s "$from/llama.cpp.txt" ] || { echo "No licence texts yet. Run Engines/build.sh main" >&2; exit 1; }
if [ "${1:-}" = "--check" ]; then
  diff -r "$from" "$to" > /dev/null || { echo "$to is out of date. Run scripts/third-party.sh" >&2; exit 1; }
else
  rm -rf "$to"; mkdir -p "$to"; cp "$from"/*.txt "$to/"
fi
echo "$(ls "$to" | wc -l | tr -d ' ') licence texts"
