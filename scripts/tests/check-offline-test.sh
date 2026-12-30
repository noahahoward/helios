#!/bin/bash
# Gives scripts/check-offline.sh small apps that can and cannot go online.
set -uo pipefail
script="$(cd "$(dirname "$0")/.." && pwd)/check-offline.sh"
work=$(mktemp -d "${TMPDIR:-/tmp}/check-offline.XXXXXX"); trap 'rm -rf "$work"' EXIT
passed=0; failed=0
app() {                                      # app <name> <code> [name of the program]
  mkdir -p "$work/$1.app/Contents/MacOS" "$work/$1/App"
  echo 'print("nothing")' > "$work/$1/App/main.swift"
  printf '%s\n' "$2" > "$work/$1.swift"
  swiftc -O "$work/$1.swift" -o "$work/$1.app/Contents/MacOS/${3:-$1}"
}
expect() {                                   # expect <what> <wanted exit code> <wanted text> <app> <sources>
  local out code
  out=$(bash "$script" "$4" "$5" 2>&1); code=$?
  if [ "$code" -eq "$2" ] && [[ "$out" == *"$3"* ]]; then passed=$((passed + 1)); else failed=$((failed + 1)); echo "FAILED: $1 (exit $code): $out"; fi
}
app quiet 'import Foundation; print(FileManager.default.currentDirectoryPath)' &
app talks 'import Foundation; let t = URLSession.shared.dataTask(with: URL(string: "https://example.com")!); t.resume()' &
app looks 'import Darwin; var r: UnsafeMutablePointer<addrinfo>?; print(getaddrinfo("example.com", "80", nil, &r))' &
app links 'import Network; print(NWEndpoint.Port.https)' &
wait
expect "an app without network code passes" 0 "cannot go online" "$work/quiet.app" "$work/quiet"
expect "one that loads web pages does not" 1 "URLSession" "$work/talks.app" "$work/quiet"
expect "one that looks up addresses does not" 1 "getaddrinfo" "$work/looks.app" "$work/quiet"
expect "one that links the network library does not" 1 "Network.framework" "$work/links.app" "$work/quiet"
echo 'import Network' > "$work/quiet/App/extra.swift"
expect "network code in the sources is found" 1 "extra.swift:1" "$work/quiet.app" "$work/quiet"
echo '// import Network would be wrong here' > "$work/quiet/App/extra.swift"
expect "a comment about it is fine" 0 "" "$work/quiet.app" "$work/quiet"
expect "no app is no pass" 2 "" "$work/nothing.app" "$work/quiet"
echo "$passed passed, $failed failed"
[ "$failed" -eq 0 ]
