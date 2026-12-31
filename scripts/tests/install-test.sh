#!/bin/bash
# Tests install.sh with real repositories in a folder of its own, a pretended home and pretended tools. Nothing is built,
# nothing outside that folder is touched and nothing is fetched from the internet.
set -uo pipefail
root="$(cd "$(dirname "$0")/../.." && pwd)"
work=$(mktemp -d "${TMPDIR:-/tmp}/install-test.XXXXXX")
trap 'chmod -R u+w "$work"; rm -rf "$work"' EXIT
unset $(git rev-parse --local-env-vars)
export GIT_CONFIG_GLOBAL=/dev/null GIT_AUTHOR_NAME=T GIT_AUTHOR_EMAIL=t@example.com GIT_COMMITTER_NAME=T GIT_COMMITTER_EMAIL=t@example.com
passed=0; failed=0
check() { if [ "$2" = "$3" ]; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED: $1: got '$2', wanted '$3'"; fi; }

fake="$work/system"; tools="$work/tools"; mkdir -p "$fake" "$tools"
pretend() { printf '#!/bin/bash\n%s\n' "$3" > "$1/$2"; chmod +x "$1/$2"; }      # pretend <folder> <name> <what it does>
pretend "$fake" sw_vers 'echo "${FAKE_MACOS:-27.3}"'
pretend "$fake" sysctl 'echo "${FAKE_ARM:-1}"'
pretend "$fake" xcode-select '[ -z "${FAKE_NO_TOOLS:-}" ] && echo /Developer'
pretend "$fake" xcrun '[ -z "${FAKE_NO_XCODE:-}" ]'
for name in cargo cmake ninja; do pretend "$tools" "$name" true; done
export PATH="$fake:/usr/bin:/bin:/usr/sbin:/sbin"
export HOME="$work/home" HELIOS_TOOLS="$tools" HELIOS_REPO="$work/origin" HELIOS_SOURCE="$work/home/source" HELIOS_OUT="$work/out" HELIOS_BUILD="$work/build"
mkdir -p "$HOME"

app_of() {                                   # app_of <folder> <identifier> <what is in it>
  mkdir -p "$1/Helios.app/Contents"
  /usr/libexec/PlistBuddy -c "Add CFBundleIdentifier string $2" "$1/Helios.app/Contents/Info.plist" > /dev/null
  echo "$3" > "$1/Helios.app/Contents/what"
}
cat > "$work/build" <<EOF2
#!/bin/bash
[ ! -e "$work/breaks" ] || { echo broken >&2; exit 3; }
mkdir -p "\$1/Helios.app/Contents" target/release Engines/{src,build,out}; echo much | tee target/release/a Engines/{src,build,out}/a > /dev/null
/usr/libexec/PlistBuddy -c "Add CFBundleIdentifier string io.github.noahahoward.helios" "\$1/Helios.app/Contents/Info.plist" > /dev/null
cp VERSION "\$1/Helios.app/Contents/what"
EOF2
chmod +x "$work/build"
git init -q --initial-branch=main "$work/origin"
publish() { echo "$1" > "$work/origin/VERSION"; git -C "$work/origin" add . && git -C "$work/origin" commit -qm "$1"; }
publish one
install() { /bin/bash "$root/install.sh" 2>&1; }
what() { cat "$HELIOS_OUT/Helios.app/Contents/what" 2>/dev/null; }
left() { ls -A "$HELIOS_OUT" 2>/dev/null | tr '\n' ' '; }
nothing_there() { [ -e "$HELIOS_SOURCE" ] || [ -e "$HELIOS_OUT" ] || [ -e "$HELIOS_SOURCE.new" ] && echo "something" || echo nothing; }

# What a Mac may lack. Everything missing is named at once, and nothing is begun.
rm "$tools/cargo" "$tools/ninja"
out=$(install); check "missing tools are all named" "$? $(grep -c 'rustup.rs' <<< "$out") $(grep -c 'brew install ninja' <<< "$out") $(nothing_there)" "1 1 1 nothing"
for name in cargo ninja; do pretend "$tools" "$name" true; done
out=$(FAKE_MACOS=26.4 install); check "an older macOS" "$? $(grep -c 'macOS 27.3' <<< "$out") $(nothing_there)" "1 1 nothing"
out=$(FAKE_MACOS=28.0 install); check "a newer one is fine" "$?" 0; rm -rf "$HELIOS_SOURCE" "$HELIOS_OUT"
out=$(FAKE_ARM=0 install); check "not Apple silicon" "$? $(grep -c 'Apple silicon' <<< "$out") $(nothing_there)" "1 1 nothing"
out=$(FAKE_NO_TOOLS=1 install); check "no developer tools" "$? $(grep -c 'xcode-select --install' <<< "$out") $(nothing_there)" "1 1 nothing"
out=$(FAKE_NO_XCODE=1 install); check "the command line tools alone are not enough" "$? $(grep -c 'App Store' <<< "$out") $(nothing_there)" "1 1 nothing"
check "asks for the macOS the app is built for" "$(sed -nE 's/^ *needs_macos=([0-9.]+).*/\1/p' "$root/install.sh")" "$(awk -F' = ' '/^MACOSX_DEPLOYMENT_TARGET/ { print $2 }' "$root/Config/Shared.xcconfig")"

# A build that fails leaves nothing behind.
touch "$work/breaks"; out=$(install); check "a first build that fails leaves nothing" "$? $(nothing_there) $(ls -A "$HOME" | wc -l | tr -d ' ')" "3 nothing 0"
rm "$work/breaks"

out=$(install); check "installs" "$? $(what) $(left)" "0 one Helios.app "
check "what only the build needed is gone, and the source is not" "$(cd "$HELIOS_SOURCE" && ls -d target Engines/src Engines/build Engines/out VERSION 2>/dev/null)" VERSION
publish two
out=$(install); check "and again brings it up to date" "$? $(what) $(left)" "0 two Helios.app "

publish three; before=$(git -C "$HELIOS_SOURCE" rev-parse HEAD)
touch "$work/breaks"; out=$(install)
check "a build that fails keeps the app and the source" "$? $(what) $(left) $(git -C "$HELIOS_SOURCE" rev-parse HEAD)" "3 two Helios.app  $before"
rm "$work/breaks"
chmod a-w "$HELIOS_OUT"; out=$(install); code=$?; chmod u+w "$HELIOS_OUT"
check "if it cannot be put there, the old one stays" "$code $(what) $(git -C "$HELIOS_SOURCE" rev-parse HEAD)" "1 two $before"

echo mine > "$HELIOS_SOURCE/VERSION"; out=$(install); check "changed source is left alone" "$? $(cat "$HELIOS_SOURCE/VERSION") $(what)" "1 mine two"
git -C "$HELIOS_SOURCE" checkout -q VERSION

rm -rf "$HELIOS_OUT"; app_of "$HELIOS_OUT" com.example.other theirs
out=$(install); check "another app of the same name is not touched" "$? $(what) $(grep -c 'another app' <<< "$out")" "1 theirs 1"
rm -rf "$HELIOS_OUT" "$HELIOS_SOURCE"; mkdir -p "$HELIOS_SOURCE"; echo mine > "$HELIOS_SOURCE/mine"
out=$(install); check "a folder of somebody else stays" "$? $(cat "$HELIOS_SOURCE/mine")" "1 mine"
rm -rf "$HELIOS_SOURCE"
out=$(HELIOS_REPO="$work/nowhere" install); check "without a connection" "$? $(grep -c 'internet' <<< "$out") $(nothing_there)" "1 1 nothing"

# The one line in the README pipes it into bash.
out=$(/bin/bash < "$root/install.sh" 2>&1); check "works when piped" "$? $(what)" "0 three"
rm -rf "$HELIOS_OUT" "$HELIOS_SOURCE"
for lines in 20 60 100; do head -$lines "$root/install.sh" | /bin/bash > /dev/null 2>&1; done
check "half a download does nothing" "$(nothing_there)" nothing
out=$(unset HELIOS_OUT; install); check "into the Applications of the user if nothing is said" "$? $(cat "$HOME/Applications/Helios.app/Contents/what")" "0 three"

echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
