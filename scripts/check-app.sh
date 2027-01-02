#!/bin/bash
# Whether a built Helios holds only what a user needs: no tests, no practice pages, no tools of ours. Changes nothing.
#
#   scripts/check-app.sh <Helios.app>
#
# Every file has to be on the list below, and no program may hold a word that only the tests have. pack-ready.sh and make-release.sh ask this first, so
# what does not pass can neither be packed nor released. Whoever adds a file to the app adds it here, with a reason for the user to have it.
set -uo pipefail
app=${1:-}
[ -d "$app/Contents" ] || { sed -n '2,7s/^# \{0,1\}//p' "$0" >&2; exit 64; }
bad=0
# The app, its helpers, its pictures, the texts of licences, the game it plays by itself, and what installs, updates and removes it.
allowed='^Contents/(Info\.plist|PkgInfo|_CodeSignature/CodeResources|MacOS/Helios|Helpers/(helios-download|helios-connect|helios-guard|llama-server)|Resources/(AppIcon\.icns|Assets\.car|engine-support\.json|update-signers|(uninstall|update|sign-here|make-signing-identity)\.sh|Play/2048\.html|ThirdParty/[A-Za-z0-9._-]+\.txt))$'
while IFS= read -r file; do
  [[ "$file" =~ $allowed ]] || { echo "It holds a file that no user needs: $file" >&2; bad=1; }
done < <(cd "$app" && find Contents ! -type d | sort)
# Without it, every later update would be taken without a signature.
if [ -f "$(dirname "$0")/../App/update-signers" ] && [ ! -f "$app/Contents/Resources/update-signers" ]; then
  echo "App/update-signers is not in it, so its updates would not be checked." >&2; bad=1
fi
# Only debug builds have these.
tests='HELIOS_LAB|HELIOS_REPLAY|HELIOS_MICROPHONE|HELIOS_KEPT_PAGES|REPLAYED: |KEPT PAGES: |SELF FRESH|HELIOS_TRIAL_SECONDS|helios-trial-|helios-drag-|helios --trial|helios --mac|helios-fixture|safe-password|kinds:'
for program in "$app/Contents/MacOS/"* "$app/Contents/Helpers/"*; do
  [ -f "$program" ] || continue
  found=$(LC_ALL=C grep -aoE -- "$tests" "$program" | sort -u | tr '\n' ' ')
  [ -z "$found" ] || { echo "$(basename "$program") holds code of the tests: $found" >&2; bad=1; }
done
[ "$bad" = 0 ] && echo "Only what a user needs is in it."
exit "$bad"
