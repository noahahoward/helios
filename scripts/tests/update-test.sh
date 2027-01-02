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
check "and what only the build needed is gone" "$(ls "$HELIOS_SOURCE" | tr '\n' ' ')" "Config README.md UPDATE-NOTE.md "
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

# Signed versions. An app that carries the owner's public key takes only what that key has signed.
export HELIOS_REPO="$work/signed/origin" HELIOS_SOURCE="$work/signed/source" HELIOS_BUILD="$work/signed/build"
origin="$HELIOS_REPO"; app="$work/signed/Helios.app"; ready="$HELIOS_SOURCE/target/ready/Helios.app"
mkdir -p "$origin/App" "$origin/Config" "$app/Contents/Resources"
cp "$root/sign-release.sh" "$origin/"
for key in owner stranger; do ssh-keygen -q -t ed25519 -N '' -C '' -f "$work/signed/$key"; done
public() { echo "helios namespaces=\"helios-update\" $(cut -d' ' -f1,2 "$work/signed/$1.pub")"; }
installed() {                                # installed <version>
  rm -f "$app/Contents/Info.plist"
  /usr/libexec/PlistBuddy -c "Add CFBundleShortVersionString string $1" "$app/Contents/Info.plist" > /dev/null
}
cat > "$HELIOS_BUILD" <<EOF2
#!/bin/bash
git rev-parse HEAD >> "$work/signed/built"
mkdir -p "\$1/Contents"
/usr/libexec/PlistBuddy -c "Add CFBundleShortVersionString string \$(awk -F' = ' '{ print \$2 }' Config/Version.xcconfig)" "\$1/Contents/Info.plist" > /dev/null
/usr/libexec/PlistBuddy -c "Add HeliosSourceCommit string \$(git rev-parse --short HEAD)" "\$1/Contents/Info.plist" > /dev/null
EOF2
chmod +x "$HELIOS_BUILD"
git init -q --initial-branch=main "$origin"
save() { git -C "$origin" add -A; git -C "$origin" commit -qm "$1"; git -C "$origin" rev-parse HEAD; }
version_commit() {                           # version_commit <version>: not signed
  printf 'MARKETING_VERSION = %s\n' "$1" > "$origin/Config/Version.xcconfig"; echo "Note of $1." > "$origin/UPDATE-NOTE.md"; save "$1"
}
release() {                                  # release <version>: commit, sign with the owner's key, commit the signature
  made=$(version_commit "$1")
  "$origin/sign-release.sh" "$work/signed/owner" > /dev/null 2>&1 || echo "FAILED: sign-release.sh $1"
  save "signature of $1" > /dev/null
}
statement() {                                # statement <version> <commit> <key> [namespace]: written by hand
  mkdir -p "$origin/signed"; printf 'version %s\ncommit %s\n' "$1" "$2" > "$origin/signed/version"; rm -f "$origin/signed/version.sig"
  ssh-keygen -q -Y sign -f "$work/signed/$3" -n "${4:-helios-update}" "$origin/signed/version" 2> /dev/null; save "statement" > /dev/null
}
built() { cat "$work/signed/built" 2>/dev/null | wc -l | tr -d ' '; }
refused() {                                  # refused <what it is> <what it says>: neither offered nor built
  local out code before=$(built)
  out=$(update build "$app"); code=$?
  check "$1 is not built" "$code $(built) $([ -e "$ready" ] && echo ready || echo none)" "1 $before none"
  check "$1 says why" "$(grep -c "$2" <<< "$out")" 1
}

version_commit 1.0.0 > /dev/null
out=$(update build "$app"); check "without a key it updates as before, and says so" "$? $(built) $(grep -c 'no key' <<< "$out")" "0 1 1"
public owner > "$app/Contents/Resources/update-signers"
public owner > "$origin/App/update-signers"
installed 1.0.0
version_commit 1.0.5 > /dev/null
check "nothing signed yet, nothing offered" "$(update check "$app" | grep -E '^(version|note) ')" $'version \nnote '
refused "what nobody has signed" "no signed version"

