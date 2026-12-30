#!/bin/bash
# Tests make-signing-identity.sh with keychains and folders of its own. The real ones are not touched.
set -uo pipefail
script="$(cd "$(dirname "$0")/../.." && pwd)/make-signing-identity.sh"
work=$(mktemp -d "${TMPDIR:-/tmp}/signing-test.XXXXXX")
export HELIOS_SIGNING_KEYCHAIN="$work/local.keychain-db" HELIOS_RELEASE_KEYCHAIN="$work/release.keychain-db" HELIOS_SUPPORT="$work/support"
before=$(security list-keychains -d user)
trap 'security delete-keychain "$HELIOS_SIGNING_KEYCHAIN" 2>/dev/null; security delete-keychain "$HELIOS_RELEASE_KEYCHAIN" 2>/dev/null; rm -rf "$work"' EXIT
passed=0; failed=0
check() { if [ "$2" = "$3" ]; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED: $1: got '$2', wanted '$3'"; fi; }
sign() { codesign --force --keychain "$1" --sign "$2" --timestamp=none "$work/tool" 2>&1; }
requirement() { codesign -d -r- "$work/tool" 2>&1 | sed -n 's/^designated => //p'; }

bash "$script" > /dev/null; check "makes the identity" "$?" 0
check "only you can read its password" "$(stat -f %Lp "$HELIOS_SUPPORT/signing.pass")" 600
check "the password is random" "$(wc -c < "$HELIOS_SUPPORT/signing.pass" | tr -d ' ')" 64

cp /usr/bin/true "$work/tool"; sign "$HELIOS_SIGNING_KEYCHAIN" "Helios Local Signing" > /dev/null; first=$(requirement)
cp /usr/bin/false "$work/tool"; sign "$HELIOS_SIGNING_KEYCHAIN" "Helios Local Signing" > /dev/null; second=$(requirement)
check "two different programs get the same certificate" "${first##*certificate}" "${second##*certificate}"
check "and it names the certificate, not the code" "$(grep -c 'leaf = H"' <<< "$first")" 1

bash "$script" > /dev/null; cp /usr/bin/true "$work/tool"; sign "$HELIOS_SIGNING_KEYCHAIN" "Helios Local Signing" > /dev/null
check "running it again keeps the identity" "$(requirement)" "$first"

security create-keychain -p test "$HELIOS_RELEASE_KEYCHAIN"; security unlock-keychain -p test "$HELIOS_RELEASE_KEYCHAIN"
bash "$script" --release > /dev/null; check "makes the release identity" "$?" 0
check "the release identity is another one" "$(security find-identity -p codesigning "$HELIOS_RELEASE_KEYCHAIN" | grep -c '"Helios Release"')" 1

bash "$script" --remove > /dev/null
check "remove deletes key and password, and builds know it" "$(ls "$HELIOS_SUPPORT"; ls "$work" | grep -c '^local')" "no-signing-identity
0"
check "your list of keychains is unchanged" "$(security list-keychains -d user)" "$before"
echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
