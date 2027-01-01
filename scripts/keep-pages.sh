#!/bin/bash
# Keeps a copy of the live pages of the trials, with their style sheets and pictures, so that a case can be run against the same page again.
#
#   scripts/keep-pages.sh FOLDER [ADDRESS…]
#
# FOLDER must lie outside every repository. A page that is kept already is not fetched again. Without an address, the pages of the cases that work from a
# copy are fetched (see FROM_A_COPY in crates/helios/src/runner.rs). Run the trials with HELIOS_KEPT_PAGES=FOLDER to use them.
set -euo pipefail

[ $# -ge 1 ] || { sed -n '2,7s/^# \{0,1\}//p' "$0" >&2; exit 64; }
folder=$1; shift
[[ "$folder" = /* ]] || folder="$PWD/$folder"
there=$folder
while [ "$there" != / ]; do
  [ ! -e "$there/.git" ] || { echo "$folder lies in a repository. What is kept there must never be committed." >&2; exit 64; }
  there=$(dirname "$there")
done
if [ $# -eq 0 ]; then
  set -- https://en.wikipedia.org/wiki/Eiffel_Tower https://en.wikipedia.org/wiki/Lighthouse https://en.wikipedia.org/wiki/Tide_pool \
    https://en.wikipedia.org/wiki/List_of_tallest_buildings https://en.wikipedia.org/wiki/Mount_Everest https://en.wikipedia.org/wiki/Mars \
    https://example.com/ https://news.ycombinator.com/
fi
mkdir -p "$folder"
work=$(mktemp -d "${TMPDIR:-/tmp}/keep-pages.XXXXXX")
trap 'rm -rf "${work:?}"' EXIT

fetch() { curl --fail --silent --show-error --location --compressed --max-time 60 --user-agent "Mozilla/5.0" -o "$2" "$1"; }

for address in "$@"; do
  name=$(printf '%s' "${address#*://}" | tr -c 'A-Za-z0-9' '-' | sed 's/-*$//')
  [ ! -f "$folder/$name.html" ] || { echo "kept already: $address"; continue; }
  fetch "$address" "$work/page" || { echo "not fetched: $address" >&2; exit 1; }
  # Scripts would fetch more, and other copies of a picture would be fetched from the web.
  sed -e 's/<script[^>]* src=[^>]*><\/script>//g' -e 's/ srcset="[^"]*"//g' "$work/page" > "$work/plain"
  origin=$(printf '%s' "$address" | sed 's|^\([a-z]*://[^/]*\).*|\1|')
  base=${address%/*}
  [ "$base" != "${address%%://*}:/" ] || base=$address
  { grep -oE '<link[^>]*rel="stylesheet"[^>]*>' "$work/plain" | grep -oE 'href="[^"]*"' || true
    grep -oE '<img[^>]*>' "$work/plain" | grep -oE ' src="[^"]*"' || true; } | sed 's/^ *[a-z]*="//; s/"$//' | sort -u > "$work/wanted"
  mkdir -p "$folder/$name.files"
  : > "$work/instead"
  number=0
  while IFS= read -r written; do
    wanted=${written//&amp;/&}
    case "$wanted" in
      ""|data:*) continue ;;
      http://*|https://*) ;;
      //*) wanted="https:$wanted" ;;
      /*) wanted="$origin$wanted" ;;
      *) wanted="${base%/}/$wanted" ;;
    esac
    number=$((number + 1))
    kind=$(printf '%s' "${wanted%%\?*}" | grep -oE '\.(css|png|jpg|jpeg|gif|svg|webp)$' || true)
    [[ "$wanted" != */load.php* ]] || kind=.css
    # A picture that cannot be had is left out. The page is still the same page.
    fetch "$wanted" "$folder/$name.files/$number$kind" || continue
    printf '%s\t%s\n' "$written" "$name.files/$number$kind" >> "$work/instead"
  done < "$work/wanted"
  # Word for word, because addresses are full of signs that a pattern would read as its own.
  awk -F'\t' 'FILENAME == ARGV[1] { old[++many] = "\"" $1 "\""; instead[many] = "\"" $2 "\""; next }
    { for (i = 1; i <= many; i++) while ((at = index($0, old[i])) > 0) $0 = substr($0, 1, at - 1) instead[i] substr($0, at + length(old[i])); print }' \
    "$work/instead" "$work/plain" > "$folder/$name.html"
  echo "kept: $address ($number files)"
done
