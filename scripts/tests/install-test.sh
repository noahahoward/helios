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
export HELIOS_KEEP_CLOSED=1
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
install() { /bin/bash "$root/install.sh" --source 2>&1; }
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
out=$(/bin/bash -s -- --source < "$root/install.sh" 2>&1); check "works when piped" "$? $(what)" "0 three"
rm -rf "$HELIOS_OUT" "$HELIOS_SOURCE"
for lines in 20 60 100 160; do head -$lines "$root/install.sh" | /bin/bash -s -- --source > /dev/null 2>&1; done
check "half a download does nothing" "$(nothing_there)" nothing
out=$(unset HELIOS_OUT; install); check "into the Applications of the user if nothing is said" "$? $(cat "$HOME/Applications/Helios.app/Contents/what")" "0 three"

# The ready-made app of a release, which is what the one line gets.
mkdir -p "$work/release"
pretend "$fake" open "echo \"\$*\" >> \"$work/opened\""
release() {                                  # release <what is in it> [identifier]: signed by nobody in particular, like the real one
  rm -rf "$work/made"; app_of "$work/made" "${2:-io.github.noahahoward.helios}" "$1"
  mkdir -p "$work/made/Helios.app/Contents/MacOS" "$work/made/Helios.app/Contents/Resources"
  cp /usr/bin/true "$work/made/Helios.app/Contents/MacOS/Helios"
  /usr/libexec/PlistBuddy -c "Add CFBundleExecutable string Helios" "$work/made/Helios.app/Contents/Info.plist" > /dev/null
  printf '#!/bin/bash\n[ ! -e "%s" ] || exit 1\necho "signed $(basename "$1")" >> "%s"\n' "$work/cannot-sign" "$work/signed" > "$work/made/Helios.app/Contents/Resources/sign-here.sh"
  mv "$work/made/Helios.app/Contents/what" "$work/made/Helios.app/Contents/Resources/what"
  codesign --force --sign - "$work/made/Helios.app" 2> /dev/null
  ditto -c -k --norsrc --noextattr --keepParent "$work/made/Helios.app" "$work/release/Helios-mac.zip"
  printf 'version 1.0.0\nnote A. B.\nsha256 %s\n' "$(shasum -a 256 "$work/release/Helios-mac.zip" | cut -d' ' -f1)" > "$work/release/Helios-mac.txt"
}
unset HELIOS_KEEP_CLOSED
export HELIOS_RELEASE="file://$work/release" TMPDIR="$work/temp"; mkdir -p "$TMPDIR"
what() { cat "$HELIOS_OUT/Helios.app/Contents/Resources/what" 2>/dev/null; }
ready() { /bin/bash "$root/install.sh" 2>&1; }
rm -rf "$HELIOS_OUT" "$HELIOS_SOURCE" "$HOME/Applications"; rm "$tools"/*
release first
out=$(FAKE_NO_TOOLS=1 FAKE_NO_XCODE=1 ready); check "a ready-made one needs no tools at all" "$? $(what) $(left) $(cat "$work/signed") $(grep -c 'opens now' <<< "$out")" "0 first Helios.app  signed Helios.app 1"
check "and opens the first time" "$(cat "$work/opened")" "$HELIOS_OUT/Helios.app"
check "fetches no source and leaves nothing behind" "$([ -e "$HELIOS_SOURCE" ] && echo source) $(ls -A "$TMPDIR" | wc -l | tr -d ' ')" " 0"
release second; rm "$work/opened"; out=$(/bin/bash < "$root/install.sh" 2>&1); check "piped, again brings it up to date" "$? $(what) $(left) $(cat "$work/opened" 2>/dev/null)" "0 second Helios.app  "
release third; echo more >> "$work/release/Helios-mac.zip"; out=$(ready); check "a damaged download is not installed" "$? $(what) $(grep -c damaged <<< "$out") $(ls -A "$TMPDIR" | wc -l | tr -d ' ')" "1 second 1 0"
release third; sed -i '' '/^sha256/d' "$work/release/Helios-mac.txt"; out=$(ready); check "nor one without a checksum" "$? $(what)" "1 second"
release third com.example.other; out=$(ready); check "nor one that is another app" "$? $(what) $(grep -c 'not Helios' <<< "$out")" "1 second 1"
release third; touch "$work/cannot-sign"; out=$(ready); check "nor one that cannot be signed" "$? $(what)" "1 second"; rm "$work/cannot-sign"
out=$(HELIOS_RELEASE="file://$work/nowhere" ready); check "without a connection the old one stays" "$? $(what) $(grep -c internet <<< "$out")" "1 second 1"
out=$(FAKE_MACOS=26.4 ready); check "an older macOS, ready-made" "$? $(grep -c 'macOS 27.3' <<< "$out")" "1 1"
out=$(/bin/bash "$root/install.sh" --sauce 2>&1); check "an unknown word is refused" "$? $(what)" "1 second"

echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
