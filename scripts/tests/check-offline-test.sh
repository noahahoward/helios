#!/bin/bash
# Gives scripts/check-offline.sh small apps that can and cannot go online.
set -uo pipefail
script="$(cd "$(dirname "$0")/.." && pwd)/check-offline.sh"
work=$(mktemp -d "${TMPDIR:-/tmp}/check-offline.XXXXXX"); trap 'rm -rf "$work"' EXIT
passed=0; failed=0
app() {                                      # app <name> <code> [name of the program]
  mkdir -p "$work/$1.app/Contents/MacOS"
  printf '%s\n' "$2" > "$work/$1.swift"
  swiftc -O "$work/$1.swift" -o "$work/$1.app/Contents/MacOS/${3:-$1}"
}
expect() {                                   # expect <what> <wanted exit code> <wanted text> <app>
  local out code
  out=$(bash "$script" "$4" 2>&1); code=$?
  if [ "$code" -eq "$2" ] && [[ "$out" == *"$3"* ]]; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED: $1 (exit $code): $out"; fi
}
app quiet 'import Foundation; print(FileManager.default.currentDirectoryPath)' &
app talks 'import Foundation; let t = URLSession.shared.dataTask(with: URL(string: "https://example.com")!); t.resume()' &
app looks 'import Darwin; var r: UnsafeMutablePointer<addrinfo>?; print(getaddrinfo("example.com", "80", nil, &r))' &
app links 'import Network; print(NWEndpoint.Port.https)' &
wait
expect "an app without network code passes" 0 "cannot go online" "$work/quiet.app"
expect "one that loads web pages does not" 1 "URLSession" "$work/talks.app"
expect "one that looks up addresses does not" 1 "getaddrinfo" "$work/looks.app"
expect "one that links the network library does not" 1 "Network.framework" "$work/links.app"
expect "no app is no pass" 2 "" "$work/nothing.app"
echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
