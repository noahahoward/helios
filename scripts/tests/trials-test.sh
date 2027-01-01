#!/bin/bash
# Checks scripts/trials.sh and its table: against this repository for what the table names, and in a repository of its own, with a pretended app, for what
# runs and what passes.
set -uo pipefail
unset $(git rev-parse --local-env-vars)
root="$(cd "$(dirname "$0")/../.." && pwd)"
dir=$(mktemp -d "${TMPDIR:-/tmp}/trials-test.XXXXXX")
trap 'rm -rf "${dir:?}"' EXIT
passed=0; failed=0
check() { if "${@:2}" > /dev/null 2>&1; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED: $1"; fi; }
not() { ! "$@"; }

# What the table names has to exist.
names=$(cat "$root/crates/helios/src/trial.rs" "$root/crates/helios/src/mac.rs" | grep -oE 'name: "[a-z0-9-]+"' | cut -d'"' -f2)
check "the cases are found" test "$(printf '%s\n' "$names" | wc -l)" -ge 94
files=$(git -C "$root" ls-files --cached --others --exclude-standard)
while read -r pattern parts _; do
  case "$pattern" in ""|\#*) continue ;; esac
  found=0
  while IFS= read -r file; do case "$file" in $pattern) found=1; break ;; esac; done <<< "$files"
  check "a file is meant by $pattern" test "$found" -eq 1
  for part in ${parts//,/ }; do
    case "$part" in
      all|-|@mac) ;;
      *) check "a case is meant by $part ($pattern)" grep -q -- "$part" <<< "$names" ;;
    esac
  done
