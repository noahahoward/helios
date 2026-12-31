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
unset $(git rev-parse --local-env-vars 2>/dev/null) || true

say() { printf '› %s\n' "$1"; }
die() { printf '✗ %s\n' "$1" >&2; exit 1; }
command -v git > /dev/null || die "git is not installed. It comes with Xcode."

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
newest() { git -C "$source" show "origin/$branch:$1" 2>/dev/null || true; }
version() { newest Config/Version.xcconfig | sed -nE 's/^MARKETING_VERSION = ([0-9]+\.[0-9]+\.[0-9]+)$/\1/p' | head -1; }
# The two sentences, without the remarks for whoever writes the next ones.
note() { newest UPDATE-NOTE.md | sed '/<!--/,/-->/d' | grep -vE '^[[:space:]]*(#|$)' | tr '\n' ' ' | tr -s ' ' | sed 's/^ //; s/ $//'; }

if [ "$mode" = check ]; then
  get
  echo "version $(version)"
  echo "note $(note)"
  exit 0
fi

if [ "$mode" = install ]; then
  [ -d "$ready/Contents" ] || die "There is nothing to install."
  [ -n "${HELIOS_BUILD:-}" ] || codesign --verify --strict "$ready" 2> /dev/null || die "The new version is damaged."
  say "installing…"
  # A copy beside the old one first: from then on it is only two renames, and the old one can come back.
  rm -rf "$app.new" "$app.old"
  ditto "$ready" "$app.new" || { rm -rf "$app.new"; die "The new version could not be copied to $(dirname "$app")."; }
  if pkill -TERM -f "^$app/Contents/MacOS/Helios"; then
    for _ in $(seq 100); do pgrep -f "^$app/Contents/MacOS/Helios" > /dev/null || break; sleep 0.1; done
    ! pgrep -f "^$app/Contents/MacOS/Helios" > /dev/null || { rm -rf "$app.new"; die "Helios did not quit."; }
  fi
  mv "$app" "$app.old"
  if ! mv "$app.new" "$app"; then
    mv "$app.old" "$app"; [ -n "${HELIOS_BUILD:-}" ] || open -g "$app" --args --quiet
    die "The new version could not be put in place. The old one is back."
  fi
  rm -rf "$app.old" "$ready"
  say "opening…"
  [ -n "${HELIOS_BUILD:-}" ] || open -g "$app" --args --quiet
  exit 0
fi

say "fetching…"
get
[ -n "$(version)" ] || die "There is no version of Helios to update to yet."
[ -z "$(git -C "$source" status --porcelain --untracked-files=no)" ] || die "Somebody has changed the files in $source. Delete that folder and try again."
git -C "$source" merge --ff-only --quiet "origin/$branch" || die "$source has gone another way than the project. Delete that folder and try again."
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
