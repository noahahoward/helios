#!/bin/bash
# Runs scripts/keep-pages.sh with a pretended curl that serves a small site out of a folder, so nothing is fetched from anywhere.
set -uo pipefail
unset $(git rev-parse --local-env-vars)
script="$(cd "$(dirname "$0")/.." && pwd)/keep-pages.sh"
dir=$(mktemp -d "${TMPDIR:-/tmp}/keep-pages-test.XXXXXX")
trap 'rm -rf "${dir:?}"' EXIT
passed=0; failed=0
check() { if "${@:2}" > /dev/null 2>&1; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED: $1"; fi; }

mkdir -p "$dir/bin" "$dir/site"
cat > "$dir/bin/curl" <<'CURL'
#!/bin/bash
while [ $# -gt 0 ]; do
  case "$1" in -o) to=$2; shift ;; http*) from=$1 ;; --max-time|--user-agent) shift ;; esac
  shift
done
echo "$from" >> "$SITE/fetched"
file="$SITE/$(printf '%s' "${from#*://}" | tr '/?&=' '____')"
[ -f "$file" ] && cat "$file" > "$to"
CURL
chmod +x "$dir/bin/curl"
cat > "$dir/site/a.test_wiki_Tide_pool" <<'PAGE'
<link rel="stylesheet" href="/w/load.php?modules=a&amp;only=styles">
<script async src="/w/startup.js"></script>
<img src="//pictures.test/pool.png" srcset="//pictures.test/pool2.png 2x">
<img src="star.svg"><img src="/gone.png"><a href="/wiki/Sea">sea</a>
PAGE
echo "body { color: red }" > "$dir/site/a.test_w_load.php_modules_a_only_styles"
echo "pool" > "$dir/site/pictures.test_pool.png"
echo "star" > "$dir/site/a.test_wiki_star.svg"

keep() { SITE="$dir/site" PATH="$dir/bin:$PATH" bash "$script" "$@"; }
refused() { ! keep "$@"; }
kept="$dir/kept"
check "a page is kept" keep "$kept" https://a.test/wiki/Tide_pool
page="$kept/a-test-wiki-Tide-pool.html"
check "under the name the trials look for" test -f "$page"
check "its style sheet lies beside it" grep -q 'href="a-test-wiki-Tide-pool.files/[0-9]*.css"' "$page"
check "and its pictures" test "$(grep -oE 'src="a-test-wiki-Tide-pool.files/[0-9]+\.(png|svg)"' "$page" | wc -l | tr -d ' ')" -eq 2
check "with what was in them" grep -rq "color: red" "$kept/a-test-wiki-Tide-pool.files"
check "no script and no other copy of a picture is left" test -z "$(grep -E 'startup.js|srcset' "$page")"
check "a picture that cannot be had stays as it was written" grep -q 'src="/gone.png"' "$page"
check "links stay" grep -q 'href="/wiki/Sea"' "$page"
before=$(wc -l < "$dir/site/fetched")
check "a second time" keep "$kept" https://a.test/wiki/Tide_pool
check "nothing is fetched again" test "$(wc -l < "$dir/site/fetched")" -eq "$before"
check "a page that cannot be had is a fault" refused "$kept" https://a.test/none
mkdir -p "$dir/repo/.git"
check "nothing is kept in a repository" refused "$dir/repo/deeper" https://a.test/wiki/Tide_pool
check "not even the folder" test ! -e "$dir/repo/deeper"

echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
