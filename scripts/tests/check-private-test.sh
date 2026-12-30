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

# A repository with a remote, to test what is not in the current files.
repo() {
  dir=$(mktemp -d "${TMPDIR:-/tmp}/check-private.XXXXXX")
  git init -q --bare "$dir/remote.git"; git init -q -b main "$dir/clone"; cd "$dir/clone" || exit 1
  git config user.name me; git config user.email 1+me@users.noreply.github.com
  git remote add origin "$dir/remote.git"
}
save() { printf '%s\n' "$2" > "$1"; git add -A; git commit -q -m "${3:-save}"; }
expect() {                                  # expect <name> <wanted exit code> <wanted text or ""> <command…>
  local name=$1 want=$2 text=$3 out code; shift 3
  out=$("$@" 2>&1); code=$?
  if [ "$code" -eq "$want" ] && { [ -z "$text" ] || [[ "$out" == *"$text"* ]]; }; then passed=$((passed + 1))
  else failed=$((failed + 1)); echo "FAILED: $name (exit $code, wanted $want): $out"; fi
  cd /; rm -rf "$dir"
}

repo; save a.md "see $home_path"; save a.md "clean now"
expect "a leak that a later commit removed is found" 1 "a.md:1:" bash "$script"

repo; save a.md "see $home_path"; git push -q origin main 2>/dev/null; save a.md "clean now"
expect "what is already on the remote is not reported again" 0 "" bash "$script"

repo; save a.md "clean" "thanks to $mail"
expect "an address in a commit message is caught" 1 "$mail" bash "$script"

repo; git config user.email "$mail"; save a.md "clean"
expect "a commit made under another address is caught" 1 "$mail" bash "$script"

repo; save a.md "clean"; mkdir "$dir/bin"
printf '#!/bin/bash\n[ "$1" = grep ] && exit 128\nexec "%s" "$@"\n' "$(command -v git)" > "$dir/bin/git"; chmod +x "$dir/bin/git"
expect "a search that fails is no pass" 2 "" env PATH="$dir/bin:$PATH" bash "$script"

dir=$(mktemp -d "${TMPDIR:-/tmp}/check-private.XXXXXX"); cd "$dir" || exit 1
expect "outside a repository it fails" 2 "" bash "$script"

repo; mkdir scripts .githooks; cp "$script" scripts/; cp "$(dirname "$script")/../.githooks/pre-push" .githooks/ 2>/dev/null
git config core.hooksPath .githooks; save a.md "see $home_path"; save a.md "clean now"
expect "the hook stops the push" 1 "a.md:1:" git push -q origin main

repo; mkdir scripts .githooks; cp "$script" scripts/; cp "$(dirname "$script")/../.githooks/pre-push" .githooks/ 2>/dev/null
git config core.hooksPath .githooks; save a.md "clean"
expect "the hook lets a clean push through" 0 "Nothing personal" git push origin main

repo; save a.md "clean"; git -c user.email="$mail" tag -a v1 -m "first"
expect "a tag made under another address is caught" 1 "$mail" bash "$script" v1

repo; save a.md "clean"; git tag -a v1 -m "notes are in $home_path"
expect "a home folder path in a tag message is caught" 1 "alice" bash "$script" v1

repo; save a.md "clean"; git -c user.email="$mail" tag -a release/v1 -m "first"
expect "a slash in a tag name hides nothing" 1 "release/v1 made by: $mail" bash "$script" release/v1

repo; mkdir scripts .githooks; cp "$script" scripts/; cp "$(dirname "$script")/../.githooks/pre-push" .githooks/
git config core.hooksPath .githooks; git init -q --bare "$dir/backup.git"; git remote add backup "$dir/backup.git"
save a.md "see $home_path"; git push -q --no-verify backup main 2>/dev/null; save a.md "clean now"
expect "a leak on another remote is not published here yet" 1 "a.md:1:" git push -q origin main

echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
