#!/bin/bash
# Tries scripts/check-app.sh on made-up apps.
set -uo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d "${TMPDIR:-/tmp}/helios-check-app.XXXXXX"); trap 'rm -rf "$work"' EXIT
passed=0; failed=0
check() { if [ "$2" = "$3" ]; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED $1: got \"$2\", not \"$3\""; fi; }
fresh() {
  rm -rf "$work/Helios.app"; mkdir -p "$work/Helios.app/Contents/"{MacOS,Helpers,Resources/Play,Resources/ThirdParty,_CodeSignature}
  local c="$work/Helios.app/Contents"
  echo app > "$c/MacOS/Helios"; echo plist > "$c/Info.plist"; echo signed > "$c/_CodeSignature/CodeResources"
  for one in helios-download helios-connect helios-guard llama-server; do echo "$one" > "$c/Helpers/$one"; done
  echo page > "$c/Resources/Play/2048.html"; echo text > "$c/Resources/ThirdParty/llama.cpp.txt"; echo sh > "$c/Resources/update.sh"
}
run() { scripts/check-app.sh "$work/Helios.app" > "$work/said" 2>&1; echo $?; }
fresh; check "a proper app passes" "$(run)" 0
fresh; echo key > "$work/Helios.app/Contents/Resources/update-signers"; check "the keys for updates belong to it" "$(run)" 0
# In a copy of the project that has such a file, an app without it is refused.
mkdir -p "$work/project/scripts" "$work/project/App"; cp scripts/check-app.sh "$work/project/scripts/"; echo key > "$work/project/App/update-signers"
fresh; check "an app without the keys is refused" "$("$work/project/scripts/check-app.sh" "$work/Helios.app" 2>&1 | grep -c update-signers)" 1
echo key > "$work/Helios.app/Contents/Resources/update-signers"; check "and with them it passes" "$("$work/project/scripts/check-app.sh" "$work/Helios.app" > /dev/null 2>&1; echo $?)" 0
for file in Resources/symbols.html Resources/Lab/drag.html Helpers/helios-fixture MacOS/trial Resources/Play/other.html Resources/ThirdParty/notes.md; do
  fresh; mkdir -p "$(dirname "$work/Helios.app/Contents/$file")"; echo x > "$work/Helios.app/Contents/$file"
  check "$file is refused" "$(run) $(grep -c "$file" "$work/said")" "1 1"
done
fresh; ln -s /tmp "$work/Helios.app/Contents/Resources/link"; check "a link is refused" "$(run)" 1
for word in HELIOS_LAB HELIOS_REPLAY HELIOS_KEPT_PAGES "REPLAYED: " "KEPT PAGES: " "SELF FRESH" safe-password "helios --trial"; do
  fresh; printf '\0\1%s\0' "$word" >> "$work/Helios.app/Contents/MacOS/Helios"; check "$word is refused" "$(run) $(grep -c 'code of the tests' "$work/said")" "1 1"
done
check "no app at all" "$(scripts/check-app.sh "$work/nothing" > /dev/null 2>&1; echo $?)" 64
echo "$passed passed, $failed failed"; [ "$failed" = 0 ]
