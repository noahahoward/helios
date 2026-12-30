#!/bin/bash
# Makes the certificate Helios is signed with, so that macOS keeps its permissions across updates.
#
#   ./make-signing-identity.sh             for builds on this Mac. build-app.sh runs it by itself the first time
#   ./make-signing-identity.sh --release   for the disk image. Only the owner, once. Keep a backup of the key
#   ./make-signing-identity.sh --remove    deletes the one for this Mac; builds then sign without it
#
# WHY. Without a certificate the signature is only a hash of the code. Every build is then a new program to macOS, which
# forgets what Helios was allowed to do while System Settings still shows the switch on. A signature made with a
# certificate names the certificate instead, and that stays the same from build to build.
#
# WHAT IT DOES. It makes a self-signed certificate with its key. The one for this Mac goes into a keychain of its own,
# ~/Library/Keychains/helios-signing.keychain-db; the login keychain is not touched and nothing needs your password.
# The keychain's password is random and lies in ~/Library/Application Support/Helios/signing.pass, which only you can
# read. The one for releases goes into the login keychain. No trust settings are changed, and neither certificate proves
# anything to anybody else.
#
# THE TRADE-OFF, STATED PLAINLY. Helios can press buttons and type in the apps you allow. Whoever holds this key can sign
# another program as Helios, and macOS would give that program the same permissions. A program that already runs as you
# can read the password file, so this keeps out other users and sandboxed apps, not everything. Two things keep the
# damage small: allow Helios only the apps you want help with, and remove the identity if you would rather approve
# Helios again after every update.
#
# Adapted from Anode, by the same owner.
set -euo pipefail

local_name="Helios Local Signing"
local_keychain=${HELIOS_SIGNING_KEYCHAIN:-$HOME/Library/Keychains/helios-signing.keychain-db}
release_name="Helios Release"
release_keychain=${HELIOS_RELEASE_KEYCHAIN:-$HOME/Library/Keychains/login.keychain-db}
support=${HELIOS_SUPPORT:-$HOME/Library/Application Support/Helios}
password_file="$support/signing.pass"
declined="$support/no-signing-identity"      # written by --remove, so that no build makes the identity again
# The system's own openssl, by its path: a newer one from Homebrew writes files that "security import" cannot read.
openssl=/usr/bin/openssl

has() { security find-identity -p codesigning "$2" 2>/dev/null | grep -q "\"$1\""; }

make_certificate() {                         # make_certificate <name> <days> <folder> <password for the file>
  cat > "$3/openssl.cnf" <<CNF
[req]
distinguished_name = dn
x509_extensions = ext
prompt = no
[dn]
CN = $1
[ext]
basicConstraints = critical,CA:false
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
CNF
  "$openssl" req -x509 -newkey rsa:2048 -nodes -days "$2" -config "$3/openssl.cnf" -keyout "$3/key" -out "$3/cert" 2>/dev/null
  "$openssl" pkcs12 -export -inkey "$3/key" -in "$3/cert" -out "$3/identity" -passout "pass:$4" 2>/dev/null
}

umask 077
case "${1:-}" in
  --remove)
    security delete-keychain "$local_keychain" 2>/dev/null && echo "Removed $local_keychain" || echo "There was nothing to remove."
    rm -f "$password_file"
    mkdir -p "$support" && : > "$declined"
    echo "Builds now sign without a certificate. Run this script without arguments to turn it back on."
    exit 0 ;;
  --release)
    if has "$release_name" "$release_keychain"; then echo "\"$release_name\" already exists."; exit 0; fi
    folder=$(mktemp -d); trap 'rm -rf "$folder"' EXIT
    password=$("$openssl" rand -hex 32)
    make_certificate "$release_name" 7300 "$folder" "$password"
    security import "$folder/identity" -f pkcs12 -k "$release_keychain" -P "$password" -T /usr/bin/codesign > /dev/null
    has "$release_name" "$release_keychain" || { echo "\"$release_name\" was not created." >&2; exit 1; }
    echo "Created \"$release_name\". Back it up now: in Keychain Access, select it, then File > Export Items…"
    echo "Without it, everyone who uses Helios has to allow it again after the next update." ;;
  "")
    rm -f "$declined"                        # asked for by name: whatever was said before, it is wanted now
    if has "$local_name" "$local_keychain" && [ -s "$password_file" ]; then echo "\"$local_name\" already exists."; exit 0; fi
    security delete-keychain "$local_keychain" 2>/dev/null || rm -f "$local_keychain"
    folder=$(mktemp -d); trap 'rm -rf "$folder"' EXIT
    mkdir -p "$support"
    password=$("$openssl" rand -hex 32)
    printf '%s' "$password" > "$password_file"
    make_certificate "$local_name" 3650 "$folder" "$password"
    security create-keychain -p "$password" "$local_keychain"
    security set-keychain-settings "$local_keychain"           # does not lock itself in the middle of a build
    security unlock-keychain -p "$password" "$local_keychain"
    security import "$folder/identity" -f pkcs12 -k "$local_keychain" -P "$password" -T /usr/bin/codesign > /dev/null
    # Lets codesign use the key without asking.
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$local_keychain" > /dev/null 2>&1
    has "$local_name" "$local_keychain" || { echo "\"$local_name\" was not created." >&2; exit 1; }
    echo "Created \"$local_name\" in $local_keychain" ;;
  *) sed -n '2,6s/^# \{0,1\}//p' "$0" >&2; exit 64 ;;
esac
