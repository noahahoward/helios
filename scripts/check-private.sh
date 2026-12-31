#!/bin/bash
# Fails if a push would publish something personal: a home folder path, an email address, or a commit made under an
# address that is not a noreply one. It looks at what is staged and at every commit that is not on a remote yet, because
# a leak that a later commit removes is still in the history. Such a leak needs that history rewritten before the push.
#
#   scripts/check-private.sh [--remote name] [commit or tag…]
#
# Looks at HEAD if no commit is given. With --remote only what is on that remote counts as published.
#
# Programs and pictures are searched as well. Any other file that is not text is reported, because nobody can tell what is
# in it.
#
# Runs before every push (.githooks/pre-push). Exit: 0 clean, 1 found something, 2 could not look.
set -uo pipefail
export LC_ALL=C                              # otherwise a line with bytes that are no UTF-8 is skipped without a word

fail() { echo "check-private: $1" >&2; exit 2; }
root=$(git rev-parse --show-toplevel 2>/dev/null) && [ -n "$root" ] && cd "$root" || fail "this is not a git repository"

remote=""
if [ "${1:-}" = "--remote" ]; then remote=${2:-}; shift 2; fi

# "a" alone is the made-up user of the tests. Nothing else is let through.
path='/Users/([A-Zb-z]|a[A-Za-z0-9._-])[A-Za-z0-9._-]*'
address='[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}'
# Addresses that are meant to be public, and image names such as icon@2x.png.
allowed='@(users\.noreply\.github\.com|anthropic\.com|([A-Za-z0-9-]+\.)*example\.com|evil\.com|[23]x\.[a-z]+)$'
pictures='\.(png|jpe?g|gif|icns|heic|webp)"?$'
# The clips of the voices to choose from, by what is in them and not by their names. Programs have made them, and somebody has looked
# that they hold nothing but sound. A new clip has to be looked at and added: git hash-object crates/helios-models/voices/NAME.wav
clips=" 96d8c6f99be532c5b7ca2930314ca69a88ddc40c 94a66439aa39a8e5e3f0fa354f0ec0f45a99665b ca8a545d416ccb663d1a09c44728da8d63ddd57e
  753d91be9c56442205a49e47b8d86736ebab6d89 f121c6bfcbb4b2b865fe4b1596a4197e59457fcf 8949afdefab531943f999444c234663c8a1b2965
  3f044441293af07e75615ad8255f08cbb48b7aa2 b17be8aef11bd1a9171b0883145a5fea0960574f "
# Licence texts of other people keep their authors' addresses.
scope=(-- . ':(exclude)App/Resources/ThirdParty')
nothing=$(git hash-object -t tree /dev/null)

found=""
note() { [ -z "$1" ] || found+="$1"$'\n'; }
label() { while IFS= read -r line; do printf '%s: %s\n' "$1" "$line"; done; }          # puts "$1: " before every line

look_at_files() {                            # look_at_files <--cached or a commit>
  local out code against=("$nothing" "$1")
  out=$(git grep -naoE -e "$path" "$1" "${scope[@]}"); code=$?
  [ "$code" -le 1 ] || fail "git grep failed"          # 1 means nothing found, more means it did not look
  note "$out"
  out=$(git grep -naoE -e "$address" "$1" "${scope[@]}"); code=$?
  [ "$code" -le 1 ] || fail "git grep failed"
  note "$(grep -vE "$allowed" <<< "$out")"
  # git counts the lines of a text and prints "-" for everything else.
  [ "$1" != --cached ] || against=(--cached "$nothing")
  out=$(git -c core.quotePath=false diff --no-ext-diff --no-textconv --numstat "${against[@]}" "${scope[@]}") || fail "git diff failed"
  note "$(sed -n $'s/^-\t-\t//p' <<< "$out" | grep -viE "$pictures" | while IFS= read -r file; do
    blob=$(git rev-parse -q --verify "${1#--cached}:$file" 2>/dev/null) && [[ " "$clips" " =~ [[:space:]]"$blob"[[:space:]] ]] || printf '%s\n' "$file"
  done | label "not a text, so it could not be checked")"
}

look_at_text() {                             # look_at_text <where> <text>
  note "$( { grep -E "$path" <<< "$2"; grep -oE "$address" <<< "$2" | grep -vE "$allowed"; } | label "$1 message")"
}
look_at_maker() {                            # look_at_maker <where> <addresses, one per line>
  note "$(grep -vE '^$|@users\.noreply\.github\.com$|^noreply@github\.com$' <<< "$2" | sort -u | label "$1 made by")"
}
look_at_commit() {                           # its files, its message, and who it says made it
  local text who
  look_at_files "$1"
  text=$(git log -1 --format=%B "$1") && who=$(git log -1 --format='%ae%n%ce' "$1") || fail "git log failed"
  look_at_text "commit ${1:0:7}" "$text"
  look_at_maker "commit ${1:0:7}" "$who"
}
look_at_tag() {                              # an annotated tag has a maker and a message of its own
  local text
  text=$(git cat-file tag "$1") || fail "git cat-file failed"
  look_at_maker "tag $1" "$(sed -n '/^$/q; s/^tagger .*<\(.*\)> .*$/\1/p' <<< "$text")"
  look_at_text "tag $1" "$(sed '1,/^$/d' <<< "$text")"
}

look_at_files --cached
if [ $# -eq 0 ] && git rev-parse -q --verify HEAD > /dev/null; then set -- HEAD; fi
for tip in "$@"; do
  kind=$(git cat-file -t "$tip" 2>/dev/null) || fail "$tip does not exist"
  while [ "$kind" = tag ]; do
    look_at_tag "$tip"
    tip=$(git cat-file tag "$tip" | sed -n '1s/^object //p'); kind=$(git cat-file -t "$tip") || fail "$tip does not exist"
  done
done
if [ $# -gt 0 ]; then
  commits=$(git rev-list "$@" --not "--remotes${remote:+=$remote}") || fail "git rev-list failed"
  for commit in $commits; do look_at_commit "$commit"; done
fi

if [ -n "$found" ]; then
  echo "This is personal and must not be published:"
  printf '%s' "$found" | sort -u
  exit 1
fi
echo "Nothing personal in what a push would publish."
