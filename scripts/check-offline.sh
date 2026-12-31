#!/bin/bash
# Fails if Helios itself could reach the internet. Only the downloader may, and only after a click, and the program that talks to
# a server the user has entered under Advanced.
#
#   scripts/check-offline.sh [app]     the installed app if none is given
#
# Looks at every program inside the app; the sources are for `cargo xtask check`. Left out: helios-download, helios-connect, and the
# engines, which contain network code but run in a sandbox without a network (tested in crates/helios-mac/tests/cages.rs).
set -uo pipefail
app=${1:-$HOME/Applications/Helios.app}
[ -d "$app/Contents/MacOS" ] || { echo "check-offline: $app is no app" >&2; exit 2; }

calls='URLSession|NSURLConnection|NSURLDownload|CFSocketCreateWithNative|SocketToHost|NWConnection|nw_connection_create|CFHTTPMessage|CFReadStreamCreateForHTTP|_getaddrinfo|_gethostbyname|CFHostCreate'
libraries='Network\.framework|CFNetwork\.framework|WebKit\.framework|libcurl|libnetwork'
found=""

programs=$(find "$app/Contents" -type f -perm +111 -not -name 'llama-*' -not -name helios-download -not -name helios-connect)
[ -n "$programs" ] || { echo "check-offline: no program in $app" >&2; exit 2; }
while IFS= read -r program; do
  file -b "$program" | grep -q Mach-O || continue
  symbols=$(nm -u "$program" 2>/dev/null) && linked=$(otool -L "$program") || { echo "check-offline: cannot read $program" >&2; exit 2; }
  hits=$(grep -E "$calls" <<< "$symbols"; tail -n +2 <<< "$linked" | grep -E "$libraries")
  [ -z "$hits" ] || found+="$(basename "$program") uses: $(tr -s ' \n\t' ' ' <<< "$hits")"$'\n'
done <<< "$programs"

if [ -n "$found" ]; then echo "Helios must not be able to go online by itself:"; echo "$found"; exit 1; fi
echo "Helios itself cannot go online."
