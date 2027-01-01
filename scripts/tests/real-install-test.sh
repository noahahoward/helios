#!/bin/bash
# A real install, a real start and a real uninstall in a folder of its own beside this checkout. Needed before every release: it
# finds what uninstall.sh forgets and what install.sh leaves without need. Takes some minutes, because it builds everything.
#
#   scripts/tests/real-install-test.sh [--keep]     --keep leaves the folder for a closer look; so does a test that failed
#
# What is installed is this working tree, also what is not committed yet. Home and temporary folder are the test's own. What does
# not go by them is pretended while it uninstalls: permissions, settings in memory, the login keychain, the login list. This Mac's
# own Helios is compared before and after.
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
real_home=$HOME; id=io.github.noahahoward.helios
work=$(cd "$(mktemp -d "$root/../helios-install-test.XXXXXX")" && pwd -P)
keep=${1:-}; app_process=""
tidy() {
  [ -z "$app_process" ] || kill "$app_process" 2>/dev/null
  if [ -n "$keep" ]; then echo "Kept for a closer look: $work"; else chmod -R u+w "$work"; rm -rf "$work"; fi
}
trap tidy EXIT; trap 'exit 130' INT TERM HUP
unset $(git rev-parse --local-env-vars)
passed=0; failed=0
check() { if [ "$2" = "$3" ]; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED: $1: got '$2', wanted '$3'"; fi; }
step() { printf '%s  %s\n' "$(date +%T)" "$1"; }
# What is really installed here: which file the app is, the signing key, the settings, and the keychains that are searched.
mine() {
  stat -f '%i %m %N' "$real_home/Applications/Helios.app/Contents/MacOS/Helios" "$real_home/Library/Application Support/Helios/settings.json" 2>/dev/null
  shasum "$real_home/Library/Keychains/helios-signing.keychain-db" 2>/dev/null; HOME=$real_home security list-keychains
}
before=$(mine); touch "$work/began"

# This working tree as one commit on a branch main.
mkdir -p "$work/home" "$work/temp" "$work/system"
tree=$(cd "$root" && export GIT_INDEX_FILE="$work/index" && git read-tree HEAD && git add -A . && git write-tree)
commit=$(cd "$root" && GIT_AUTHOR_NAME=T GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=T GIT_COMMITTER_EMAIL=t@example.com git commit-tree "$tree" -p HEAD -m "for the install test")
git init -q --bare --initial-branch=main "$work/origin"
git -C "$work/origin" fetch -q "$root" "$commit:refs/heads/main" || { echo "The working tree could not be copied."; exit 1; }

export HELIOS_KEEP_CLOSED=1                 # the system would open it with the home of whoever runs this
export CARGO_HOME=${CARGO_HOME:-$real_home/.cargo} RUSTUP_HOME=${RUSTUP_HOME:-$real_home/.rustup}      # tools and their downloads, nobody's leftovers
export HOME="$work/home" CFFIXED_USER_HOME="$work/home" TMPDIR="$work/temp" HELIOS_REPO="$work/origin" HELIOS_SYSTEM_APPS="$work/system-apps" HELIOS_KEEP_LOGIN=1
for tools in "$RUSTUP_HOME"/toolchains/*-apple-darwin/bin /opt/homebrew/bin /usr/local/bin; do PATH="$PATH:$tools"; done; export PATH
app="$HOME/Applications/Helios.app"

step "installing from the source (builds the engine and the app)"
/bin/bash -s -- --source < "$root/install.sh" > "$work/install.log" 2>&1; code=$?
check "installs" "$code $([ -x "$app/Contents/MacOS/Helios" ] && echo there)" "0 there"
if [ "$code" -ne 0 ]; then tail -30 "$work/install.log"; keep=1; exit 1; fi
check "and says nothing that sounds like a fault" "$(tr '\r' '\n' < "$work/install.log" | grep -E '(^|[^a-z-])error(:|\[| )|✗|denied|No such file|command not found' | head -5)" ""
echo "What the install has put there:"
du -shc "$HOME"/Applications "$HOME"/.helios/source "$HOME/Library" 2>/dev/null | sed "s|$work/||; s/^/    /"
# The app, the source for updates and what macOS keeps for a signature. A build leaves gigabytes behind if nobody clears them away.
check "the source folder holds no build" "$(cd "$HOME/.helios/source" && ls -d target Engines/src Engines/build Engines/out 2>/dev/null)" ""
check "all of it together is small" "$([ "$(du -sm "$HOME" | cut -f1)" -lt 150 ] && echo small)" small
(cd "$HOME" && find . -mindepth 1 -maxdepth 4 -not -path './.helios/source/*' -not -path './Applications/Helios.app/*' | sort) > "$work/after-install"

# The same app as a release has it, for the second half.
HELIOS_PACK_ANYWAY=1 "$root/scripts/pack-ready.sh" "$app" "$work/release" > "$work/pack.log" 2>&1 || { cat "$work/pack.log"; keep=1; exit 1; }
tail -1 "$work/pack.log"

start() {
step "starting it"
"$app/Contents/MacOS/Helios" --quiet > "$work/app.log" 2>&1 & app_process=$!
for _ in $(seq 100); do [ -s "$HOME/Library/Application Support/Helios/logs/helios.log" ] && break; sleep 0.1; done; sleep 4
check "it runs, in the home of the test" "$(kill -0 "$app_process" 2>/dev/null && echo runs) $([ -e "$HOME/Library/Application Support/Helios/running.lock" ] && echo here)" "runs here"
}
pretend_system() {
for name in tccutil defaults; do printf '#!/bin/bash\necho "%s $*" >> "%s"\n' "$name" "$work/asked" > "$work/system/$name"; done
printf '#!/bin/bash\ncase "$1" in delete-generic-password) echo "security $*" >> "%s"; exit 44 ;; *) exec /usr/bin/security "$@" ;; esac\n' "$work/asked" > "$work/system/security"
printf '#!/bin/bash\ncase "$1" in DARWIN_USER_CACHE_DIR|DARWIN_USER_TEMP_DIR) echo "%s/" ;; *) exec /usr/bin/getconf "$@" ;; esac\n' "$work/temp" > "$work/system/getconf"
chmod +x "$work/system"/*
}
uninstall() {
step "uninstalling it while it runs"
said=$(PATH="$work/system:$PATH" "$app/Contents/Resources/uninstall.sh" --yes --all 2>&1); code=$?
check "uninstalls" "$code $(grep -c '^LEFT' <<< "$said")" "0 0"; [ "$code" -eq 0 ] || echo "$said"
check "and has quit it" "$(kill -0 "$app_process" 2>/dev/null && echo runs)" ""; app_process=""
# Anything at all, whatever it is called. Only the folders every home has do not count while they are empty, and one that Xcode makes
# in every home in which it compiles something.
left=$(cd "$HOME" && find . -mindepth 1 \( ! -type d -o -empty \) ! -path ./Applications ! -path ./Library ! -path './Library/Application Support' ! -path './Library/Application Support/CrashReporter' \
  ! -path ./Library/Keychains ! -path ./Library/Caches ! -path ./Library/Preferences \
  ! -path ./Library/Developer/DVTDownloads/Assets/MetalToolchain | sort)
check "nothing is left in the home folder" "$left" ""
left=$(cd "$work/temp" && find . -mindepth 1 -maxdepth 2 | sort | head -40)
check "nothing is left in the temporary folder" "$left" ""
}
start; pretend_system; uninstall

step "installing the ready-made app, without any tools"
export HELIOS_RELEASE="file://$work/release"
PATH=/usr/bin:/bin:/usr/sbin:/sbin /bin/bash < "$root/install.sh" > "$work/ready.log" 2>&1; code=$?
check "installs the ready-made app" "$code $([ -x "$app/Contents/MacOS/Helios" ] && echo there)" "0 there"; [ "$code" -eq 0 ] || tail -20 "$work/ready.log"
check "and signs it with the certificate of this Mac, so that permissions last" "$(codesign -d -r- "$app" 2>/dev/null | grep -c 'certificate leaf') $(codesign --verify --strict --deep "$app" 2>&1)" "1 "
check "with the rights it was built with" "$(codesign -d --entitlements - --xml "$app" 2>/dev/null | grep -c audio-input)" 1
check "no source, no tools" "$([ -e "$HOME/.helios" ] && echo source)" ""
start; uninstall

step "looking for what went elsewhere"
# On the real Mac: everything new that is named for Helios has to be on the list of its uninstall. What only tests make does not count.
unset HELIOS_KEEP_CLOSED HELIOS_RELEASE CFFIXED_USER_HOME HELIOS_SYSTEM_APPS HELIOS_REPO TMPDIR; export HOME=$real_home
listed=$(/bin/bash "$root/uninstall.sh" --list | sed -nE 's/^ +[0-9.]+ ?[KMGT]?B  (.*)$/\1/p')
forgotten=""
while IFS= read -r path; do
  is_known=""
  while IFS= read -r one; do case "$path" in "$one"|"$one"/*) is_known=1 ;; esac; done <<< "$listed"
  [ -n "$is_known" ] || forgotten+="$path"$'\n'
done < <(find "$HOME/Library" "$(getconf DARWIN_USER_CACHE_DIR)" "$(getconf DARWIN_USER_TEMP_DIR)" /private/tmp -maxdepth 4 -iname '*helios*' -newer "$work/began" 2>/dev/null |
  grep -v -E "helios\.fixture|/helios-(test|install-test)\.|$(basename "$root")|/claude|Application Support/Helios$" | sort)
check "every new thing named for Helios is on the list of the uninstall" "$forgotten" ""
check "this Mac's own Helios is as it was" "$(mine)" "$before"

[ "$failed" -eq 0 ] || keep=1
echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
