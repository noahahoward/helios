#!/bin/bash
# Runs scripts/check-private.sh inside throwaway repositories and checks what it says.
# The bad examples are put together from pieces, so this file does not trip the check itself.
set -uo pipefail
script="$(cd "$(dirname "$0")/.." && pwd)/check-private.sh"
home_path="/Us""ers/alice/notes.txt"
mail="alice@""mail.test"
passed=0; failed=0

# try <name> <wanted exit code> <wanted text or ""> <file> <content> [stage|leave]
try() {
  local name=$1 want=$2 text=$3 file=$4 content=$5 stage=${6:-stage} dir out code
  dir=$(mktemp -d "${TMPDIR:-/tmp}/check-private.XXXXXX")
  git -C "$dir" init -q
  mkdir -p "$dir/$(dirname "$file")"
  printf '%s\n' "$content" > "$dir/$file"
  [ "$stage" = stage ] && git -C "$dir" add -A
  out=$(cd "$dir" && bash "$script" 2>&1); code=$?
  rm -rf "$dir"
  if [ "$code" -eq "$want" ] && { [ -z "$text" ] || [[ "$out" == *"$text"* ]]; }; then
    passed=$((passed + 1))
  else
    failed=$((failed + 1)); echo "FAILED: $name (exit $code, wanted $want): $out"
  fi
}

try "clean file passes"                 0 ""             a.md  "nothing personal here"
try "home folder path is caught"        1 "a.md:2:"      a.md  "first line
see $home_path"
try "email address is caught"           1 "a.md:1:"      a.md  "write to $mail"
try "noreply address is fine"           0 ""             a.md  "1+me@users.noreply.github.com and noreply@anthropic.com"
try "example.com is fine"               0 ""             a.md  "anna@example.com"
try "image names are no addresses"      0 ""             a.json '"icon_16x16@2x.png"'
try "other people's licences are fine"  0 ""             App/Resources/ThirdParty/x.txt "Copyright $mail"
try "files outside git do not count"    0 ""             a.md  "see $home_path" leave

echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
