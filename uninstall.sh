#!/bin/bash
# Takes Helios off this Mac. Shows what it would delete and asks before it deletes anything.
#
#   ./uninstall.sh              the app and everything it needs to run. Then it asks about your data and about the models
#   ./uninstall.sh --data       also your settings, history, saved actions, logs and what macOS wrote down when Helios crashed
#   ./uninstall.sh --models     also the models Helios has downloaded. They are many GB
#   ./uninstall.sh --all        both
#   ./uninstall.sh --yes        without questions. What was not named with --data or --models stays
#   ./uninstall.sh --list       only shows what is there, and changes nothing
#
# WHAT IT NEVER DOES. It needs no password. It touches no models in the shared folder of Hugging Face and none of the tools a
# build needed (Rust, cmake, ninja). It deletes no source code but the copy install.sh has made, ~/.helios/source, and that only
# if git says that nobody has worked in it.
#
# HELIOS_OUT and HELIOS_SOURCE mean the same as for install.sh. HELIOS_SYSTEM_APPS, HELIOS_KEEP_LOGIN and
# HELIOS_PATIENCE are for tests. HELIOS_UNINSTALL_LOG is where the button in the settings has this written down.
# scripts/tests/uninstall-test.sh tests this file, and scripts/tests/real-install-test.sh looks for what it forgets.
# The way Anode does it, by the same owner.

