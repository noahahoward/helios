#!/bin/bash
# Builds the practice app that Helios is tried out on and signs it. A tool for tests, never shipped.
#
#   scripts/build-fixture.sh [folder]     target/fixture if nothing is given
#
# Start it in the background, always with an end:
#   open -n -g target/fixture/HeliosFixture.app --args --state FILE --events FILE --quit-after 20
# `HeliosFixture.app/Contents/MacOS/HeliosFixture --help` lists the options.
set -euo pipefail
cd "$(dirname "$0")/.."

id=io.github.noahahoward.helios.fixture
folder=${1:-target/fixture}
target="$folder/HeliosFixture.app"
if [ -e "$target" ]; then
  there=$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$target/Contents/Info.plist" 2>/dev/null) || there="unknown"
  [ "$there" = "$id" ] || { echo "$target is another app ($there). Move it away first." >&2; exit 1; }
fi
command -v cargo > /dev/null || PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH"
system=$(awk -F' = ' '/^MACOSX_DEPLOYMENT_TARGET/ { print $2 }' Config/Shared.xcconfig)
MACOSX_DEPLOYMENT_TARGET=$system cargo build --quiet --locked --jobs "${HELIOS_JOBS:-6}" -p helios-fixture

rm -rf "$target"; mkdir -p "$target/Contents/MacOS"
cp target/debug/helios-fixture "$target/Contents/MacOS/HeliosFixture"
cat > "$target/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>CFBundleDevelopmentRegion</key><string>en</string>
	<key>CFBundleExecutable</key><string>HeliosFixture</string>
	<key>CFBundleIdentifier</key><string>$id</string>
	<key>CFBundleInfoDictionaryVersion</key><string>6.0</string>
	<key>CFBundleName</key><string>HeliosFixture</string>
	<key>CFBundlePackageType</key><string>APPL</string>
	<key>CFBundleShortVersionString</key><string>0</string>
	<key>CFBundleVersion</key><string>0</string>
	<key>LSMinimumSystemVersion</key><string>$system</string>
	<key>NSHighResolutionCapable</key><true/>
	<key>NSPrincipalClass</key><string>NSApplication</string>
</dict>
</plist>
PLIST

# The same signature as Helios has, so that macOS keeps what was allowed for this app.
support="$HOME/Library/Application Support/Helios"
keychain="$HOME/Library/Keychains/helios-signing.keychain-db"
if [ -f "$support/no-signing-identity" ]; then
  identity=(--sign -)
else
  ./make-signing-identity.sh > /dev/null
  security unlock-keychain -p "$(cat "$support/signing.pass")" "$keychain"
  identity=(--keychain "$keychain" --sign "Helios Local Signing")
fi
said=$(codesign --force --options runtime --timestamp=none --identifier "$id" "${identity[@]}" "$target" 2>&1) || { echo "$said" >&2; exit 1; }
codesign --verify --strict "$target"
echo "$target"
