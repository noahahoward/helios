#!/bin/bash
# Installs Helios into ~/Applications: gets the ready-made app of the latest release, checks it, signs it for this Mac and opens it. It needs
# nothing but macOS, and macOS does not block it, because no browser has downloaded it.
#
#   curl -fsSL https://raw.githubusercontent.com/noahahoward/helios/main/install.sh | bash
#   curl -fsSL https://raw.githubusercontent.com/noahahoward/helios/main/install.sh | bash -s -- --source
#
# With --source it builds Helios on this Mac instead, which needs Xcode, Rust, cmake, ninja and jq. That source goes to ~/.helios/source, which
# the updates from inside Helios use as well. Running either again brings Helios up to date. If anything fails, what was there before stays.
# HELIOS_RELEASE, HELIOS_REPO, HELIOS_SOURCE, HELIOS_OUT, HELIOS_TOOLS, HELIOS_BUILD and HELIOS_KEEP_CLOSED are for tests.

# Everything is inside main, which is called on the last line: of a download that broke off, nothing runs.
main() {
  set -euo pipefail
  needs_macos=27.3
  id=io.github.noahahoward.helios
  release=${HELIOS_RELEASE:-https://github.com/noahahoward/helios/releases/latest/download}
  repo=${HELIOS_REPO:-https://github.com/noahahoward/helios.git}
  source=${HELIOS_SOURCE:-$HOME/.helios/source}
  out=${HELIOS_OUT:-$HOME/Applications}
  target="$out/Helios.app"
  say() { printf '› %s\n' "$1"; }
  die() { printf '✗ %s\n' "$1" >&2; exit 1; }

  from_source=""
  case "${1:-}" in "") ;; --source) from_source=1 ;; *) die "Unknown: $1. There is only --source." ;; esac
  [ -n "${HOME:-}" ] || die "HOME is not set."
  [ "$(id -u)" -ne 0 ] || die "Run this without sudo. Helios is installed for one user."
  find_tools
  check_this_mac
  if [ -e "$target" ]; then
    there=$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$target/Contents/Info.plist" 2>/dev/null) || there="unknown"
    [ "$there" = "$id" ] || die "$target is another app ($there). Move it away first."
  fi

  fresh=""; before=""; made_home=""; was_running=""; installed=""; fetched=""
  is_first=""; [ -e "$target" ] || is_first=1
  trap tidy EXIT
  trap 'exit 130' INT TERM HUP
  if [ -n "$from_source" ]; then
    unset $(git rev-parse --local-env-vars 2>/dev/null) || true
    export GIT_TERMINAL_PROMPT=0
    get_source
    build
  else
    get_ready_made
  fi
  put_in_place
  installed=1
  if [ -n "$was_running" ]; then open -g "$target" --args --quiet; fi
  echo
  if [ -n "$is_first" ] && [ -z "${HELIOS_KEEP_CLOSED:-}" ] && open "$target"; then
    echo "Helios is in $out, and opens now."
  else
    echo "Helios is in $out. Open it from there."
  fi
}