# Everything is inside main: the file may lie in the app that it deletes.
main() {
  set -euo pipefail
  id=io.github.noahahoward.helios
  data=""; models=""; yes=""; list=""
  local word
  for word in "$@"; do
    case "$word" in
      --data) data=1 ;;
      --models) models=1 ;;
      --all) data=1; models=1 ;;
      --yes|-y) yes=1 ;;
      --list) list=1 ;;
      *) sed -n '2,9s/^# \{0,1\}//p' "$0" >&2; exit 64 ;;
    esac
  done
  [ -n "${HOME:-}" ] && [ -d "$HOME" ] || die "HOME is not set."
  [ "$(id -u)" -ne 0 ] || die "Run this without sudo. Helios is installed for one user."
  cd "$HOME"

  library="$HOME/Library"
  support="$library/Application Support/Helios"
  source=${HELIOS_SOURCE:-$HOME/.helios/source}
  apps=("${HELIOS_OUT:-$HOME/Applications}/Helios.app" "${HELIOS_SYSTEM_APPS:-/Applications}/Helios.app")
  ours=()                                    # those of them that really are Helios. Only they are quit, started and deleted
  kept_source=""
  program=(); own=(); large=()
  find_program; find_data; find_models

  echo "Helios on this Mac"
  show "The app and what it needs to run:" ${program[@]+"${program[@]}"}
  [ -z "$kept_source" ] || printf '\n%s stays: it %s.\n' "$source" "$kept_source"
  show "Your data (--data):" ${own[@]+"${own[@]}"}
  show "Downloaded models (--models):" ${large[@]+"${large[@]}"}
  if [ $((${#program[@]} + ${#own[@]} + ${#large[@]})) -eq 0 ]; then echo; echo "There is nothing of Helios here."; exit 0; fi
  [ -z "$list" ] || exit 0

  echo
  if [ -z "$yes" ]; then
    ask "Remove Helios?" || { echo "Nothing was removed."; exit 0; }
    [ -n "$data" ] || [ ${#own[@]} -eq 0 ] || ! ask "Also delete your data? It cannot be brought back." || data=1
    [ -n "$models" ] || [ ${#large[@]} -eq 0 ] || ! ask "Also delete the downloaded models ($(size "${large[@]}"))?" || models=1
  fi

  quit
  leave_login
  local failed="" path
  for path in ${program[@]+"${program[@]}"}; do remove "$path" || failed=1; done
  if [ -n "$data" ]; then for path in ${own[@]+"${own[@]}"}; do remove "$path" || failed=1; done; fi
  if [ -n "$models" ]; then for path in ${large[@]+"${large[@]}"}; do remove "$path" || failed=1; done; fi
  forget
  # Folders that Helios has made. rmdir takes only what is empty.
  rmdir "$support" 2>/dev/null || true
  [ "$(basename "$(dirname "$source")")" != .helios ] || rmdir "$(dirname "$source")" 2>/dev/null || true

  echo
  [ -z "$failed" ] || die "Not everything could be removed, see above."
  echo "Helios has been removed."
  # This file may be gone by now, so what is said has to work without it.
  if [ -z "$data" ] && [ ${#own[@]} -gt 0 ]; then echo "Your data stays in $support, for the next time you install it."; fi
  if [ -z "$models" ] && [ ${#large[@]} -gt 0 ]; then echo "The models stay in $support/Models ($(size "${large[@]}"))."; fi
  if [ -d "$support" ]; then echo "To delete that later, put this folder into the Trash: $support"; fi
}

say() { printf '› %s\n' "$1"; }
die() { printf '✗ %s\n' "$1" >&2; exit 1; }
there() { [ -e "$1" ] || [ -L "$1" ]; }
size() { du -shc "$@" 2>/dev/null | tail -1 | awk '{ print $1 "B" }' | sed 's/^0BB$/0 B/; s/BB$/ B/'; }
show() {                                     # show <title> <path…>
  local title=$1 path; shift
  [ $# -gt 0 ] || return 0
  printf '\n%s\n' "$title"
  for path in "$@"; do printf '  %8s  %s\n' "$(size "$path")" "$path"; done
}
ask() {
  local answer=""
  printf '%s [y/N] ' "$1"
  read -r answer || true
  case "$answer" in y|Y|yes|YES|Yes) return 0 ;; *) return 1 ;; esac
}
remove() {
  if rm -rf "$1" 2>/dev/null && ! there "$1"; then echo "removed  $1"; else echo "LEFT     $1"; return 1; fi
}
add() { local path; for path in "$@"; do ! there "$path" || program+=("$path"); done; }

find_program() {
  local app name caches
  for app in "${apps[@]}"; do
    # Somebody else's app may have the same name.
    if [ -d "$app" ] && [ "$(/usr/libexec/PlistBuddy -c 'Print CFBundleIdentifier' "$app/Contents/Info.plist" 2>/dev/null)" = "$id" ]; then ours+=("$app"); program+=("$app"); fi
    add "$app.new" "$app.old"                # left by an update that was broken off
  done
  # An update that was fetched and never installed.
  [ "$(basename "$(dirname "$source")")" != .helios ] || add "$(dirname "$source")/download"
  # The search is a program that can be installed again, the rest is worth nothing without the app.
  add "$support/Search" "$support/run" "$support/running.lock" "$support/signing.pass" "$support/no-signing-identity"
  # The certificate that builds on this Mac are signed with. Whoever has it could sign another program as Helios.
  # Beside it macOS keeps an empty file, named from a sum over its name, and so always the same.
  add "$library/Keychains/helios-signing.keychain-db" "$library/Keychains/.fl2CCC384A"
  # What macOS keeps for every app.
  add "$library/Caches/$id" "$library/HTTPStorages/$id" "$library/HTTPStorages/$id.binarycookies" "$library/WebKit/$id" \
    "$library/Saved Application State/$id.savedState" "$library/Preferences/$id.plist"
  caches=$(getconf DARWIN_USER_CACHE_DIR 2>/dev/null) || caches=""
  if [ -n "$caches" ]; then for name in "$id" "$id.engine"; do add "$caches$name"; done; fi
  caches=$(getconf DARWIN_USER_TEMP_DIR 2>/dev/null) || caches=""
  if [ -n "$caches" ]; then
    add "$caches$id" "${caches}helios-run" "$caches"helios-update.??????
    # What the button in the settings could not remove was written down there. The one that is being written now is still needed.
    for name in "$caches"helios-uninstall.??????; do [ "$name" = "${HELIOS_UNINSTALL_LOG:-}" ] || add "$name"; done
  fi
  add "$source.new"
  if [ -d "$source/.git" ]; then
    # "Nobody has worked in it" is for git to say, and what it cannot say counts as work.
    if [ -n "$(git -C "$source" status --porcelain 2>/dev/null || echo unknown)" ]; then kept_source="has files that were changed or added"
    elif [ -n "$(git -C "$source" stash list 2>/dev/null)" ]; then kept_source="has changes that were put aside"
    elif [ "$(git -C "$source" rev-list --count HEAD --branches --not --remotes=origin 2>/dev/null || echo unknown)" != 0 ]; then kept_source="has commits that are nowhere else"
    else program+=("$source"); fi
  fi
}

find_data() {
  local path name
  # Everything else in the folder of Helios. A later version may put something there that this file does not know.
  for path in "$support"/* "$support"/.[!.]*; do
    there "$path" || continue
    case "$path" in "$support/Models") continue ;; esac
    case " $(printf '%s|' ${program[@]+"${program[@]}"})" in *"$path|"*) continue ;; esac
    own+=("$path")
  done
  # What macOS writes down when a program of Helios crashes. The names are exact: other programs may contain "helios".
  for name in Helios helios-guard helios-download helios-connect helios-controller; do
    for path in "$library/Logs/DiagnosticReports/$name"[-_]*.{ips,crash,diag,spin,hang} "$library/Logs/DiagnosticReports/Retired/$name"[-_]*.{ips,crash,diag,spin,hang} \
      "$library/Application Support/CrashReporter/$name"_*.plist; do
      ! there "$path" || own+=("$path")
    done
  done
}

find_models() { if there "$support/Models"; then large+=("$support/Models"); fi; }

# The programs of the apps that go, as "id" one a line. Compared as text: a home folder may have signs in it that a pattern reads.
running() {
  local number program_path app
  while read -r number program_path; do
    for app in ${ours[@]+"${ours[@]}"}; do [ "$program_path" != "$app/Contents/MacOS/Helios" ] || echo "$number"; done
  done < <(ps -xo pid=,comm= 2>/dev/null)
}
quit() {
  local all
  all=$(running)
  if [ -n "$all" ]; then
    say "quitting Helios…"
    kill -TERM $all 2>/dev/null || true
    for _ in $(seq "${HELIOS_PATIENCE:-100}"); do [ -n "$(running)" ] || break; sleep 0.1; done
    [ -z "$(running)" ] || die "Helios did not quit, so nothing was removed. Quit it and run this again."
  fi
  # One that was started from another place uses the same folder.
  if [ -e "$support/running.lock" ] && ! lockf -k -s -t 0 "$support/running.lock" true; then
    die "Another copy of Helios is running, so nothing was removed. Quit it and run this again."
  fi
}

# Only the app itself can take itself off the list of what opens at login. Versions before 0.19.0 do not know the word and would open.
leave_login() {
  local app version major minor
  [ -z "${HELIOS_KEEP_LOGIN:-}" ] || return 0
  for app in ${ours[@]+"${ours[@]}"}; do
    version=$(/usr/libexec/PlistBuddy -c 'Print CFBundleShortVersionString' "$app/Contents/Info.plist" 2>/dev/null) || continue
    [[ "$version" =~ ^([0-9]+)\.([0-9]+)\. ]] || continue
    major=${BASH_REMATCH[1]}; minor=${BASH_REMATCH[2]}
    if [ "$major" -gt 0 ] || [ "$minor" -ge 19 ]; then "$app/Contents/MacOS/Helios" --leave-login > /dev/null 2>&1 || true; fi
  done
}

# What lies in no file of its own: keys for servers and the agents that may always come in, in the login keychain, permissions, settings that macOS holds in memory.
forget() {
  local name
  for name in outside.model outside.search agents.always; do
    if security delete-generic-password -s "$id" -a "$name" > /dev/null 2>&1; then echo "removed  the key \"$name\" from the login keychain"; fi
  done
  if tccutil reset All "$id" > /dev/null 2>&1; then echo "reset    what macOS allowed Helios to do"; fi
  defaults delete "$id" > /dev/null 2>&1 || true
}

main "$@"
