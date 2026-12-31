#!/bin/bash
# Tests update.sh with real repositories in a folder of its own. Nothing is built, installed or fetched from the internet.
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
work=$(mktemp -d "${TMPDIR:-/tmp}/update-test.XXXXXX")
trap 'rm -rf "$work"' EXIT
unset $(git rev-parse --local-env-vars)
export GIT_CONFIG_GLOBAL=/dev/null GIT_AUTHOR_NAME=T GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=T GIT_COMMITTER_EMAIL=t@example.com
export HELIOS_REPO="$work/origin" HELIOS_SOURCE="$work/home/source" HELIOS_BUILD="$work/build"
passed=0; failed=0
check() { if [ "$2" = "$3" ]; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED: $1: got '$2', wanted '$3'"; fi; }
update() { bash "$root/update.sh" "$@" 2>&1; }
publish() {                                  # publish <version> <note>
  mkdir -p "$work/origin/Config"
  printf 'MARKETING_VERSION = %s\n' "$1" > "$work/origin/Config/Version.xcconfig"
  printf '<!-- how to write it,\n     over two lines -->\n%s\n' "$2" > "$work/origin/UPDATE-NOTE.md"
  git -C "$work/origin" add . && git -C "$work/origin" commit -qm "$1"
}
app="$work/Helios.app"; mkdir -p "$app/Contents" "$work/origin"
printf '#!/bin/bash\nmkdir -p "$1/Contents"; cp Config/Version.xcconfig "$1/Contents/version"; cat Config/Version.xcconfig >> "%s/built"\n' "$work" > "$work/build"; chmod +x "$work/build"
git init -q --initial-branch=main "$work/origin"
echo hello > "$work/origin/README.md"; git -C "$work/origin" add . ; git -C "$work/origin" commit -qm first

check "nothing to update to yet" "$(update check "$app")" $'version \nnote '
out=$(update build "$app"); check "and so it does not" "$? $(grep -c 'no version' <<< "$out") $(ls "$work" | grep -c built)" "1 1 0"
publish 1.2.0 $'It does a new thing.\nIt fixes an old one.'
check "says what is there" "$(update check "$app")" $'version 1.2.0\nnote It does a new thing. It fixes an old one.'
check "looking builds nothing" "$(ls "$work" | grep -c built)" 0
out=$(update install "$app"); check "nothing to install before it was built" "$? $(ls "$app/Contents" | wc -l | tr -d ' ')" "1 0"
out=$(update build "$app"); check "builds the newest" "$? $(cat "$work/built")" "0 MARKETING_VERSION = 1.2.0"
check "the stages in their order" "$(grep '^›' <<< "$out" | tr -d '\n')" "› fetching…› building…› built"
check "and the app is still the old one" "$(ls "$app/Contents" | wc -l | tr -d ' ')" 0
out=$(update install "$app"); check "puts it in its place" "$? $(cat "$app/Contents/version") $(ls "$work" | grep -c 'Helios.app')" "0 MARKETING_VERSION = 1.2.0 1"
check "its stages" "$(grep '^›' <<< "$out" | tr -d '\n')" "› installing…› opening…"
publish 1.3.0 "Another. One."
git -C "$work/origin" checkout -q -b other; publish 9.9.9 "Not for everybody."; git -C "$work/origin" checkout -q main
update build "$app" > /dev/null; check "only what is on main" "$(tail -1 "$work/built")" "MARKETING_VERSION = 1.3.0"
chmod a-w "$work"; out=$(update install "$app"); code=$?; chmod u+w "$work"
check "if it cannot be put there, the old one stays" "$code $(cat "$app/Contents/version")" "1 MARKETING_VERSION = 1.2.0"

echo changed >> "$HELIOS_SOURCE/README.md"; publish 1.4.0 "A. B."
out=$(update build "$app"); check "changed files are left alone" "$? $(grep -c 'changed the files' <<< "$out") $(wc -l < "$work/built" | tr -d ' ')" "1 1 2"
git -C "$HELIOS_SOURCE" checkout -q README.md
git -C "$work/origin" commit -q --amend -m rewritten; git -C "$HELIOS_SOURCE" merge -q --ff-only origin/main
out=$(update build "$app"); check "a rewritten history is not followed" "$? $(grep -c 'another way' <<< "$out")" "1 1"
rm -rf "$HELIOS_SOURCE"; mkdir "$HELIOS_SOURCE"; echo mine > "$HELIOS_SOURCE/mine"
out=$(update check "$app"); check "a folder of somebody else stays" "$? $(cat "$HELIOS_SOURCE/mine")" "1 mine"
rm -rf "$HELIOS_SOURCE"
out=$(HELIOS_REPO="$work/nowhere" update check "$app"); check "without a connection" "$? $(grep -c 'internet' <<< "$out") $(ls "$work/home" | wc -l | tr -d ' ')" "1 1 0"
printf '#!/bin/bash\necho broken >&2; exit 3\n' > "$work/build"
out=$(update build "$app"); check "a build that fails is a failure, and says so" "$? $(grep -c 'built' <<< "$out")" "3 0"
check "no app, no update" "$(update install "$work/none" > /dev/null; echo $?)" 64
echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
