#!/bin/bash
# Runs scripts/check-private.sh inside throwaway repositories and checks what it says.
# The bad examples are put together from pieces, so this file does not trip the check itself.
set -uo pipefail
unset $(git rev-parse --local-env-vars)      # started by a git hook, this test would otherwise work on the real repository
script="$(cd "$(dirname "$0")/.." && pwd)/check-private.sh"
self="$(cd "$(dirname "$0")" && pwd)/$(basename "$0")"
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
# The real hook and the real check, with a test.sh that ends with the given code.
hook() {
  mkdir scripts .githooks; cp "$script" scripts/; cp "$(dirname "$script")/../.githooks/pre-push" .githooks/
  printf '#!/bin/bash\nexit %s\n' "$1" > test.sh; chmod +x test.sh; git config core.hooksPath .githooks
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

repo; hook 0; save a.md "see $home_path"; save a.md "clean now"
expect "the hook stops the push" 1 "a.md:1:" git push -q origin main

repo; hook 0; save a.md "clean"
expect "the hook lets a clean push through" 0 "Nothing personal" git push origin main

repo; save a.md "clean"; git -c user.email="$mail" tag -a v1 -m "first"
expect "a tag made under another address is caught" 1 "$mail" bash "$script" v1

repo; save a.md "clean"; git tag -a v1 -m "notes are in $home_path"
expect "a home folder path in a tag message is caught" 1 "alice" bash "$script" v1

repo; save a.md "clean"; git -c user.email="$mail" tag -a release/v1 -m "first"
expect "a slash in a tag name hides nothing" 1 "release/v1 made by: $mail" bash "$script" release/v1

repo; hook 0; git init -q --bare "$dir/backup.git"; git remote add backup "$dir/backup.git"
save a.md "see $home_path"; git push -q --no-verify backup main 2>/dev/null; save a.md "clean now"
expect "a leak on another remote is not published here yet" 1 "a.md:1:" git push -q origin main

repo; printf 'x\000\377\376see %s\000' "$home_path" > tool; git add tool
expect "a path inside a program is caught" 1 "tool" bash "$script"

repo; printf 'see %s' "$home_path" | iconv -f UTF-8 -t UTF-16 > notes.txt; git add notes.txt
expect "a file nobody can read is reported" 1 "notes.txt" bash "$script"

clips="$(dirname "$script")/../crates/helios-models/voices"
repo; mkdir -p crates/helios-models/voices; cp "$clips"/*.wav crates/helios-models/voices/; git add .; git commit -qm clips
expect "the clips of the voices are fine" 0 "" bash "$script"
repo; mkdir -p crates/helios-models/voices; cp "$clips"/*.wav crates/helios-models/voices/
printf 'LIST\004\000\000\000me\000\000' >> crates/helios-models/voices/emma.wav; git add .; git commit -qm more; cp "$clips/emma.wav" crates/helios-models/voices/; git commit -qam "as before"
expect "another sound under their name is not, also if it is gone again" 1 "voices/emma.wav" bash "$script"

repo; printf '\211PNG\r\n\032\n\000\000picture' > a.png; git add a.png
expect "a picture is fine" 0 "" bash "$script"

home=/Users                                  # in two pieces, so that this file does not find itself
repo; save a.md "$home/a/x.pdf and $home/a"
expect "the made-up user of the tests is nobody" 0 "" bash "$script"
for name in ada anna a.b a-b b A; do
  repo; save a.md "$home/$name/x"
  expect "a real name is found: $name" 1 "" bash "$script"
done

repo; hook 1; save a.md "clean"
expect "failing checks stop the push" 1 "" git push -q origin main

# Git tells a hook which repository it runs for. In a linked worktree it does so in the environment, and then every git
# command that is meant for another repository would work on this one.
repo; hook 0; printf '#!/bin/bash\n[ -z "${GIT_DIR:-}" ] || { echo "GIT_DIR is still set"; exit 1; }\n' > test.sh; save a.md "clean"
git worktree add -q -b side "$dir/side" 2>/dev/null; cd "$dir/side" || exit 1
expect "checks before a push from a linked worktree do not carry its settings" 0 "" git push -q origin side

if [ "${1:-}" != inner ]; then
  repo; save a.md "mine"; real="$dir/clone"
  state() { git -C "$real" rev-parse HEAD; git -C "$real" tag; git -C "$real" config --local --list | sort; }
  before=$(state)
  as_a_hook() { (cd "$real" && GIT_DIR="$real/.git" GIT_WORK_TREE="$real" GIT_INDEX_FILE="$real/.git/index" bash "$@" > /dev/null 2>&1); }
  as_a_hook "$self" inner
  if [ "$(state)" = "$before" ]; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED: this test leaves a hook's own repository alone"; fi
  cd /; rm -rf "$dir"

  repo; save a.md "mine"; real="$dir/clone"; before=$(state)
  git init -q "$dir/source"; git -C "$dir/source" -c user.name=me -c user.email=1+me@users.noreply.github.com commit -q --allow-empty -m engine
  mkdir "$dir/Engines"; cp "$(dirname "$script")/../Engines/build.sh" "$dir/Engines/"
  printf 'LLAMA_REPO=%s\nLLAMA_COMMIT=%s\nLLAMA_TAG=b1\n' "$dir/source" "$(git -C "$dir/source" rev-parse HEAD)" > "$dir/Engines/pins.env"
  as_a_hook "$dir/Engines/build.sh" fetch main
  if [ "$(state)" = "$before" ] && [ -d "$dir/Engines/src/llama.cpp/.git" ]; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED: fetching the engine leaves a hook's own repository alone"; fi
  cd /; rm -rf "$dir"
fi

echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
