#!/bin/bash
# Brings Helios up to date: gets the newest source, builds it and replaces the app. The way Anode does it.
#
#   ./update.sh check <app>      says what is there: "version X.Y.Z" and "note …". Changes nothing but its own source folder
#   ./update.sh build <app>      builds that beside the source. The app is not touched
#   ./update.sh install <app>    quits the app, puts the new one in its place and opens it. Helios waits with it until it is idle
#
# Every stage begins with "› ", and the update window follows these lines.
#
# Helios runs the copy of this file that lies inside the app, and only after the user pressed the button or switched on automatic
# updates. A tool that repairs a thing must not live inside the thing it repairs.
#
# The source goes to ~/.helios/source and belongs to the updater alone, so nobody's work is ever in its way. It follows the branch
# main, which only the owner of the project can change. HELIOS_REPO, HELIOS_SOURCE and HELIOS_BUILD are for tests.
#
# READY-MADE. An app that came ready-made (HeliosReadyMade in its Info.plist) is not built here: the newest one is taken from the latest release,
# checked against the checksum beside it and signed with the certificate of this Mac. That needs nothing but macOS. HELIOS_RELEASE is for tests.
#
# SIGNED VERSIONS. If the app carries the owner's public key (Contents/Resources/update-signers), being on main is not enough:
# only the commit named in signed/version is built, and only if signed/version.sig is that key's signature of the file. So
# somebody who gets into the GitHub account still cannot put a program on anybody's Mac. The key is read from the installed
# app and never from what was fetched. See docs/release-checklist.md.
set -euo pipefail

