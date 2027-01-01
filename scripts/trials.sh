#!/bin/bash
# Which trials with a real model are due, and running them. See docs/trials.md.
#
#   scripts/trials.sh affected [BASE]   the cases that the files changed since BASE can affect (default: the last tag)
#   scripts/trials.sh quick [BASE]      runs those
#   scripts/trials.sh full              runs all of them, live and with the model. This is what has to pass before an install
#
# Running needs HELIOS_TRIAL_APP (a debug Helios.app), HELIOS_TRIAL_MODEL, HELIOS_TRIAL_FOLDER (for the reports, outside every repository) and
# HELIOS_HEAVY_OK="who agreed, when". `quick` also takes HELIOS_REPLAY and HELIOS_KEPT_PAGES.
set -uo pipefail
cd "$(dirname "$0")/.."
root=$PWD

usage() { sed -n '2,9s/^# \{0,1\}//p' scripts/trials.sh >&2; exit 64; }
fault() { echo "$1" >&2; exit 64; }

# The names of the cases of a runner: trial.rs for the browser, mac.rs for the apps of the Mac.
cases() { grep -oE 'name: "[a-z0-9-]+"' "crates/helios/src/$1" | cut -d'"' -f2; }
names() { cases trial.rs; cases mac.rs; }

# The parts that a file can affect, separated by spaces.
parts() {
  local pattern wanted rest found=""
  while read -r pattern wanted rest; do
    case "$pattern" in ""|\#*) continue ;; esac
    case "$1" in $pattern) found="$found ${wanted//,/ }" ;; esac
  done < scripts/trials.table
  echo "${found:- all}" | sed 's/^ *//'
}

# The cases for the changes since $1, one on each line.
affected() {
  local base=${1:-} changed file part wanted="safe-" name every
  every=$(names)
  if [ -z "$base" ]; then base=$(git describe --tags --abbrev=0 2>/dev/null) || { echo "no tag yet: everything" >&2; echo "$every"; return; }; fi
  git rev-parse --verify --quiet "$base^{commit}" > /dev/null || fault "$base is no commit"
  changed=$({ git diff --name-only --no-renames "$base"; git ls-files --others --exclude-standard; } | sort -u)
  while IFS= read -r file; do
    [ -n "$file" ] || continue
    for part in $(parts "$file"); do
      case "$part" in
        all) echo "everything, because of $file" >&2; echo "$every"; return ;;
        -) ;;
        @mac) wanted="$wanted $(cases mac.rs | tr '\n' ' ')" ;;
        *) wanted="$wanted $part" ;;
      esac
    done
  done <<< "$changed"
  chosen=""
  for name in $every; do
    for part in $wanted; do case "$name" in *"$part"*) chosen="$chosen $name"; break ;; esac; done
  done
  # The runners take a name for every case that contains it, so those run as well.
  for name in $every; do
    for part in $chosen; do case "$name" in *"$part"*) echo "$name"; break ;; esac; done
  done
}

# Starts one runner with these names (empty: all of its cases) and checks its report against the names that have to pass.
run() {  # run --trial|--mac <folder> <names to hand over> <names that have to pass…>
  local mode=$1 folder=$2 wanted=$3 name lines bad=0 variable
  local words=("$mode" "$HELIOS_TRIAL_MODEL" "$folder") given=(--env "HELIOS_LAB=$root/Lab")
  shift 3
  for variable in HELIOS_REPLAY HELIOS_KEPT_PAGES HELIOS_TRIAL_SECONDS HELIOS_ONE_MODEL HELIOS_KEEP_TURNS; do
    [ -z "${!variable:-}" ] || given+=(--env "$variable=${!variable}")
  done
  [ "$mode" != --trial ] || words+=(1)
  words+=("$wanted")
  mkdir -p "$folder"
  "${TRIALS_HEAVY:-scripts/heavy.sh}" --what "trials $mode" --mem "${HELIOS_TRIAL_MEMORY:-12}" --disk 2 --minutes $(($# / 5 + 2)) --ok "$HELIOS_HEAVY_OK" -- \
    "${TRIALS_OPEN:-open}" -W -n "$HELIOS_TRIAL_APP" "${given[@]}" --args "${words[@]}" || return 1
  [ -f "$folder/report.txt" ] || { echo "no report in $folder" >&2; return 1; }
  cat "$folder/report.txt"
  for name in "$@"; do
    lines=$(grep "^$name " "$folder/report.txt")
    if [ -z "$lines" ]; then
      echo "MISSING $name" >&2; bad=1
    elif echo "$lines" | awk '$2 != "ok" && !($2 == "not" && $3 == "run:")' | grep -q .; then
      echo "NOT PASSED $name" >&2; bad=1
    elif echo "$lines" | grep -q "^$name  *not run:"; then
      left="$left $name"
      [ "$level" != full ] || { echo "NOT RUN $name" >&2; bad=1; }
    fi
  done
  if [ "$level" = full ] && grep -qE '^(REPLAYED|KEPT PAGES):' "$folder/report.txt"; then
    echo "This was no full run, see the end of the report." >&2; bad=1
  fi
  return "$bad"
}

level=${1:-}
case "$level" in
  affected) affected "${2:-}"; exit ;;
  parts) [ $# -eq 2 ] || usage; parts "$2"; exit ;;
  quick) selected=$(affected "${2:-}") || exit ;;
  full) unset HELIOS_REPLAY HELIOS_KEPT_PAGES HELIOS_TRIAL_SECONDS HELIOS_ONE_MODEL HELIOS_KEEP_TURNS; selected=$(names) ;;
  *) usage ;;
esac

for variable in HELIOS_TRIAL_APP HELIOS_TRIAL_MODEL HELIOS_TRIAL_FOLDER HELIOS_HEAVY_OK; do
  [ -n "${!variable:-}" ] || fault "$variable is not set. Running the trials needs an agreed time, see CLAUDE.local.md"
done
for variable in HELIOS_TRIAL_FOLDER HELIOS_REPLAY HELIOS_KEPT_PAGES; do
  there=${!variable:-}
  [ -n "$there" ] || continue
  [[ "$there" = /* ]] || fault "$variable has to be a whole path"
  while [ "$there" != / ]; do
    [ ! -e "$there/.git" ] || fault "$variable lies in a repository. Reports and kept answers must never be committed."
    there=$(dirname "$there")
  done
done

browser=""; mac=""
for name in $selected; do
  if cases trial.rs | grep -qx -- "$name"; then browser="$browser $name"; else mac="$mac $name"; fi
done
stamp="$HELIOS_TRIAL_FOLDER/$(date +%Y%m%d-%H%M%S)-$$"
everything=0
[ "$(echo "$selected" | wc -l)" -ne "$(names | wc -l)" ] || everything=1
failed=0
# What kept pages cannot stand in for.
left=""
# All of them: no names are handed over, so that none can be left out on the way.
hand() { [ "$everything" = 1 ] || echo "$*" | sed 's/^ *//' | tr ' ' ','; }
[ -z "$browser" ] || run --trial "$stamp-browser" "$(hand $browser)" $browser || failed=1
[ -z "$mac" ] || run --mac "$stamp-mac" "$(hand $mac)" $mac || failed=1
if [ "$failed" -ne 0 ]; then
  echo "Not passed ($level)."
elif [ -n "$left" ]; then
  echo "All that ran passed ($level), but these are due and were not run:$left"
else
  echo "All of these passed ($level)."
fi
exit "$failed"
