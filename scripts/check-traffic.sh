#!/bin/bash
# Watches a Helios that runs and lists every internet connection of it and of the programs it has started, until it ends.
#
#   scripts/check-traffic.sh [app]     the installed app if none is given; Ctrl-C ends it too
#
# Fails if anything but the downloader, the search and the program for outside models was online. Browser windows are left out:
# pages are loaded there because the user wants them. First it looks at a connection it makes itself, so that an empty list means
# something. scripts/check-offline.sh looks at what the programs could do, this one at what they do.
set -uo pipefail
app=${1:-$HOME/Applications/Helios.app}
online() { lsof -nP -i -a -p "$1" 2> /dev/null | awk 'NR > 1 { print $1, $8, $9 }' | grep -v -E '(127\.0\.0\.1|\[::1\]):[0-9]+$'; }

curl -s --limit-rate 1k -m 4 -o /dev/null https://github.com/ & own=$!
sleep 1.5; seen=$(online $own); kill $own 2> /dev/null; wait $own 2> /dev/null
[ -n "$seen" ] || { echo "check-traffic: does not see its own connection. Is there an internet connection?" >&2; exit 2; }

# The process and all below it, without browsers and what those start.
family() {
  local child
  case "$(ps -o comm= -p "$1")" in "" | *Chrom* | *Browser* | *Edge* | *Vivaldi* | *Opera* | *Arc.app* | *Dia.app*) return ;; esac
  echo "$1"
  for child in $(pgrep -P "$1"); do family "$child"; done
}
looks=0; list=$(mktemp); is_over=""
trap 'is_over=yes' INT
while [ -z "$is_over" ] && main=$(pgrep -f "^$app/Contents/MacOS/Helios" | head -1) && [ -n "$main" ]; do
  looks=$((looks + 1))
  for one in $(family "$main"); do
    program=$(ps -o comm= -p "$one") && online "$one" | sed "s|^|$(basename "$program"): |" >> "$list"
  done
  sleep 0.3
done
[ "$looks" -gt 0 ] || { rm -f "$list"; echo "check-traffic: $app does not run" >&2; exit 2; }
sort "$list" | uniq -c
wrong=$(grep -v -E '^(helios-download|helios-connect|[Pp]ython[0-9.]*): ' "$list" | head -1); rm -f "$list"
[ -z "$wrong" ] || { echo "Something was online that must not be."; exit 1; }
echo "$looks looks: nothing of Helios was online that must not be."
