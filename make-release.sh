#!/bin/bash
# Makes the disk image of a release in releases/, with its checksum. Publishes nothing: that is done by hand.
#
#   HELIOS_HEAVY_OK="who agreed, when" ./make-release.sh
#
# Needs a clean tree and the release key (./make-signing-identity.sh --release, once). Runs all tests, which load a model,
# builds, signs, packs, and then looks at a copy as if it had been downloaded. See docs/release-checklist.md.
#
# For trying this script there are HELIOS_RELEASE_IDENTITY, HELIOS_RELEASE_KEYCHAIN, HELIOS_TESTS and HELIOS_BUILD. Whatever
# was made with one of them is called "-test" and is not for anybody.
set -euo pipefail

first_open_steps() {                         # first_open_steps <README>: the part under its heading, as plain text
  echo "Drag Helios into Applications. Then, the first time:"
  echo
  sed -n '/^### The first time you open it/,/^To check your download/p' "$1" | sed -n '/^macOS will say/,$p' | sed '$d' | sed 's/\*\*//g'
}

say() { printf '› %s\n' "$1"; }
die() { printf '✗ %s\n' "$1" >&2; exit 1; }
cd "$(dirname "$0")"

name=${HELIOS_RELEASE_IDENTITY:-Helios Release}
keychain=${HELIOS_RELEASE_KEYCHAIN:-$HOME/Library/Keychains/login.keychain-db}
test_mark=""
[ -z "${HELIOS_RELEASE_IDENTITY:-}${HELIOS_RELEASE_KEYCHAIN:-}${HELIOS_TESTS:-}${HELIOS_BUILD:-}" ] || test_mark="-test"
[ -z "$test_mark" ] || echo "NOT A RELEASE: something was replaced for trying this script." >&2

# What can be seen at once comes before the hour of tests. No -v: a certificate of one's own is never "valid" to macOS.
security find-identity -p codesigning "$keychain" 2>/dev/null | grep -q "\"$name\"" ||
  die "There is no \"$name\" to sign with. The owner makes it once: ./make-signing-identity.sh --release"
[ -z "$(git status --porcelain)" ] || die "The tree is not clean. Commit or remove what is new or changed."
version=$(awk -F' = ' '/^MARKETING_VERSION/ { print $2 }' Config/Version.xcconfig)
out=releases
dmg="$out/Helios-$version$test_mark.dmg"
[ ! -e "$dmg" ] || die "$dmg is already there. Move it away first."

say "testing…"
if [ -n "${HELIOS_TESTS:-}" ]; then "$HELIOS_TESTS"; else ./test.sh --full; fi || die "The tests failed."

work=$(mktemp -d "${TMPDIR:-/tmp}/helios-release.XXXXXX")
mounted=""
tidy() {
  if [ -n "$mounted" ]; then hdiutil detach "$work/mounted" -quiet || hdiutil detach "$work/mounted" -force -quiet || true; fi
  rm -rf "$work"
}
trap tidy EXIT
trap 'exit 130' INT TERM HUP

# The keychain for local builds, which stands in when trying this, may be locked since the last start of the Mac.
if [[ "$keychain" == */helios-signing.keychain-db ]]; then
  security unlock-keychain -p "$(cat "$HOME/Library/Application Support/Helios/signing.pass")" "$keychain"
fi
say "building…"
app="$work/image/Helios.app"
if [ -n "${HELIOS_BUILD:-}" ]; then
  "$HELIOS_BUILD" "$work/image"
else
  HELIOS_OUT="$work/image" HELIOS_SIGN_IDENTITY="$name" HELIOS_SIGN_KEYCHAIN="$keychain" ./build-mac.sh release
fi
[ -z "$(git status --porcelain)" ] || die "The build changed the tree. Commit what it changed and start again."

signed_well() {                              # signed_well <app>
  codesign --verify --strict --deep "$1" || die "$1 is not signed properly."
  # macOS knows Helios again after an update only if the signature names a certificate and not one build.
  codesign -d -r- "$1" 2>/dev/null | grep -q 'certificate' || die "$1 is not signed with a certificate: every update would lose its permissions."
  [ "$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$1/Contents/Info.plist")" = "$version" ] || die "$1 is not version $version."
}
signed_well "$app"
scripts/check-app.sh "$app" > /dev/null || die "This app holds more than a user needs, see above."
[ -f App/update-signers ] ||
  echo "Note: there is no App/update-signers, so this release takes updates without a signature. See docs/release-checklist.md." >&2

say "packing…"
ln -s /Applications "$work/image/Applications"
first_open_steps README.md > "$work/image/How to open Helios.txt"
mkdir -p "$out"
hdiutil create -quiet -volname "Helios $version" -srcfolder "$work/image" -fs HFS+ -format UDZO "$work/Helios.dmg"

# A copy with the mark a browser puts on downloads, opened without a window.
say "looking at a downloaded copy…"
cp "$work/Helios.dmg" "$work/downloaded.dmg"
mark="0081;$(printf '%x' "$(date +%s)");Safari;"
xattr -w com.apple.quarantine "$mark" "$work/downloaded.dmg"
mkdir "$work/mounted" "$work/copied"
hdiutil attach -quiet -nobrowse -readonly -noautoopen -mountpoint "$work/mounted" "$work/downloaded.dmg"
mounted=1
[ -L "$work/mounted/Applications" ] && [ -s "$work/mounted/How to open Helios.txt" ] || die "The image lacks the link or the steps."
ditto "$work/mounted/Helios.app" "$work/copied/Helios.app"
xattr -r -w com.apple.quarantine "$mark" "$work/copied/Helios.app"
signed_well "$work/copied/Helios.app"
# macOS is meant to refuse it, since Apple has not seen it. "Damaged" would be another matter, with no way to open it.
verdict=$(spctl --assess --type execute -vv "$work/copied/Helios.app" 2>&1) || true
! grep -qiE 'invalid|damaged|modified|obsolete' <<< "$verdict" || die "macOS would call the download broken: $verdict"

mv "$work/Helios.dmg" "$dmg"
(cd "$out" && shasum -a 256 "${dmg#"$out"/}" > "${dmg#"$out"/}.sha256")
echo
echo "$dmg ($(du -h "$dmg" | cut -f1 | tr -d ' ')), commit $(git rev-parse --short HEAD)"
cat "$dmg.sha256"
[ -z "$test_mark" ] || echo "NOT A RELEASE: something was replaced for trying this script." >&2
