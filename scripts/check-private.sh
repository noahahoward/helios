#!/bin/bash
# Fails if a tracked or staged file would publish something personal: a home folder path or an email address.
# Prints file:line and the text. Runs before every push (test.sh --quick).
set -uo pipefail
cd "$(git rev-parse --show-toplevel)" || exit 64

# Licence texts of other people keep their authors' addresses.
scope=(-- . ':(exclude)App/Resources/ThirdParty')
# Addresses that are meant to be public, and image names such as icon@2x.png.
allowed='@(users\.noreply\.github\.com|anthropic\.com|([A-Za-z0-9-]+\.)*example\.com|[23]x\.[a-z]+)$'

hits=$(
  git grep --cached -nIE '/Users/[A-Za-z]' "${scope[@]}"
  git grep --cached -nIoE '[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}' "${scope[@]}" | grep -vE "$allowed"
)
if [ -n "$hits" ]; then
  echo "These lines are personal and must not be published:"
  echo "$hits"
  exit 1
fi
echo "Nothing personal in tracked files."
