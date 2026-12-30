#!/bin/bash
# Tests scripts/heavy.sh with a lock folder of its own. Nothing heavy is started.
set -uo pipefail
script="$(cd "$(dirname "$0")/.." && pwd)/heavy.sh"
work=$(mktemp -d "${TMPDIR:-/tmp}/heavy-test.XXXXXX")
trap 'rm -rf "$work"' EXIT
export HEAVY_DIR="$work/heavy"
passed=0; failed=0
check() { if [ "$2" = "$3" ]; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED: $1: got '$2', wanted '$3'"; fi; }
heavy() { bash "$script" --what test --minutes 1 "$@" 2>&1; }

out=$(heavy --mem 1 --disk 1 -- true); code=$?
check "without a yes it refuses and says whom to ask" "$code $(grep -c 'Ask first. See CLAUDE.local.md' <<< "$out")" "75 1"

heavy --mem 9999 --disk 1 --ok me -- touch "$work/ran" > /dev/null; code=$?
check "too little memory" "$code $(ls "$work" | grep -c ran)" "75 0"

heavy --mem 1 --disk 99999 --ok me -- touch "$work/ran" > /dev/null; code=$?
check "too little disk" "$code $(ls "$work" | grep -c ran)" "75 0"

mkdir -p "$HEAVY_DIR"; echo $$ > "$HEAVY_DIR/lock"
heavy --mem 1 --disk 1 --ok me -- touch "$work/ran" > /dev/null; code=$?
check "another job is running, and its lock is left alone" "$code $(ls "$work" | grep -c ran) $(cat "$HEAVY_DIR/lock")" "75 0 $$"

bash -c 'echo $$' > "$HEAVY_DIR/lock"          # a process that is gone by now
heavy --mem 1 --disk 1 --ok me -- touch "$work/ran" > /dev/null; code=$?
check "a lock left by a dead job is taken over, then given back" "$code $(ls "$work" | grep -c ran) $(ls "$HEAVY_DIR" | grep -c lock)" "0 1 0"

heavy --mem 1 --disk 1 --ok me -- bash -c 'exit 7' > /dev/null; code=$?
bash "$script" --what test --minutes 1 --mem 1 --disk 1 --ok me -- bash -c "echo \$\$ > '$work/child'; exec sleep 300" > /dev/null 2>&1 &
runner=$!
for _ in $(seq 50); do [ -s "$work/child" ] && break; sleep 0.1; done
child=$(cat "$work/child" 2>/dev/null)
kill -TERM "$runner" 2>/dev/null; wait "$runner" 2>/dev/null
alive=no
if [ -z "$child" ]; then alive="never started"          # and nothing to kill: "kill 0" would hit this very test
elif kill -0 "$child" 2>/dev/null; then alive=yes; kill -KILL "$child"; fi
check "exit codes come through, and ending the script ends the job" "$code alive: $alive, locks: $(ls "$HEAVY_DIR" | grep -c lock)" "7 alive: no, locks: 0"

heavy --mem 1 --disk 1 --ok me -- bash -c "sleep 300 & echo \$! > '$work/left'" > /dev/null
left=$(cat "$work/left" 2>/dev/null); sleep 0.3; alive=no
if [ -z "$left" ]; then alive="never started"; elif kill -0 "$left" 2>/dev/null; then alive=yes; kill -KILL "$left"; fi
check "what a finished job leaves running is ended" "$alive" "no"

echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
