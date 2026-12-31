#!/bin/bash
# Builds the app into a folder of its own and checks what is in it. The installed Helios is not touched.
set -uo pipefail
cd "$(dirname "$0")/../.."
out=$(mktemp -d "${TMPDIR:-/tmp}/helios-app-test.XXXXXX"); trap 'rm -rf "$out"' EXIT
export HELIOS_OUT="$out"
app="$out/Helios.app"; engine="$app/Contents/Helpers/llama-server"
passed=0; failed=0
check() { if [ "$2" = "$3" ]; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED: $1: got '$2', wanted '$3'"; fi; }
requirement() { codesign -d -r- "$1" 2>&1 | sed -n 's/^designated => //p'; }
leaf() { requirement "$1" | grep -oE 'leaf = H"[0-9a-f]+"'; }
allows() { codesign -d --entitlements - --xml "$1" 2>/dev/null | plutil -convert json -o - - 2>/dev/null | jq -r 'keys | join(" ")'; }
hardened() { codesign -dv "$1" 2>&1 | grep -c 'flags=.*runtime'; }

mkdir -p "$app/Contents"; plutil -create xml1 "$app/Contents/Info.plist"; plutil -insert CFBundleIdentifier -string com.example.helios "$app/Contents/Info.plist"
./build-mac.sh debug > /dev/null 2>&1; check "another app with the same name is left alone" "$? $(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")" "1 com.example.helios"
rm -rf "$app"

./build-mac.sh debug > /dev/null; check "a debug build works" "$?" 0
first=$(requirement "$app")
trial="open a new tab and play tetris, clear 10 lines"        # words of crates/helios/src/trial.rs
check "a debug build has the trial" "$(strings -a "$app/Contents/MacOS/Helios" | grep -cF "$trial" | grep -c '^0$')" 0
check "macOS will know it by its certificate" "$(grep -c 'identifier "io.github.noahahoward.helios" and certificate leaf = H"' <<< "$first")" 1
check "no debugger may attach, not even to a debug build" "$(allows "$app" | grep -c get-task-allow)" 0

./build-mac.sh release > /dev/null; check "a release build works" "$?" 0
check "macOS takes the next build for the same program" "$(requirement "$app")" "$first"
check "the seal holds" "$(codesign --verify --strict --deep "$app" 2>&1)" ""
check "a release asks for nothing but microphone, camera, calendars and reminders" "$(allows "$app")" "com.apple.security.device.audio-input com.apple.security.device.camera com.apple.security.personal-information.calendars"
check "app and engine are hardened" "$(hardened "$app") $(hardened "$engine")" "1 1"
check "the engine carries the same certificate and may do nothing special" "$(leaf "$engine") $(allows "$engine")" "$(leaf "$app") "
check "the engine runs from inside the app" "$("$engine" --version 2>&1 | grep -c "$(sed -n 's/^LLAMA_TAG=b//p' Engines/pins.env)")" 1
check "it says the version of Config/Version.xcconfig" "$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$app/Contents/Info.plist")" "$(sed -n 's/^MARKETING_VERSION = //p' Config/Version.xcconfig)"
check "a release contains no trial" "$(strings -a "$app/Contents/MacOS/Helios" | grep -cF "$trial")" 0
check "the licence texts are inside" "$(ls "$app/Contents/Resources/ThirdParty" | wc -l)" "$(ls Engines/out/licenses | wc -l)"
echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
