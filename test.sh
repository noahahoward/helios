#!/bin/bash
# Runs the checks of Helios.
#
#   ./test.sh --quick          Rust tests and rules, scripts, nothing personal, and an app that cannot go online. Before every push
#   ./test.sh                  the same, and what is in a built and signed app
#   ./test.sh --full           the same, a real install and uninstall in a folder of its own beside this one, and a real model in the
#                              engine. Before every push. Needs an agreed time: HELIOS_HEAVY_OK="who agreed, when" ./test.sh --full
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
# Builds, signs and checks the app: no home folder in it, and no way online.
rust_app() { HELIOS_OUT="$out/rust" HELIOS_JOBS=4 ./build-mac.sh debug; }

rust_tests() { cargo test -q --workspace --locked 2>&1 | tee "$out/rust.log" | grep -E "FAILED|panicked|^error" -A 8; grep -qE "FAILED|^error" "$out/rust.log" && return 1; awk '/^test result: ok/ { n += $4 } END { print n " tests passed"; exit n == 0 }' "$out/rust.log"; }
rust_rules() { cargo fmt --all --check && cargo clippy -q --workspace --all-targets --locked -- -D warnings && cargo xtask check; }

command -v cargo > /dev/null || PATH="$HOME/.rustup/toolchains/$(sed -n 's/^channel = "\(.*\)"/\1/p' rust-toolchain.toml)-aarch64-apple-darwin/bin:$HOME/.rustup/toolchains/stable-aarch64-apple-darwin/bin:$PATH"
part "rust tests" rust_tests
part "rust rules" rust_rules
part "nothing personal" scripts/check-private.sh
for script in check-private check-app heavy check-offline update install uninstall make-release keep-pages trials; do part "$script test" bash "scripts/tests/$script-test.sh"; done
finish
if [ "$level" = --quick ]; then
  part "rust app, offline" rust_app
else
  part "signing test" bash scripts/tests/signing-test.sh
  part "app test" bash scripts/tests/app-test.sh      # a debug and a release build, each checked to be offline
fi
# Builds everything once more from nothing, so it goes on while the others are at it.
[ "$level" != --full ] || part "real install and uninstall" scripts/tests/real-install-test.sh
finish

if [ "$level" = --full ] && [ "$failed" -eq 0 ]; then
  Lab/engine-smoke.sh || failed=1
fi
[ "$failed" -eq 0 ] && echo "All checks passed." || echo "Something failed."
exit "$failed"