# An app or a shell may not know where tools are installed.
find_tools() {
  if [ -n "${HELIOS_TOOLS:-}" ]; then PATH="$PATH:$HELIOS_TOOLS"; return; fi
  PATH="$PATH:/opt/homebrew/bin:/usr/local/bin:$HOME/.cargo/bin"
  for tools in "$HOME"/.rustup/toolchains/*-apple-darwin/bin; do PATH="$PATH:$tools"; done   # rustup without its shortcuts
  export PATH
}

# Names everything that is missing at once, before anything is begun.
check_this_mac() {
  missing=""
  need() { missing+="  • $1"$'\n'; }
  [ "$(sysctl -n hw.optional.arm64 2>/dev/null)" = 1 ] || need "a Mac with Apple silicon"
  local have
  have=$(sw_vers -productVersion 2>/dev/null) || have=0
  at_least "$have" "$needs_macos" || need "macOS $needs_macos or later (this one is $have): System Settings → General → Software Update"
  if [ -z "$from_source" ]; then
    [ -z "$missing" ] || die "This is missing:"$'\n'"${missing%$'\n'}"
    return
  fi
  # Asked in this order: without any developer tools, the stand-ins of macOS for git and xcrun open a window.
  if ! xcode-select -p > /dev/null 2>&1; then
    need "Xcode: get it from the App Store (or run xcode-select --install first, and then get Xcode too)"
  else
    command -v git > /dev/null || need "git: it comes with Xcode"
    xcrun --find actool > /dev/null 2>&1 ||
      need "Xcode from the App Store (the command line tools alone are not enough). Then: sudo xcode-select -s /Applications/Xcode.app"
  fi
  command -v cargo > /dev/null || need "Rust: https://rustup.rs"
  local tool
  for tool in cmake ninja jq; do command -v "$tool" > /dev/null || need "$tool: brew install $tool (Homebrew: https://brew.sh)"; done
  [ -z "$missing" ] || die "This is missing:"$'\n'"${missing%$'\n'}"
}

at_least() {                                 # at_least <version> <wanted>: two numbers each are compared
  local have_major have_minor want_major want_minor _
  IFS=. read -r have_major have_minor _ <<< "$1"
  IFS=. read -r want_major want_minor _ <<< "$2"
  [ "${have_major:-0}" -gt "$want_major" ] || { [ "${have_major:-0}" -eq "$want_major" ] && [ "${have_minor:-0}" -ge "${want_minor:-0}" ]; }
}

# The app of the latest release. What came has to be what the release says, or nothing is done with it.
get_ready_made() {
  local offline="Helios could not be downloaded. Is there an internet connection?"
  fetched=$(mktemp -d "${TMPDIR:-/tmp}/helios-install.XXXXXX")
  staged="$fetched"
  say "downloading…"
  curl -fsSL -o "$fetched/about" "$release/Helios-mac.txt" || die "$offline"
  curl -fL --progress-bar -o "$fetched/zip" "$release/Helios-mac.zip" || die "$offline"
  local wanted; wanted=$(sed -nE 's/^sha256 ([0-9a-f]{64})$/\1/p' "$fetched/about")
  [ -n "$wanted" ] && [ "$(shasum -a 256 "$fetched/zip" | cut -d' ' -f1)" = "$wanted" ] || die "The download is damaged. Try again."
  ditto -x -k "$fetched/zip" "$fetched" || die "The download could not be unpacked."
  [ "$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$fetched/Helios.app/Contents/Info.plist" 2>/dev/null)" = "$id" ] || die "The download is not Helios."
  codesign --verify --strict --deep "$fetched/Helios.app" 2> /dev/null || die "The download is damaged. Try again."
  say "signing it for this Mac…"
  /bin/bash "$fetched/Helios.app/Contents/Resources/sign-here.sh" "$fetched/Helios.app" || die "Helios could not be signed."
}

get_source() {
  local offline="The source could not be fetched. Is there an internet connection?"
  if [ -d "$source/.git" ]; then
    [ "$(git -C "$source" remote get-url origin)" = "$repo" ] || die "$source belongs to another project."
    [ -z "$(git -C "$source" status --porcelain --untracked-files=no)" ] || die "Somebody has changed the files in $source. Delete that folder and try again."
    say "fetching…"
    git -C "$source" fetch --quiet origin main || die "$offline"
    before=$(git -C "$source" symbolic-ref --quiet --short HEAD) || before=$(git -C "$source" rev-parse HEAD)
    git -C "$source" checkout --quiet --detach FETCH_HEAD
  else
    [ ! -e "$source" ] || die "$source is in the way. Move it away first."
    [ -d "$(dirname "$source")" ] || made_home=$(dirname "$source")
    mkdir -p "$(dirname "$source")"
    rm -rf "$source.new"                     # left by a run that was broken off
    fresh=1
    say "fetching…"
    git clone --quiet --single-branch --branch main "$repo" "$source.new" || die "$offline"
    mv "$source.new" "$source"
  fi
}

build() {
  staged="$source/target/install"
  rm -rf "$staged"
  cd "$source"
  if [ -n "${HELIOS_BUILD:-}" ]; then
    "$HELIOS_BUILD" "$staged"
  else
    if ! Engines/build.sh check main > /dev/null 2>&1; then
      # The one in the app that is here already will do if it is the right one.
      mkdir -p Engines/out/licenses
      cp "$target/Contents/Helpers/llama-server" "$target/Contents/Resources/engine-support.json" Engines/out/ 2>/dev/null || true
      cp "$target/Contents/Resources/ThirdParty/"*.txt Engines/out/licenses/ 2>/dev/null || true
      if ! Engines/build.sh check main > /dev/null 2>&1; then
        say "engine… (this takes a few minutes)"
        Engines/build.sh main
      fi
    fi
    say "building…"
    HELIOS_PROGRESS=1 HELIOS_OUT="$staged" ./build-mac.sh release
  fi
  cd "$HOME"
  [ -d "$staged/Helios.app/Contents" ] || die "The build made no app."
}

put_in_place() {
  say "installing…"
  mkdir -p "$out"
  # A copy beside the old one first: from then on it is only two renames, and the old one can come back.
  rm -rf "$target.new" "$target.old"
  ditto "$staged/Helios.app" "$target.new" || die "Helios could not be copied to $out."
  # With -a, because without it they overlook whoever has started this script, and that is Helios itself.
  if pkill -TERM -a -f "^$target/Contents/MacOS/Helios"; then
    was_running=1
    for _ in $(seq 100); do pgrep -a -f "^$target/Contents/MacOS/Helios" > /dev/null || break; sleep 0.1; done
    ! pgrep -a -f "^$target/Contents/MacOS/Helios" > /dev/null || die "Helios did not quit."
  fi
  if [ -e "$target" ]; then mv "$target" "$target.old"; fi
  mv "$target.new" "$target" || die "Helios could not be put in place."
  rm -rf "$target.old"
  # Over two gigabytes that nobody needs any more. The next update takes the engine out of the app and builds only what is Helios.
  [ -z "$from_source" ] || rm -rf "$source/target" "$source/Engines/src" "$source/Engines/build" "$source/Engines/out"
}

# Runs however this ends. After a failure everything goes back to how it was.
tidy() {
  local code=$?
  if [ -n "$fetched" ]; then rm -rf "$fetched"; fi
  if [ -z "$installed" ]; then
    if [ -e "$target.old" ] && [ ! -e "$target" ]; then mv "$target.old" "$target"; fi
    rm -rf "$target.new"
    cd "$HOME"
    if [ -n "$fresh" ]; then
      rm -rf "$source" "$source.new"
      if [ -n "$made_home" ]; then rmdir "$made_home" 2>/dev/null || true; fi
    elif [ -n "$before" ]; then
      git -C "$source" checkout --quiet "$before" || true
      rm -rf "$source/target/install"
    fi
    if [ -n "$was_running" ] && [ -e "$target" ]; then open -g "$target" --args --quiet; fi
    echo "✗ Helios was not installed. What was there before is still there." >&2
  fi
  exit "$code"
}

main "$@" < /dev/null
