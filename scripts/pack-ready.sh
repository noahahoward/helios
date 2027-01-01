#!/bin/bash
# Packs a built Helios as the ready-made app of a release. Publishes nothing.
#
#   scripts/pack-ready.sh <Helios.app> <folder>
#
# Makes Helios-mac.zip and Helios-mac.txt with its version, its note and its checksum. install.sh and update.sh take both from the latest
# release. It carries no certificate: the Mac it comes to signs it with its own, see sign-here.sh.
set -euo pipefail
app=${1:-}; out=${2:-}
[ -d "$app/Contents" ] && [ -n "$out" ] || { sed -n '2,7s/^# \{0,1\}//p' "$0" >&2; exit 64; }
root=$(cd "$(dirname "$0")/.." && pwd)
"$root/scripts/check-app.sh" "$app" > /dev/null || { echo "So it is not packed." >&2; exit 1; }   # no tests and no tools of ours
work=$(mktemp -d "${TMPDIR:-/tmp}/helios-pack.XXXXXX"); trap 'rm -rf "$work"' EXIT
ditto "$app" "$work/Helios.app"
plist="$work/Helios.app/Contents/Info.plist"
/usr/libexec/PlistBuddy -c 'Add HeliosReadyMade bool true' "$plist" 2>/dev/null || /usr/libexec/PlistBuddy -c 'Set HeliosReadyMade true' "$plist"
commit=$(/usr/libexec/PlistBuddy -c 'Print HeliosSourceCommit' "$plist"); version=$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$plist")
case "$commit" in *-changed) [ -n "${HELIOS_PACK_ANYWAY:-}" ] || { echo "This was built from files that are not committed." >&2; exit 1; } ;; esac
for one in "$work/Helios.app/Contents/Helpers/"* "$work/Helios.app"; do
  said=$(codesign --force --timestamp=none --preserve-metadata=identifier,entitlements,flags --sign - "$one" 2>&1) || { echo "$said" >&2; exit 1; }
done
codesign --verify --strict --deep "$work/Helios.app"
# Nobody has to know who has built it.
if grep -rlaF -e "$HOME" -e "$(id -un)" "$work/Helios.app" >&2; then echo "It contains the name of your user, see above." >&2; exit 1; fi
mkdir -p "$out"; rm -f "$out/Helios-mac.zip" "$out/Helios-mac.txt"
ditto -c -k --norsrc --noextattr --keepParent "$work/Helios.app" "$out/Helios-mac.zip"
note=$(sed '/<!--/,/-->/d' "$root/UPDATE-NOTE.md" | grep -vE '^[[:space:]]*(#|$)' | tr '\n' ' ' | tr -s ' ' | sed 's/^ //; s/ $//')
printf 'version %s\nnote %s\nsha256 %s\n' "$version" "$note" "$(shasum -a 256 "$out/Helios-mac.zip" | cut -d' ' -f1)" > "$out/Helios-mac.txt"
echo "Helios $version ($commit) is packed: $(du -h "$out/Helios-mac.zip" | cut -f1 | tr -d ' ')"
