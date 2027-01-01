#!/bin/bash
# Builds Helios, signs it and puts it into ~/Applications.
#
#   ./build-mac.sh [debug|release]     debug if nothing is given
#
# HELIOS_OUT=<folder> puts the app there instead. HELIOS_SIGN_IDENTITY and HELIOS_SIGN_KEYCHAIN sign with another certificate. With HELIOS_PROGRESS=1 it says how far it is (update.sh wants that). Needs Rust (rustup) and Xcode for the icon and the signature.
set -euo pipefail
cd "$(dirname "$0")"

kind=${1:-debug}
case "$kind" in
  debug) flags=() ;;
  release) flags=(--release) ;;
  *) sed -n '2,6s/^# \{0,1\}//p' "$0" >&2; exit 64 ;;
esac
id=io.github.noahahoward.helios
folder=${HELIOS_OUT:-$HOME/Applications}
target="$folder/Helios.app"
if [ -e "$target" ]; then
  there=$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$target/Contents/Info.plist" 2>/dev/null) || there="unknown"
  [ "$there" = "$id" ] || { echo "$target is another app ($there). Move it away first." >&2; exit 1; }
fi
command -v cargo > /dev/null || PATH="$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH"
system=$(awk -F' = ' '/^MACOSX_DEPLOYMENT_TARGET/ { print $2 }' Config/Shared.xcconfig)
version=$(awk -F' = ' '/^MARKETING_VERSION/ { print $2 }' Config/Version.xcconfig)
commit=$(git rev-parse --short HEAD)
[ -z "$(git status --porcelain)" ] || commit="$commit-changed"
# Rust writes the place of every source file into the program. Without this the builder's name would be in every download.
export RUSTFLAGS="--remap-path-prefix=$HOME=home --remap-path-prefix=$PWD=helios --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}/registry/src=crates"
quiet=(--quiet)
[ -z "${HELIOS_PROGRESS:-}" ] || { quiet=(); export CARGO_TERM_PROGRESS_WHEN=always CARGO_TERM_PROGRESS_WIDTH=80 CARGO_TERM_COLOR=never; }
MACOSX_DEPLOYMENT_TARGET=$system cargo build ${quiet[@]+"${quiet[@]}"} --locked --jobs "${HELIOS_JOBS:-6}" -p helios -p helios-guard -p helios-download -p helios-connect ${flags[@]+"${flags[@]}"}
Engines/build.sh check main > /dev/null
scripts/third-party.sh > /dev/null

# Everything below works on a copy, so an interrupted run never leaves a half-made app behind.
staged=target/staged/Helios.app
rm -rf target/staged; mkdir -p "$staged/Contents/MacOS" "$staged/Contents/Resources"
cp "target/$kind/helios" "$staged/Contents/MacOS/Helios"
mkdir "$staged/Contents/Helpers"
for helper in helios-guard helios-download helios-connect; do cp "target/$kind/$helper" "$staged/Contents/Helpers/$helper"; done
strip -S "$staged/Contents/MacOS/Helios" "$staged/Contents/Helpers/"*          # the table for debuggers names every build file
cp Engines/out/llama-server "$staged/Contents/Helpers/llama-server"
cp -R App/Resources/ThirdParty "$staged/Contents/Resources/ThirdParty"
mkdir "$staged/Contents/Resources/Play"; cp Lab/web/2048.html "$staged/Contents/Resources/Play/"   # for playing without the internet
cp Engines/out/engine-support.json update.sh uninstall.sh make-signing-identity.sh scripts/sign-here.sh "$staged/Contents/Resources/"   # what an update needs, see there, and the way out
[ ! -f App/update-signers ] || cp App/update-signers "$staged/Contents/Resources/"   # with it, updates have to be signed
# Full paths: the tool goes on running and remembers the folder from which it was called first.
said=$(xcrun actool "$PWD/App/AppIcon.icon" --compile "$PWD/$staged/Contents/Resources" --app-icon AppIcon --platform macosx \
  --minimum-deployment-target "$system" --output-partial-info-plist "$PWD/target/staged/icon.plist" 2>&1) || { echo "$said" >&2; exit 1; }
sed -e "s/\$(EXECUTABLE_NAME)/Helios/" -e "s/\$(PRODUCT_BUNDLE_IDENTIFIER)/$id/" -e "s/\$(MARKETING_VERSION)/$version/" \
  -e "s/\$(CURRENT_PROJECT_VERSION)/$(git rev-list --count HEAD)/" -e "s/\$(HELIOS_SOURCE_COMMIT)/$commit/" \
  -e "s/\$(MACOSX_DEPLOYMENT_TARGET)/$system/" App/Info.plist > "$staged/Contents/Info.plist"
/usr/libexec/PlistBuddy -c "Merge target/staged/icon.plist" "$staged/Contents/Info.plist"
! grep -q '\$(' "$staged/Contents/Info.plist" || { echo "Info.plist has an open place:" >&2; grep '\$(' "$staged/Contents/Info.plist" >&2; exit 1; }

support="$HOME/Library/Application Support/Helios"
keychain="$HOME/Library/Keychains/helios-signing.keychain-db"
if [ -n "${HELIOS_SIGN_IDENTITY:-}" ]; then             # make-release.sh names its own
  identity=(--keychain "${HELIOS_SIGN_KEYCHAIN:?}" --sign "$HELIOS_SIGN_IDENTITY")
elif [ -f "$support/no-signing-identity" ]; then
  identity=(--sign -)
  echo "Signing without a certificate: macOS will forget Helios' permissions with every build."
else
  ./make-signing-identity.sh > /dev/null
  security unlock-keychain -p "$(cat "$support/signing.pass")" "$keychain"
  identity=(--keychain "$keychain" --sign "Helios Local Signing")
fi
# From the inside out: signing the app seals what is in it.
for helper in "$staged/Contents/Helpers/"*; do
  said=$(codesign --force --options runtime --timestamp=none "${identity[@]}" "$helper" 2>&1) || { echo "$said" >&2; exit 1; }
done
said=$(codesign --force --options runtime --timestamp=none --identifier "$id" --entitlements App/Helios.entitlements "${identity[@]}" "$staged" 2>&1) \
  || { echo "$said" >&2; exit 1; }
codesign --verify --strict --deep "$staged"
if grep -rlaF "$HOME" "$staged" >&2; then echo "The app contains the path of your home folder, see above." >&2; exit 1; fi
scripts/check-offline.sh "$staged" > /dev/null

mkdir -p "$folder"
if pkill -TERM -f "^$target/Contents/MacOS/Helios"; then
  for _ in $(seq 50); do pgrep -f "^$target/Contents/MacOS/Helios" > /dev/null || break; sleep 0.1; done
fi
rm -rf "$target"
mv "$staged" "$target"
rm -rf target/staged
echo "$target: Helios $version ($kind, $commit)"