mode=${1:-}; app=${2:-}
case "$mode" in check|build|install) ;; *) sed -n '2,8s/^# \{0,1\}//p' "$0" >&2; exit 64 ;; esac
[ -d "$app/Contents" ] || { echo "✗ $app is no app." >&2; exit 64; }
repo=${HELIOS_REPO:-https://github.com/noahahoward/helios.git}
source=${HELIOS_SOURCE:-$HOME/.helios/source}
branch=main
ready=$source/target/ready/Helios.app
# An app that was opened with a click knows none of the places where tools are installed.
export PATH="$PATH:/opt/homebrew/bin:/usr/local/bin:$HOME/.cargo/bin:/usr/bin:/bin:/usr/sbin:/sbin"
for tools in "$HOME"/.rustup/toolchains/*-apple-darwin/bin; do PATH="$PATH:$tools"; done   # rustup without its shortcuts
export GIT_TERMINAL_PROMPT=0                 # nobody is there to answer

say() { printf '› %s\n' "$1"; }
die() { printf '✗ %s\n' "$1" >&2; exit 1; }
plist() { /usr/libexec/PlistBuddy -c "Print $2" "$1/Contents/Info.plist" 2>/dev/null || true; }   # plist <app> <entry>
signers="$app/Contents/Resources/update-signers"
has_key=""; [ ! -e "$signers" ] || has_key=1
# What the owner signs is a commit, so an app with the key goes by the source.
ready_made=""; [ -n "$has_key" ] || [ "$(plist "$app" HeliosReadyMade)" != true ] || ready_made=1
release=${HELIOS_RELEASE:-https://github.com/noahahoward/helios/releases/latest/download}
download=$(dirname "$source")/download
if [ -n "$ready_made" ]; then
  ready=$download/Helios.app
else
  # Not even asked for where it is not needed: without the developer tools, git opens a window.
  command -v git > /dev/null || die "git is not installed. It comes with Xcode."
  unset $(git rev-parse --local-env-vars 2>/dev/null) || true
fi

get() {
  if [ ! -d "$source/.git" ]; then
    [ ! -e "$source" ] || die "$source is in the way. Move it away first."
    mkdir -p "$(dirname "$source")"
    rm -rf "$source.new"                     # left by a run that was broken off
    git clone --quiet --single-branch --branch "$branch" "$repo" "$source.new" || die "The source could not be fetched. Is there an internet connection?"
    mv "$source.new" "$source"
  fi
  [ "$(git -C "$source" remote get-url origin)" = "$repo" ] || die "$source belongs to another project."
  git -C "$source" fetch --quiet origin "$branch" || die "The source could not be fetched. Is there an internet connection?"
}
at() { git -C "$source" show "$1:$2" 2>/dev/null || true; }        # at <commit> <file>
version() { at "$1" Config/Version.xcconfig | sed -nE 's/^MARKETING_VERSION = ([0-9]+\.[0-9]+\.[0-9]+)$/\1/p' | head -1; }
# The two sentences, without the remarks for whoever writes the next ones.
note() { at "$1" UPDATE-NOTE.md | sed '/<!--/,/-->/d' | grep -vE '^[[:space:]]*(#|$)' | tr '\n' ' ' | tr -s ' ' | sed 's/^ //; s/ $//'; }

# Sets signed_version and signed_commit from what the owner has signed, or says in why why there is nothing to take.
signed() {
  local folder version_line commit_line rest
  signed_version=""; signed_commit=""; why=""; is_wrong=""
  git -C "$source" cat-file -e "origin/$branch:signed/version" 2>/dev/null || { why="there is no signed version yet"; return 1; }
  is_wrong=1                                 # from here on something is there, and it has to be right
  folder=$(mktemp -d "${TMPDIR:-/tmp}/helios-update.XXXXXX")
  # Files and no variables: the signature is over every byte.
  git -C "$source" cat-file blob "origin/$branch:signed/version" > "$folder/version"
  git -C "$source" cat-file blob "origin/$branch:signed/version.sig" > "$folder/sig" 2>/dev/null || true
  if ! ssh-keygen -Y verify -f "$signers" -I helios -n helios-update -s "$folder/sig" < "$folder/version" > /dev/null 2>&1; then
    why="the signature of the newest version is not from the owner's key"
  else
    { IFS= read -r version_line; IFS= read -r commit_line; IFS= read -r rest; } < "$folder/version" || true
    if [[ "$version_line" =~ ^version\ ([0-9]+\.[0-9]+\.[0-9]+)$ ]]; then signed_version=${BASH_REMATCH[1]}; fi
    if [[ "$commit_line" =~ ^commit\ ([0-9a-f]{40})$ ]]; then signed_commit=${BASH_REMATCH[1]}; fi
    if [ -z "$signed_version" ] || [ -z "$signed_commit" ] || [ -n "$rest" ]; then
      why="the signed version cannot be read"
    elif ! git -C "$source" merge-base --is-ancestor "$signed_commit" "origin/$branch" 2>/dev/null; then
      why="the signed commit is not on $branch"
    elif [ "$(version "$signed_commit")" != "$signed_version" ]; then
      why="the signed number $signed_version is not the version of its commit"
    elif ! git -C "$source" cat-file -e "$signed_commit:App/update-signers" 2>/dev/null; then
      why="the signed version carries no key, so nothing after it would be checked"
    fi
  fi
  rm -rf "$folder"
  [ -z "$why" ]
}

newer() {                                    # newer <version> <than this one>
  local a b c x y z
  IFS=. read -r a b c <<< "$1"; IFS=. read -r x y z <<< "$2"
  [ $((10#$a)) -ne $((10#$x)) ] && { [ $((10#$a)) -gt $((10#$x)) ]; return; }
  [ $((10#$b)) -ne $((10#$y)) ] && { [ $((10#$b)) -gt $((10#$y)) ]; return; }
  [ $((10#$c)) -gt $((10#$z)) ]
}
# A signature stays good for ever, so an old version could be handed out again. It has to be newer than what is installed.
must_be_newer() {
  local here
  here=$(plist "$app" CFBundleShortVersionString)
  [[ "$here" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "It cannot be told which version is installed."
  newer "$signed_version" "$here" || die "Version $signed_version is not newer than the installed $here."
}

about() { curl -fsSL "$release/Helios-mac.txt" || die "The newest version could not be looked up. Is there an internet connection?"; }
if [ -n "$ready_made" ] && [ "$mode" != install ]; then
  said=$(about)
  offered=$(sed -nE 's/^version ([0-9]+\.[0-9]+\.[0-9]+)$/\1/p' <<< "$said" | head -1)
  if [ "$mode" = check ]; then
    echo "version $offered"
    echo "note $(sed -n 's/^note //p' <<< "$said" | head -1)"
    exit 0
  fi
  say "fetching…"
  here=$(plist "$app" CFBundleShortVersionString)
  [ -n "$offered" ] && [ -n "$here" ] && newer "$offered" "$here" || die "There is no version newer than $here."
  rm -rf "$download"; mkdir -p "$download"
  trap '[ -n "${is_ready:-}" ] || rm -rf "$download"' EXIT
  curl -fsSL -o "$download/zip" "$release/Helios-mac.zip" || die "The new version could not be downloaded. Is there an internet connection?"
  wanted=$(sed -nE 's/^sha256 ([0-9a-f]{64})$/\1/p' <<< "$said" | head -1)
  [ -n "$wanted" ] && [ "$(shasum -a 256 "$download/zip" | cut -d' ' -f1)" = "$wanted" ] || die "The download is damaged. Try again."
  ditto -x -k "$download/zip" "$download" || die "The download could not be unpacked."
  rm -f "$download/zip"
  [ "$(plist "$ready" CFBundleIdentifier)" = io.github.noahahoward.helios ] && [ "$(plist "$ready" CFBundleShortVersionString)" = "$offered" ] || die "The download is not Helios $offered."
  codesign --verify --strict --deep "$ready" 2> /dev/null || die "The download is damaged. Try again."
  /bin/bash "$ready/Contents/Resources/sign-here.sh" "$ready" || die "The new version could not be signed."
  is_ready=1
  say "built"
  exit 0
fi

if [ "$mode" = check ]; then
  get
  if [ -z "$has_key" ]; then
    echo "version $(version "origin/$branch")"
    echo "note $(note "origin/$branch")"
  elif signed; then
    echo "version $signed_version"
    echo "note $(note "$signed_commit")"
  else
    [ -z "$is_wrong" ] || die "Not updating: $why."
    echo "version "
    echo "note "
  fi
  exit 0
fi

if [ "$mode" = install ]; then
  [ -d "$ready/Contents" ] || die "There is nothing to install."
  [ -n "${HELIOS_BUILD:-}" ] || codesign --verify --strict "$ready" 2> /dev/null || die "The new version is damaged."
  if [ -n "$has_key" ]; then
    signed || die "Not installing: $why."
    must_be_newer
    built=$(plist "$ready" HeliosSourceCommit)
    [ -n "$built" ] && [[ "$signed_commit" == "$built"* ]] && [ "$(plist "$ready" CFBundleShortVersionString)" = "$signed_version" ] ||
      die "What lies ready is not the signed version. Check for updates again."
  fi
  say "installing…"
  # A copy beside the old one first: from then on it is only two renames, and the old one can come back.
  rm -rf "$app.new" "$app.old"
  ditto "$ready" "$app.new" || { rm -rf "$app.new"; die "The new version could not be copied to $(dirname "$app")."; }
  # With -a, because without it they overlook whoever has started this script, and that is Helios itself.
  if pkill -TERM -a -f "^$app/Contents/MacOS/Helios"; then
    for _ in $(seq 100); do pgrep -a -f "^$app/Contents/MacOS/Helios" > /dev/null || break; sleep 0.1; done
    ! pgrep -a -f "^$app/Contents/MacOS/Helios" > /dev/null || { rm -rf "$app.new"; die "Helios did not quit."; }
  fi
  mv "$app" "$app.old"
  if ! mv "$app.new" "$app"; then
    mv "$app.old" "$app"; [ -n "${HELIOS_BUILD:-}" ] || open -g "$app" --args --quiet
    die "The new version could not be put in place. The old one is back."
  fi
  rm -rf "$app.old"
  # Over two gigabytes that nobody needs any more. The next update takes the engine out of the app.
  rm -rf "$download" "$source/target" "$source/Engines/src" "$source/Engines/build" "$source/Engines/out"
  say "opening…"
  [ -n "${HELIOS_BUILD:-}" ] || open -g "$app" --args --quiet
  exit 0
fi

say "fetching…"
rm -rf "$ready"                              # whatever a build before this one left
get
if [ -n "$has_key" ]; then
  signed || die "Not updating: $why."
  must_be_newer
else
  echo "This Helios carries no key of the owner, so what it builds is not checked for a signature."
  [ -n "$(version "origin/$branch")" ] || die "There is no version of Helios to update to yet."
fi
[ -z "$(git -C "$source" status --porcelain --untracked-files=no)" ] || die "Somebody has changed the files in $source. Delete that folder and try again."
if [ -n "$has_key" ]; then
  # Exactly this commit, wherever the folder stood before.
  git -C "$source" checkout --quiet --detach "$signed_commit"
  [ "$(git -C "$source" rev-parse HEAD)" = "$signed_commit" ] || die "The signed version could not be taken out."
else
  git -C "$source" merge --ff-only --quiet "origin/$branch" || die "$source has gone another way than the project. Delete that folder and try again."
fi
cd "$source"
if [ -n "${HELIOS_BUILD:-}" ]; then
  say "building…"; "$HELIOS_BUILD" "$ready"
else
  for tool in cargo jq xcrun; do command -v "$tool" > /dev/null || die "$tool is not installed. The README says what a build needs."; done
  # The engine takes minutes to build and changes rarely. The one in the app will do if it is the right one.
  if ! Engines/build.sh check main > /dev/null 2>&1; then
    mkdir -p Engines/out/licenses
    cp "$app/Contents/Helpers/llama-server" Engines/out/ 2>/dev/null || true
    cp "$app/Contents/Resources/engine-support.json" Engines/out/ 2>/dev/null || true
    cp "$app/Contents/Resources/ThirdParty/"*.txt Engines/out/licenses/ 2>/dev/null || true
    if ! Engines/build.sh check main > /dev/null 2>&1; then
      say "engine…"
      for tool in cmake ninja; do command -v "$tool" > /dev/null || die "$tool is not installed. The README says what a build needs."; done
      Engines/build.sh main
    fi
  fi
  say "building…"
  HELIOS_PROGRESS=1 HELIOS_OUT="$(dirname "$ready")" ./build-mac.sh release
fi
say "built"
