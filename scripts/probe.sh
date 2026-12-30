#!/bin/bash
# Asks macOS one of the questions P1 to P10 of the build plan, from inside the installed Helios (debug or lab build).
#
#   scripts/probe.sh P2 [--name value …]     prints what it found as JSON
#   scripts/probe.sh ask --apps id,id        shows macOS's permission dialogs and waits for the answer
#
# Helios is started the way a user starts it, so macOS judges Helios and not the terminal. Two copies of the test app are
# started next to it. They, the pointer and some keys move by themselves for a few seconds: do not work meanwhile.
set -euo pipefail
cd "$(dirname "$0")/.."
[ $# -ge 1 ] || { sed -n '2,8s/^# \{0,1\}//p' "$0" >&2; exit 64; }
probe=$1; shift
app="$HOME/Applications/Helios.app"
fixtures="$PWD/.build/fixtures/Build/Products/Debug"
work=$(mktemp -d "${TMPDIR:-/tmp}/helios-probe.XXXXXX")
quit() { pkill -f "^$fixtures/HeliosFixture" 2>/dev/null || true; rm -rf "$work"; }
trap quit EXIT

if [ ! -d "$fixtures/HeliosFixtureOther.app" ]; then
  xcodegen generate --quiet
  xcodebuild -project Helios.xcodeproj -scheme Fixtures -configuration Debug -destination 'generic/platform=macOS' \
    -derivedDataPath .build/fixtures -quiet build CODE_SIGN_IDENTITY=-
fi
open -g -n "$fixtures/HeliosFixture.app" --args --log "$work/fixture.log"
open -g -n "$fixtures/HeliosFixtureOther.app" --args --log "$work/other.log"
for _ in $(seq 50); do [ -s "$work/fixture.log" ] && [ -s "$work/other.log" ] && break; sleep 0.1; done

open -n -W "$app" --args --probe "$probe" --out "$work/result.json" --log "$work/fixture.log" --log-other "$work/other.log" "$@"
[ -s "$work/result.json" ] || { echo "Helios wrote no result. Is it a debug or lab build?" >&2; exit 1; }
cat "$work/result.json"; echo
! jq -e .problem "$work/result.json" > /dev/null
