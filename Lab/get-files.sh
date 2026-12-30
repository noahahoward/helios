#!/bin/bash
# Gets the model files the runtime proof needs, into the folder Helios itself will use later. All at the same time.
#
#   Lab/get-files.sh              all three, 23.4 GB. Run that through scripts/heavy.sh
#   Lab/get-files.sh mmproj       only files with "mmproj" in the name
#   Lab/get-files.sh toy          only the toy model for Lab/templates.py, 47 MB, into Lab/out
#
# It continues where it stopped, and a file only loses its .part ending after its checksum matched, so a file without
# that ending is complete.
set -euo pipefail
models="$HOME/Library/Application Support/Helios/Models"
only=${1:-}

get() {                                      # get <repository> <revision> <path> <bytes> <sha256>
  local file="$models/$1/$2/$3" name
  name=$(basename "$3")
  [[ "$name" == *"$only"* ]] || return 0
  if [ -f "$file" ] && [ "$(stat -f %z "$file")" = "$4" ]; then echo "$name: already complete"; return; fi
  mkdir -p "$(dirname "$file")"
  echo "$name: downloading $(($4 / 1000000)) MB"
  curl --fail --location --silent --show-error --retry 5 --retry-connrefused --continue-at - \
    --output "$file.part" "https://huggingface.co/$1/resolve/$2/$3"
  echo "$5  $file.part" | shasum -a 256 --check --status || { echo "$name: wrong checksum, delete $file.part and try again" >&2; exit 1; }
  mv "$file.part" "$file"
  echo "$name: complete, checksum matches"
}

if [ "$only" = toy ]; then
  models=$(cd "$(dirname "$0")" && pwd)/out; only=""
  get ggml-org/tinygemma3-GGUF c287502cd9e278dac8eed805c112cce5d0081e0b tinygemma3-Q8_0.gguf \
    47227552 7566ae7219c93ea2ecc692a931ee122d30c55261d0e2c3347acb8b939d2e9abd
  exit
fi

official=002d2dcc2976b2a8619b6ee9d8fd6e9898a9557b
get openbmb/MiniCPM-o-5_5-gguf $official MiniCPM-o-5_5-Q4_K_M.gguf \
  21166323776 20988ab7be8e2236c7d6fd3eed3647bb2ff240d09a8c02a3c0e94f63d194389b & jobs="$!"
get prithivMLmods/MiniCPM-o-5_5-GGUF 9102e5e0df3d1efe54c89254045e0241bd08fb61 MiniCPM-o-5_5.mmproj-bf16.gguf \
  1119576032 b5f5f8ccbc5bf5728ff40bcc1ad3f926992f8f475b726b1416a0430cbb0d403e & jobs="$jobs $!"
get openbmb/MiniCPM-o-5_5-gguf $official vision/MiniCPM-o-5_5-vision-F16.gguf \
  1106898496 f7db92342114362372ad502159ff1ed2f457c04d2de0145a48ad57bfed8c7d6b & jobs="$jobs $!"

failed=0
for job in $jobs; do wait "$job" || failed=1; done
exit "$failed"
