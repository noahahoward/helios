#!/bin/bash
# Fails if a push would publish something personal: a home folder path, an email address, or a commit made under an
# address that is not a noreply one. It looks at what is staged and at every commit that is not on a remote yet, because
# a leak that a later commit removes is still in the history. Such a leak needs that history rewritten before the push.
#
#   scripts/check-private.sh [commit…]     commits to look at, HEAD if none are given
#
# Runs before every push (.githooks/pre-push). Exit: 0 clean, 1 found something, 2 could not look.
set -uo pipefail

fail() { echo "check-private: $1" >&2; exit 2; }
root=$(git rev-parse --show-toplevel 2>/dev/null) && [ -n "$root" ] && cd "$root" || fail "this is not a git repository"

path='/Users/[A-Za-z]'
address='[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}'
# Addresses that are meant to be public, and image names such as icon@2x.png.
allowed='@(users\.noreply\.github\.com|anthropic\.com|([A-Za-z0-9-]+\.)*example\.com|[23]x\.[a-z]+)$'
# Licence texts of other people keep their authors' addresses.
scope=(-- . ':(exclude)App/Resources/ThirdParty')

found=""
note() { [ -z "$1" ] || found+="$1"$'\n'; }

look_at_files() {                            # look_at_files <--cached or a commit>
  local out code
  out=$(git grep -nIE -e "$path" "$1" "${scope[@]}"); code=$?
  [ "$code" -le 1 ] || fail "git grep failed"          # 1 means nothing found, more means it did not look
  note "$out"
  out=$(git grep -nIoE -e "$address" "$1" "${scope[@]}"); code=$?
  [ "$code" -le 1 ] || fail "git grep failed"
  note "$(grep -vE "$allowed" <<< "$out")"
}

look_at_commit() {                           # its files, its message, and who it says made it
  local text who
  look_at_files "$1"
  text=$(git log -1 --format=%B "$1") || fail "git log failed"
  note "$( { grep -E "$path" <<< "$text"; grep -oE "$address" <<< "$text" | grep -vE "$allowed"; } | sed "s/^/${1:0:7} message: /")"
  who=$(git log -1 --format='%ae%n%ce' "$1") || fail "git log failed"
  note "$(grep -vE '@users\.noreply\.github\.com$|^noreply@github\.com$' <<< "$who" | sort -u | sed "s/^/${1:0:7} made by: /")"
}

look_at_files --cached
if [ $# -eq 0 ] && git rev-parse -q --verify HEAD > /dev/null; then set -- HEAD; fi
if [ $# -gt 0 ]; then
  commits=$(git rev-list "$@" --not --remotes) || fail "git rev-list failed"
  for commit in $commits; do look_at_commit "$commit"; done
fi

if [ -n "$found" ]; then
  echo "This is personal and must not be published:"
  printf '%s' "$found" | sort -u
  exit 1
fi
echo "Nothing personal in what a push would publish."
