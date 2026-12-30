#!/bin/bash
# Runs one heavy job at a time on this Mac, and only after somebody said yes to it.
#
#   scripts/heavy.sh --what "build the engine" --mem 8 --disk 5 --minutes 10 --ok "owner, 14:05" -- command args…
#
# --mem and --disk are what the job needs, in GB (1 GB = 1,000,000,000 bytes).
# Exit: 64 wrong use, 75 refused, otherwise the exit code of the command.
set -uo pipefail

usage() { sed -n '2,8s/^# \{0,1\}//p' "$0" >&2; exit 64; }
refuse() { echo "Refused: $1" >&2; exit 75; }

what=""; mem=""; disk=""; minutes=""; ok=""
while [ $# -gt 0 ]; do
  [ "$1" = "--" ] && { shift; break; }
  [ $# -ge 2 ] || usage
  case "$1" in
    --what) what=$2 ;;
    --mem) mem=$2 ;;
    --disk) disk=$2 ;;
    --minutes) minutes=$2 ;;
    --ok) ok=$2 ;;
    *) usage ;;
  esac
  shift 2
done
[ $# -gt 0 ] && [ -n "$what" ] || usage
for number in "$mem" "$disk" "$minutes"; do [[ "$number" =~ ^[0-9]+$ ]] || usage; done

[ -n "$ok" ] || refuse "Ask first. See CLAUDE.local.md"

free_memory=$(vm_stat | awk -v total="$(sysctl -n hw.memsize)" '
  /page size of/                 { for (i = 1; i <= NF; i++) if ($i == "of") page = $(i + 1) }
  /^Pages wired down/            { used += $NF }
  /^Anonymous pages/             { used += $NF }
  /^Pages occupied by compressor/ { used += $NF }
  /^Pages purgeable/             { used -= $NF }
  END { printf "%d", (total - used * page) / 1e9 }')
[ "$free_memory" -ge $((mem + 8)) ] || refuse "$what needs $mem GB of memory and 8 GB to spare. $free_memory GB is free."

free_disk=$(df -k /System/Volumes/Data | awk 'NR == 2 { printf "%d", $4 * 1024 / 1e9 }')
[ "$free_disk" -ge $((disk + 50)) ] || refuse "$what needs $disk GB of disk and 50 GB to spare. $free_disk GB is free."

dir=${HEAVY_DIR:-$(cd "$(dirname "$0")/.." && pwd)/.heavy}
mkdir -p "$dir"
if ! (set -o noclobber; echo $$ > "$dir/lock") 2>/dev/null; then
  holder=$(cat "$dir/lock" 2>/dev/null)
  if [ -n "$holder" ] && kill -0 "$holder" 2>/dev/null; then refuse "another heavy job is running (process $holder)."; fi
  echo $$ > "$dir/lock"
fi

log() { printf '%s\t%s\t%s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$1" "$what" >> "$dir/log"; }
child=""
finish() {                      # ends the job, and also what a finished job left running
  if [ -n "$child" ] && kill -0 -- "-$child" 2>/dev/null; then
    kill -TERM -- "-$child" 2>/dev/null
    for _ in $(seq 100); do kill -0 -- "-$child" 2>/dev/null || break; sleep 0.1; done
    kill -KILL -- "-$child" 2>/dev/null
    log "ended what was still running"
  fi
  rm -f "$dir/lock"
}
trap finish EXIT
trap 'log "ended early"; exit 143' TERM INT HUP

log "start (memory $mem GB, disk $disk GB, about $minutes min, agreed by: $ok)"
began=$SECONDS
set -m                          # the job gets a process group of its own, so all of it can be ended
"$@" &
child=$!
set +m
wait "$child"; code=$?
log "end (code $code, $((SECONDS - began)) s)"
exit "$code"
