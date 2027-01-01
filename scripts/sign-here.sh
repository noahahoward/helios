#!/bin/bash
# Signs a ready-made Helios with the certificate of this Mac, so that macOS keeps its permissions across updates.
#
#   scripts/sign-here.sh <Helios.app>
#
# install.sh and update.sh run the copy that lies in the app they have just fetched, beside make-signing-identity.sh. What is needed for it
# belongs to macOS. Names and rights stay as the release has them, only the signature is a new one.
set -euo pipefail
app=${1:-}; [ -d "$app/Contents" ] || { sed -n '2,5s/^# \{0,1\}//p' "$0" >&2; exit 64; }
here=$(cd "$(dirname "$0")" && pwd)
support=${HELIOS_SUPPORT:-$HOME/Library/Application Support/Helios}
keychain=${HELIOS_SIGNING_KEYCHAIN:-$HOME/Library/Keychains/helios-signing.keychain-db}
[ ! -f "$support/no-signing-identity" ] || exit 0          # the user wants none: it stays as it came
maker="$here/make-signing-identity.sh"; [ -f "$maker" ] || maker="$here/../make-signing-identity.sh"
/bin/bash "$maker" > /dev/null
security unlock-keychain -p "$(cat "$support/signing.pass")" "$keychain"
# From the inside out: signing the app seals what is in it.
for one in "$app/Contents/Helpers/"* "$app"; do
  said=$(codesign --force --timestamp=none --preserve-metadata=identifier,entitlements,flags --keychain "$keychain" --sign "Helios Local Signing" "$one" 2>&1) ||
    { echo "$said" >&2; exit 1; }
done
codesign --verify --strict --deep "$app"
