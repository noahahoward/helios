#!/bin/bash
# Fails if Helios itself could reach the internet. Only the downloader may, and only after a click, and the program that talks to
# a server the user has entered under Advanced.
#
#   scripts/check-offline.sh [app] [folder with the sources]     the installed app and this repository if nothing is given
#
# Looks at every program inside the app and at the sources. Left out: the downloaders (helios-download, the older xpc), helios-connect, and the engines, which contain
# network code but run in a sandbox without a network (tested in SandboxProfileTests).
set -uo pipefail
cd "$(dirname "$0")/.."
app=${1:-$HOME/Applications/Helios.app}
sources=${2:-.}
[ -d "$app/Contents/MacOS" ] || { echo "check-offline: $app is no app" >&2; exit 2; }

calls='URLSession|NSURLConnection|NSURLDownload|CFSocketCreateWithNative|SocketToHost|NWConnection|nw_connection_create|CFHTTPMessage|CFReadStreamCreateForHTTP|_getaddrinfo|_gethostbyname|CFHostCreate'
libraries='Network\.framework|CFNetwork\.framework|WebKit\.framework|libcurl|libnetwork'
found=""

programs=$(find "$app/Contents" -type f -perm +111 -not -path '*/HeliosDownloader.xpc/*' -not -name 'llama-*' -not -name helios-download -not -name helios-connect)
[ -n "$programs" ] || { echo "check-offline: no program in $app" >&2; exit 2; }
while IFS= read -r program; do
  file -b "$program" | grep -q Mach-O || continue
  symbols=$(nm -u "$program" 2>/dev/null) && linked=$(otool -L "$program") || { echo "check-offline: cannot read $program" >&2; exit 2; }
  hits=$(grep -E "$calls" <<< "$symbols"; tail -n +2 <<< "$linked" | grep -E "$libraries")
  [ -z "$hits" ] || found+="$(basename "$program") uses: $(tr -s ' \n\t' ' ' <<< "$hits")"$'\n'
done <<< "$programs"

folders=()
for folder in App Guard Packages/HeliosKit/Sources; do [ -d "$sources/$folder" ] && folders+=("$sources/$folder"); done
[ ${#folders[@]} -gt 0 ] || { echo "check-offline: no sources in $sources" >&2; exit 2; }
found+=$(grep -rnE '^ *(@[a-zA-Z_]+ +)*import +(Network|WebKit|CFNetwork)\b|\bAF_INET6?\b|\bURLSession\b' "${folders[@]}" --include='*.swift' --include='*.c' --include='*.h' --include='*.m')

if [ -n "$found" ]; then echo "Helios must not be able to go online by itself:"; echo "$found"; exit 1; fi
echo "Helios itself cannot go online."
