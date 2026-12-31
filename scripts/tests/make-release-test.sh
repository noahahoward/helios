#!/bin/bash
# Tests what make-release.sh refuses, in a repository of its own with stand-ins for the tests and the build. Nothing is
# built or signed. That a real app is signed, packed and survives a download is looked at by the script itself.
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
work=$(mktemp -d "${TMPDIR:-/tmp}/release-test.XXXXXX")
trap 'rm -rf "$work"' EXIT
unset $(git rev-parse --local-env-vars)
export GIT_CONFIG_GLOBAL=/dev/null GIT_AUTHOR_NAME=T GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=T GIT_COMMITTER_EMAIL=t@example.com
passed=0; failed=0
check() { if [ "$2" = "$3" ]; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED: $1: got '$2', wanted '$3'"; fi; }

fake="$work/system"; mkdir -p "$fake"
printf '#!/bin/bash\n[ -e "%s/key" ] && echo "  1) 0 \\"${FAKE_KEY:-Helios Release}\\""\n' "$work" > "$fake/security"; chmod +x "$fake/security"
export PATH="$fake:$PATH"
project="$work/project"; mkdir -p "$project/Config"
cp "$root/make-release.sh" "$root/README.md" "$project/"
echo "MARKETING_VERSION = 1.2.3" > "$project/Config/Version.xcconfig"
echo "releases/" > "$project/.gitignore"
git init -q --initial-branch=main "$project"; git -C "$project" add .; git -C "$project" commit -qm first
export HELIOS_TESTS="$work/tests" HELIOS_BUILD="$work/build"
printf '#!/bin/bash\necho ran >> "%s/tested"\n[ ! -e "%s/red" ]\n' "$work" "$work" > "$HELIOS_TESTS"
printf '#!/bin/bash\necho ran >> "%s/built"; exit 7\n' "$work" > "$HELIOS_BUILD"
chmod +x "$HELIOS_TESTS" "$HELIOS_BUILD"
release() { /bin/bash "$project/make-release.sh" 2>&1; }
ran() { echo "$(cat "$work/tested" 2>/dev/null | wc -l | tr -d ' ') $(cat "$work/built" 2>/dev/null | wc -l | tr -d ' ')"; }

out=$(release); check "refuses without the release key, before anything runs" "$? $(grep -c 'make-signing-identity.sh --release' <<< "$out") $(ran)" "1 1 0 0"
touch "$work/key"
echo new > "$project/new"; out=$(release); check "a tree with something new in it" "$? $(grep -c 'not clean' <<< "$out") $(ran)" "1 1 0 0"
rm "$project/new"; echo "# more" >> "$project/README.md"
out=$(release); check "a tree with a change in it" "$? $(ran)" "1 0 0"
git -C "$project" checkout -q README.md
touch "$work/red"; out=$(release); check "red tests stop it" "$? $(ran)" "1 1 0"
rm "$work/red"; out=$(release); check "a build that fails stops it" "$([ $? -ne 0 ] && echo failed) $(ran) $(ls "$project/releases" 2>/dev/null | wc -l | tr -d ' ')" "failed 2 1 0"
check "says loudly that the tests were replaced" "$(grep -c 'NOT A RELEASE' <<< "$out")" 1

check "never pushes, tags or publishes" "$(grep -cE '(^|[;&|(] *)(git +(-C +[^ ]+ +)?(push|tag|commit)|gh) ' "$root/make-release.sh")" 0
# The steps that go into the image are the ones in the README, so they cannot drift apart.
steps=$(/bin/bash -c "$(sed -n '/^first_open_steps()/,/^}/p' "$root/make-release.sh"); first_open_steps '$root/README.md'")
check "the first-open steps are in the image" "$(grep -c 'Open Anyway' <<< "$steps" | tr -d ' ') $(grep -cE '^1\.|^4\.' <<< "$steps") $(grep -c 'Homebrew\|\*\*' <<< "$steps")" "2 2 0"
echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