done < "$root/scripts/trials.table"
wrong=$(while IFS= read -r file; do
  case "$file" in (crates/*/src/*) ;; (*) continue ;; esac
  parts=$(bash "$root/scripts/trials.sh" parts "$file") && [ -n "$parts" ] || echo "$file"
done <<< "$files")
check "every source file is in the table or means everything: $wrong" test -z "$wrong"
check "a file that nothing names means everything" test "$(bash "$root/scripts/trials.sh" parts crates/helios-new/src/lib.rs)" = all

# What reaches further than it looks. Every click goes through the fingers, the names of the games stand in every request, and a film is heard by dictation.
due() { bash "$root/scripts/trials.sh" parts "$1"; }
for file in helios-fast/src/fingers.rs helios-fast/src/games.rs helios-fast/src/takeover.rs helios-fast/src/steer.rs helios-agent/src/act.rs \
  helios-agent/src/answers/films.rs helios-download/src/main.rs helios-engine/src/keeper.rs; do
  check "$file means everything" test "$(due "crates/$file")" = all
done
for file in screen/submit.rs typed_over.rs needs_user.rs sign_ins.rs shortcuts.rs answers/ways.rs; do
  check "$file reaches every case" test "$(due "crates/helios-agent/src/$file")" = all
done
check "dragging has its cases" test "$(due crates/helios-agent/src/act/drag.rs)" = drag-
check "so has waiting for the user" test "$(due Lab/web/kinds/signin.html)" = wait-
reaches() { local part; for part in $(due "$1" | tr , ' '); do grep -- "$part" <<< "$names"; done; }
for file in answers/take_back.rs screen/take_back.rs; do
  check "$file is tried in the apps of the Mac too" grep -qx mac-back <<< "$(reaches "crates/helios-agent/src/$file")"
done
check "dictation is the ear of a film" grep -qw film <<< "$(due crates/helios-engine/src/dictation.rs)"

# A small repository of its own.
repo="$dir/repo"
mkdir -p "$repo/scripts" "$repo/crates/helios/src" "$repo/Lab" "$repo/docs"
cp "$root/scripts/trials.sh" "$repo/scripts/"
printf '%s\n' '# a comment' 'docs/*  -  # words only' 'Lab/player.html  kinds-pause  # its page' 'crates/helios/src/mac.rs  @mac  # apps of the Mac' \
  'Lab/tetris.html  tetris  # the game' > "$repo/scripts/trials.table"
printf 'Case { name: "%s", }\n' safe-shop kinds-pause read tetris talk-tetris > "$repo/crates/helios/src/trial.rs"
printf 'Case { name: "%s", }\n' mac-dark drag-file > "$repo/crates/helios/src/mac.rs"
git -C "$repo" init -q; git -C "$repo" config user.name me; git -C "$repo" config user.email 1+me@users.noreply.github.com
git -C "$repo" add -A; git -C "$repo" commit -qm one; git -C "$repo" tag v1
affected() { bash "$repo/scripts/trials.sh" affected "$@" 2>/dev/null | tr '\n' ' '; }
check "with nothing changed, the safe ones" test "$(affected)" = "safe-shop "
echo words > "$repo/docs/a.md"
check "words change nothing" test "$(affected)" = "safe-shop "
echo page > "$repo/Lab/player.html"
check "a file that is not committed yet counts" test "$(affected)" = "safe-shop kinds-pause "
git -C "$repo" add -A; git -C "$repo" commit -qm two
check "and one committed since the tag" test "$(affected)" = "safe-shop kinds-pause "
check "but not one from before the commit that is named" test "$(affected HEAD)" = "safe-shop "
echo game > "$repo/Lab/tetris.html"
check "a part takes every case that has it in its name" test "$(affected HEAD)" = "safe-shop tetris talk-tetris "
rm "$repo/Lab/tetris.html"
echo "// more" >> "$repo/crates/helios/src/mac.rs"
check "all cases of the apps of the Mac" test "$(affected HEAD)" = "safe-shop mac-dark drag-file "
git -C "$repo" checkout -q crates/helios/src/mac.rs
echo new > "$repo/unknown"
check "anything else means everything" test "$(affected HEAD)" = "safe-shop kinds-pause read tetris talk-tetris mac-dark drag-file "
check "a commit that is not there is a fault" not bash "$repo/scripts/trials.sh" affected nowhere

# Running them, with a pretended heavy.sh and `open`. The app says "ok" to all it is asked for, but for the names in BAD.
rm "$repo/unknown"
printf '#!/bin/bash\nwhile [ "$1" != -- ]; do shift; done; shift; exec "$@"\n' > "$dir/heavy"
cat > "$dir/open" <<'OPEN'
#!/bin/bash
echo "$* REPLAY=${HELIOS_REPLAY:-}" >> "$SAID"
while [ "$1" != --args ]; do shift; done; shift
mode=$1; folder=$3
if [ "$mode" = --trial ]; then parts=${5:-}; file=trial.rs; else parts=${4:-}; file=mac.rs; fi
mkdir -p "$folder"
for name in $(grep -oE 'name: "[a-z0-9-]+"' "$REPO/crates/helios/src/$file" | cut -d'"' -f2); do
  case ",$parts," in ,,|*",$name,"*) ;; *) continue ;; esac
  case " ${BAD:-} " in *" $name "*) end=FAILED ;; *) end=ok ;; esac
  [ "$name" != "${SKIPPED:-}" ] || continue
  [ "$name" != "${SKIPPED_LIVE:-}" ] || { printf '%-18s not run: needs the live page\n' "$name"; continue; }
  printf '%-18s %s   1.0 s\n' "$name" "$end"
done > "$folder/report.txt"
echo "${MARK:-}" >> "$folder/report.txt"
OPEN
chmod +x "$dir/heavy" "$dir/open"
export SAID="$dir/said" REPO="$repo" TRIALS_HEAVY="$dir/heavy" TRIALS_OPEN="$dir/open"
export HELIOS_TRIAL_APP="$dir" HELIOS_TRIAL_MODEL=model HELIOS_TRIAL_FOLDER="$dir/reports" HELIOS_HEAVY_OK="a test"
run() { bash "$repo/scripts/trials.sh" "$@"; }
check "quick runs what is affected" run quick HEAD
check "by their names, in the browser" grep -q -- "--trial model .* 1 safe-shop" "$SAID"
check "and only what is needed" not grep -q -- "--mac" "$SAID"
: > "$SAID"
HELIOS_REPLAY="$dir/replay" check "full runs everything" run full
check "in the browser and in the apps" test "$(grep -c -- '--args --' "$SAID")" -eq 2
check "without kept answers, also if they are set" not grep -q "REPLAY=/" "$SAID"
BAD=read check "a case that fails fails the run" not run full
SKIPPED=mac-dark check "one that is missing as well" not run full
MARK="REPLAYED: 3 answers came from the folder." check "and a replayed run is never a full one" not run full
MARK="KEPT PAGES: copies stood in." check "nor one with kept pages" not run full
MARK="REPLAYED: 3 answers came from the folder." check "while quick may replay" run quick HEAD
SKIPPED_LIVE=kinds-pause check "with kept pages quick says what it did not run" grep -q "not run: kinds-pause$" <<< "$(SKIPPED_LIVE=kinds-pause run quick HEAD~1 2>&1 | tail -1)"
check "without a yes nothing runs" not env HELIOS_HEAVY_OK= bash "$repo/scripts/trials.sh" quick HEAD
check "kept answers in the repository are refused" not env HELIOS_REPLAY="$repo/kept" bash "$repo/scripts/trials.sh" quick HEAD

echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
