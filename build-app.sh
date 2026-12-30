#!/bin/bash
# Builds Helios, signs it and puts it into ~/Applications.
#
#   ./build-app.sh [debug|lab|release]     debug if nothing is given
#
# lab is the code of a release plus probes and lab suites. HELIOS_OUT=<folder> puts the app there instead.
# HELIOS_DEBUGGABLE=1 lets a debugger attach.
# Needs Xcode, xcodegen and the engine (Engines/build.sh main).
set -euo pipefail
cd "$(dirname "$0")"

extra=()
case "${1:-debug}" in
  debug) config=Debug ;;
  # The package only knows debug and release, so it gets the flag from here.
  lab) config=Lab; extra=('SWIFT_ACTIVE_COMPILATION_CONDITIONS=$(inherited) HELIOS_DIAGNOSTICS') ;;
  release) config=Release ;;
  *) sed -n '2,8s/^# \{0,1\}//p' "$0" >&2; exit 64 ;;
esac
folder=${HELIOS_OUT:-$HOME/Applications}
target="$folder/Helios.app"
if [ -e "$target" ]; then
  id=$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$target/Contents/Info.plist" 2>/dev/null) || id="unknown"
  [ "$id" = io.github.noahahoward.helios ] || { echo "$target is another app ($id). Move it away first." >&2; exit 1; }
fi
command -v xcodegen > /dev/null || { echo "xcodegen is missing. Install it with: brew install xcodegen" >&2; exit 1; }
Engines/build.sh check main > /dev/null
scripts/third-party.sh > /dev/null

commit=$(git rev-parse --short HEAD)
[ -z "$(git status --porcelain)" ] || commit="$commit-changed"
xcodegen generate --quiet
xcodebuild -project Helios.xcodeproj -scheme Helios -configuration "$config" -destination 'generic/platform=macOS' \
  -derivedDataPath .build/xcode -quiet build CODE_SIGNING_ALLOWED=NO \
  CURRENT_PROJECT_VERSION="$(git rev-list --count HEAD)" HELIOS_SOURCE_COMMIT="$commit" ${extra[@]+"${extra[@]}"}

# Everything below works on a copy, so an interrupted run never leaves a half-made app behind.
staged=.build/staged/Helios.app
rm -rf .build/staged; mkdir -p .build/staged
ditto ".build/xcode/Build/Products/$config/Helios.app" "$staged"
mkdir -p "$staged/Contents/Helpers"
cp Engines/out/llama-server "$staged/Contents/Helpers/llama-server"

# Sign from the inside out: signing the app seals what is in it.
support="$HOME/Library/Application Support/Helios"
keychain="$HOME/Library/Keychains/helios-signing.keychain-db"
if [ -f "$support/no-signing-identity" ]; then
  identity=(--sign -)
  echo "Signing without a certificate: macOS will forget Helios' permissions with every build."
else
  ./make-signing-identity.sh > /dev/null
  security unlock-keychain -p "$(cat "$support/signing.pass")" "$keychain"
  identity=(--keychain "$keychain" --sign "Helios Local Signing")
fi
sign() {
  local said
  said=$(codesign --force --options runtime --timestamp=none "${identity[@]}" "$@" 2>&1) || { echo "$said" >&2; exit 1; }
}
entitlements=.build/staged/Helios.entitlements
cp App/Helios.entitlements "$entitlements"
# A program a debugger may attach to lends its macOS permissions to every program that runs as you, so only on request.
[ -z "${HELIOS_DEBUGGABLE:-}" ] || /usr/libexec/PlistBuddy -c 'Add :com.apple.security.get-task-allow bool true' "$entitlements"
sign "$staged/Contents/Helpers/llama-server"
sign --entitlements "$entitlements" "$staged"
codesign --verify --strict --deep "$staged"

mkdir -p "$folder"
if pkill -TERM -f "^$target/Contents/MacOS/Helios"; then
  for _ in $(seq 50); do pgrep -f "^$target/Contents/MacOS/Helios" > /dev/null || break; sleep 0.1; done
fi
rm -rf "$target"
mv "$staged" "$target"
rm -rf .build/staged
echo "$target: Helios $(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$target/Contents/Info.plist") ($config, $commit)"