check "sign-release.sh refuses another key" "$("$origin/sign-release.sh" "$work/signed/stranger" > /dev/null 2>&1; echo "$? $([ -e "$origin/signed" ] && echo left || echo none)")" "1 none"
release 1.1.0; first=$made
check "a signed version is offered" "$(update check "$app")" $'version 1.1.0\nnote Note of 1.1.0.'
version_commit 1.2.0 > /dev/null
check "what came after without a signature is not" "$(update check "$app")" $'version 1.1.0\nnote Note of 1.1.0.'
out=$(update build "$app"); check "builds exactly the signed commit" "$? $(tail -1 "$work/signed/built")" "0 $first"
out=$(update install "$app"); check "and installs it" "$? $(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$app/Contents/Info.plist")" "0 1.1.0"
mkdir -p "$app/Contents/Resources"; public owner > "$app/Contents/Resources/update-signers"; installed 1.1.0
refused "the same version again" "not newer"
installed 2.0.0
check "an older one is named, so that it counts as current" "$(update check "$app" > /dev/null; echo $?) $(update check "$app" | head -1)" "0 version 1.1.0"
refused "an older version" "not newer"
installed 1.0.0

update build "$app" > /dev/null; /usr/libexec/PlistBuddy -c 'Set HeliosSourceCommit 1234567' "$ready/Contents/Info.plist"
out=$(update install "$app"); check "something else lying ready is not installed" "$? $(grep -c 'not the signed' <<< "$out")" "1 1"

