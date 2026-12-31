#!/bin/bash
# Runs the checks of Helios.
#
#   ./test.sh --quick          package tests, scripts, nothing personal, and an app that cannot go online. Before every push
#   ./test.sh                  the same, and what is in a built and signed app
#   ./test.sh --full           the same, and a real model in the engine. Before a release. Needs an agreed time for the GPU:
#                              HELIOS_HEAVY_OK="who agreed, when" ./test.sh --full
#   ./test.sh --install-hook   run the quick checks before every push from this clone
#
# Independent parts run side by side. The output of a part is shown only if it failed.
set -uo pipefail
cd "$(dirname "$0")"

level=${1:-normal}
case "$level" in
  --quick|normal|--full) ;;
  --install-hook) git config --local core.hooksPath .githooks; echo "The quick checks now run before every push."; exit 0 ;;
  *) sed -n '2,11s/^# \{0,1\}//p' "$0" >&2; exit 64 ;;
esac

out=$(mktemp -d "${TMPDIR:-/tmp}/helios-test.XXXXXX")
trap 'rm -rf "$out"' EXIT
names=(); jobs=(); failed=0

part() {                                     # part <name> <command…>: starts it beside the others
  local name=$1; shift
  "$@" > "$out/${#names[@]}" 2>&1 &
  names+=("$name"); jobs+=("$!")
}
finish() {                                   # waits for everything that was started
  local i
  for i in "${!names[@]}"; do
    if wait "${jobs[$i]}"; then
      echo "ok      ${names[$i]}: $(grep -v '^$' "$out/$i" | tail -1 | sed $'s/\x1b\\[[0-9;]*m//g' | cut -c1-110)"
    else
      failed=1
      echo "FAILED  ${names[$i]}"
      sed 's/^/          /' "$out/$i" | tail -40
    fi
  done
  names=(); jobs=()
}
package_tests() {
  local log="$out/package.log"
  swift test --package-path Packages/HeliosKit > "$log" 2>&1 || { sed $'s/\x1b\\[[0-9;]*m//g' "$log" | grep -E 'error:|✘|recorded an issue|warning:' | head -40; return 1; }
  sed $'s/\x1b\\[[0-9;]*m//g' "$log" | awk '/Test run with/ { for (i = 1; i < NF; i++) if ($i == "with") n += $(i + 1) } END { print n " tests passed" }'
}
# Builds, signs and checks the app in Rust: no home folder in it, and no way online.
rust_app() { HELIOS_OUT="$out/rust" HELIOS_JOBS=4 ./build-mac.sh debug; }
offline_app() { HELIOS_OUT="$out/app" ./build-app.sh release && scripts/check-offline.sh "$out/app/Helios.app"; }

rust_tests() { cargo test -q --workspace --locked 2>&1 | tee "$out/rust.log" | grep -E "FAILED|panicked|^error" -A 8; grep -qE "FAILED|^error" "$out/rust.log" && return 1; awk '/^test result: ok/ { n += $4 } END { print n " tests passed"; exit n == 0 }' "$out/rust.log"; }
rust_rules() { cargo fmt --all --check && cargo clippy -q --workspace --all-targets --locked -- -D warnings && cargo xtask check; }

command -v cargo > /dev/null || PATH="$HOME/.rustup/toolchains/$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)-aarch64-apple-darwin/bin:$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH"
part "rust tests" rust_tests
part "rust rules" rust_rules
part "package tests" package_tests
part "nothing personal" scripts/check-private.sh
for script in check-private heavy check-offline update install make-release; do part "$script test" bash "scripts/tests/$script-test.sh"; done
finish
if [ "$level" = --quick ]; then
  part "rust app, offline" rust_app
  part "release build, offline" offline_app
else
  part "signing test" bash scripts/tests/signing-test.sh
  part "app test" bash scripts/tests/app-test.sh
  finish
  part "rust app, offline" rust_app
  part "release build, offline" offline_app
fi
finish

if [ "$level" = --full ] && [ "$failed" -eq 0 ]; then
  Lab/engine-smoke.sh || failed=1
fi
[ "$failed" -eq 0 ] && echo "All checks passed." || echo "Something failed."
exit "$failed"
