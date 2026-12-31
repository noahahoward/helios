#!/bin/bash
# Removes what builds and lab runs of this repository left behind, and nothing else. Models and the finished engine stay.
#
#   scripts/clean.sh        takes no arguments
set -euo pipefail
[ $# -eq 0 ] || { sed -n '2,4s/^# \{0,1\}//p' "$0" >&2; exit 64; }
cd "$(dirname "$0")/.."
# The two .build folders are left over in clones from the time of the Swift app.
for folder in .build Packages/HeliosKit/.build Engines/src Engines/build Lab/out; do
  [ -d "$folder" ] || continue
  du -sh "$folder" | awk -v f="$folder" '{ print "removing " f " (" $1 ")" }'
  rm -rf "$folder"
done