release 1.3.0; good=$(cat "$origin/signed/version")
rm "$origin/signed/version.sig"; save unsigned > /dev/null
refused "a version without its signature" "signature"
out=$(update check "$app"); check "and looking says so" "$? $(grep -c '^✗.*signature' <<< "$out")" "1 1"
statement 1.3.0 "$made" stranger;         refused "another key's signature" "signature"
statement 1.3.0 "$made" owner git;        refused "a signature made for something else" "signature"
statement 1.3.0 "$made" owner;            echo "version 9.0.0" > "$work/signed/changed"; tail -1 "$origin/signed/version" >> "$work/signed/changed"
cp "$work/signed/changed" "$origin/signed/version"; save changed > /dev/null
refused "a changed version number" "signature"
statement 1.3.0 "$made" owner;            sed -i '' "s/^commit .*/commit $first/" "$origin/signed/version"; save changed > /dev/null
refused "a changed commit" "signature"
statement 9.0.0 "$made" owner;            refused "a version that is not the one of its commit" "not the version"
statement 1.3.0 HEAD owner;               refused "a commit that is not named in full" "cannot be read"
git -C "$origin" checkout -q -b side; side=$(version_commit 1.4.0); git -C "$origin" checkout -q main
statement 1.4.0 "$side" owner;            refused "a commit that is not on main" "not on main"
git -C "$origin" rm -q App/update-signers; keyless=$(version_commit 1.5.0); mkdir -p "$origin/App"; public owner > "$origin/App/update-signers"
statement 1.5.0 "$keyless" owner;         refused "a version that would drop the key" "no key"
statement 1.3.0 "$made" owner
out=$(update build "$app"); check "the right signature again" "$? $(tail -1 "$work/signed/built")" "0 $made"
release 1.10.0; installed 1.9.0
out=$(update build "$app"); check "1.10 is newer than 1.9" "$? $(tail -1 "$work/signed/built")" "0 $made"
echo "# nothing" > "$app/Contents/Resources/update-signers"; refused "anything, with an empty key file" "signature"
# A ready-made app takes the next ready-made one, without git and without any tools.
export HELIOS_SOURCE="$work/ready/.helios/source" HELIOS_RELEASE="file://$work/ready/release" HELIOS_REPO="$work/nowhere"; export HELIOS_BUILD=test
app="$work/ready/Helios.app"; waits="$work/ready/.helios/download"; mkdir -p "$work/ready/release" "$work/ready/no-git"
printf '#!/bin/bash\necho "git was asked" >> "%s"\nexit 1\n' "$work/ready/asked" > "$work/ready/no-git/git"; chmod +x "$work/ready/no-git/git"
made() {                                     # made <folder> <version> [identifier]
  rm -rf "$1/Helios.app"; mkdir -p "$1/Helios.app/Contents/MacOS" "$1/Helios.app/Contents/Resources"; cp /usr/bin/true "$1/Helios.app/Contents/MacOS/Helios"
  for entry in "CFBundleIdentifier string ${3:-io.github.noahahoward.helios}" "CFBundleExecutable string Helios" "CFBundleShortVersionString string $2" "HeliosReadyMade bool true"; do
    /usr/libexec/PlistBuddy -c "Add $entry" "$1/Helios.app/Contents/Info.plist" > /dev/null
  done
  printf '#!/bin/bash\necho signed >> "%s"\n' "$work/ready/signed" > "$1/Helios.app/Contents/Resources/sign-here.sh"
  codesign --force --sign - "$1/Helios.app" 2> /dev/null
}
offer() {                                    # offer <version> [version of the app in it]
  made "$work/ready/release" "${2:-$1}"; (cd "$work/ready/release" && ditto -c -k --norsrc --noextattr --keepParent Helios.app Helios-mac.zip && rm -rf Helios.app)
  printf 'version %s\nnote New. Good.\nsha256 %s\n' "$1" "$(shasum -a 256 "$work/ready/release/Helios-mac.zip" | cut -d' ' -f1)" > "$work/ready/release/Helios-mac.txt"
}
updates() { PATH="$work/ready/no-git:$PATH" bash "$root/update.sh" "$@" 2>&1; }
number() { /usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$1/Contents/Info.plist" 2>/dev/null; }
made "$work/ready" 1.0.0; offer 1.1.0
check "ready-made: says what is there" "$(updates check "$app")" $'version 1.1.0\nnote New. Good.'
out=$(updates build "$app"); check "ready-made: gets the newest and signs it" "$? $(number "$waits/Helios.app") $(cat "$work/ready/signed") $(grep '^›' <<< "$out" | tr -d '\n')" "0 1.1.0 signed › fetching…› built"
out=$(updates install "$app"); check "ready-made: puts it in its place and clears up" "$? $(number "$app") $(ls -A "$work/ready/.helios" | wc -l | tr -d ' ')" "0 1.1.0 0"
out=$(updates build "$app"); check "ready-made: not the same again" "$? $([ -e "$waits" ] && echo there)" "1 "
offer 1.0.9; out=$(updates build "$app"); check "ready-made: not an older one" "$? $([ -e "$waits" ] && echo there)" "1 "
offer 1.2.0; echo more >> "$work/ready/release/Helios-mac.zip"; out=$(updates build "$app"); check "ready-made: not a damaged one" "$? $(grep -c damaged <<< "$out") $([ -e "$waits" ] && echo there)" "1 1 "
offer 1.2.0 1.1.5; out=$(updates build "$app"); check "ready-made: not another version than it says" "$? $([ -e "$waits" ] && echo there)" "1 "
out=$(HELIOS_RELEASE="file://$work/nowhere" updates check "$app"); check "ready-made: without a connection" "$? $(grep -c internet <<< "$out")" "1 1"
# The Helios that runs has started the script itself, and it is that one which has to go: pkill overlooks whoever has started it, unless told not to.
# Once the new one lay there and the old one went on running.
offer 1.3.0; updates build "$app" > /dev/null
(exec -a "$app/Contents/MacOS/Helios" /bin/bash -c '/bin/bash "$1/update.sh" install "$2" > "$3" 2>&1; sleep 20; :' helios "$root" "$app" "$work/ready/log") 2> /dev/null &
old=$!; disown $old; for _ in $(seq 100); do grep -q -e opening -e '✗' "$work/ready/log" 2> /dev/null && break; sleep 0.1; done
check "the Helios that has asked for the update is quit" "$(kill -0 $old 2> /dev/null && echo runs || echo gone) $(number "$app")" "gone 1.3.0"
kill $old 2> /dev/null; pkill -f "^$app/Contents/MacOS/Helios"
check "ready-made: git is never asked" "$(cat "$work/ready/asked" 2>/dev/null)" ""
echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
