#!/bin/bash
# Signs the newest commit as a version Helios may update to. Only the owner has the key.
#
#   ./sign-release.sh ~/.ssh/helios-release        the private key; ssh-keygen asks for its passphrase
#
# Writes signed/version and signed/version.sig. Commit both, then push. It commits and pushes nothing itself.
set -euo pipefail

die() { printf '✗ %s\n' "$1" >&2; exit 1; }
[ $# -eq 1 ] && [ -f "$1" ] || { sed -n '2,6s/^# \{0,1\}//p' "$0" >&2; exit 64; }
key="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
cd "$(dirname "$0")"

[ -z "$(git status --porcelain)" ] || die "The tree is not clean. Commit the release first."
git cat-file -e HEAD:App/update-signers 2>/dev/null || die "App/update-signers is not in this commit. See docs/release-checklist.md."
version=$(git show HEAD:Config/Version.xcconfig | sed -nE 's/^MARKETING_VERSION = ([0-9]+\.[0-9]+\.[0-9]+)$/\1/p')
[ -n "$version" ] || die "Config/Version.xcconfig names no version."
commit=$(git rev-parse HEAD)

folder=$(mktemp -d "${TMPDIR:-/tmp}/helios-sign.XXXXXX")
trap 'rm -rf "$folder"' EXIT
printf 'version %s\ncommit %s\n' "$version" "$commit" > "$folder/version"
ssh-keygen -q -Y sign -f "$key" -n helios-update "$folder/version" > /dev/null || die "It was not signed."
# The same look that every installed Helios will take, so a wrong key is noticed here and not by them.
git show HEAD:App/update-signers > "$folder/signers"
ssh-keygen -Y verify -f "$folder/signers" -I helios -n helios-update -s "$folder/version.sig" < "$folder/version" > /dev/null 2>&1 ||
  die "This is not the key named in App/update-signers. Nothing was written."
mkdir -p signed
cp "$folder/version" "$folder/version.sig" signed/
echo "Signed version $version, commit ${commit:0:7}. Now:"
echo "  git add signed && git commit -m \"signature of $version\""
