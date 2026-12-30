#!/bin/bash
# Builds an engine from its pinned source (pins.env). Fetches that one commit and nothing else.
#
#   Engines/build.sh main        fetch, build, collect and check llama-server
#   Engines/build.sh fetch main  only get the source
#   Engines/build.sh check main  only check what is in Engines/out
#
# Needs cmake, ninja and jq. Uses every CPU core for a few minutes, so on a shared Mac run it through scripts/heavy.sh.
set -euo pipefail
cd "$(dirname "$0")"
source pins.env
unset $(git rev-parse --local-env-vars)      # started by a git hook, the commands below would work on that repository

die() { echo "Engines: $1" >&2; exit 1; }

check() {
  local server=out/llama-server support=out/engine-support.json
  [ -x "$server" ] || die "$server is missing. Run Engines/build.sh main"
  "$server" --version 2>&1 | grep -q "${LLAMA_COMMIT:0:7}" || die "$server is not built from $LLAMA_TAG"
  otool -P "$server" | grep -q io.github.noahahoward.helios.engine || die "$server does not carry Engines/Info.plist"
  local foreign
  foreign=$(otool -L "$server" | tail -n +2 | awk '{ print $1 }' | grep -vE '^(/usr/lib/|/System/Library/)' || true)
  [ -z "$foreign" ] || die "$server needs libraries that a user's Mac does not have: $foreign"
  jq -e --arg build "$LLAMA_TAG" '.build == $build
    and (["qwen35moe", "qwen4exp", "muse-glimmer", "nemochonk", "qwen35"] - .architectures == [])
    and (["minicpmo5_5", "qwen3vl_merger", "muse-glimmer-1.5", "pixtral"] - .projectors == [])' "$support" > /dev/null ||
    die "$support is missing or does not list the models of the catalog"
  [ -s out/licenses/llama.cpp.txt ] || die "the licence texts are missing"
  echo "Main engine ready: $LLAMA_TAG, $(jq '.architectures | length' "$support") model types, $(du -h "$server" | cut -f1 | tr -d ' ')"
}

fetch() {                                    # fetch <folder> <repository> <commit>
  [ -d "src/$1/.git" ] || { git init -q "src/$1"; git -C "src/$1" remote add origin "$2"; }
  if [ "$(git -C "src/$1" rev-parse -q --verify HEAD || true)" != "$3" ]; then
    git -C "src/$1" fetch -q --depth 1 origin "$3"
    git -C "src/$1" checkout -q --detach "$3"
  fi
  [ "$(git -C "src/$1" rev-parse HEAD)" = "$3" ] || die "src/$1 is not at $3"
  [ -z "$(git -C "src/$1" status --porcelain)" ] || die "src/$1 has local changes. Delete the folder and fetch again"
}

build() {
  # Without the second line the builder's home folder would stand in the engine, and so in every download of Helios.
  local map="-ffile-prefix-map=$PWD/src/="
  cmake -S src/llama.cpp -B build/main -G Ninja -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_C_FLAGS="$map" -DCMAKE_CXX_FLAGS="$map" -DCMAKE_OBJC_FLAGS="$map" -DCMAKE_ASM_FLAGS="$map" \
    -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET=27.3 -DBUILD_SHARED_LIBS=OFF \
    -DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON -DGGML_NATIVE=OFF -DGGML_OPENMP=OFF \
    -DLLAMA_OPENSSL=OFF -DLLAMA_BUILD_UI=OFF -DLLAMA_USE_PREBUILT_UI=OFF -DLLAMA_SUBPROCESS=OFF \
    -DLLAMA_BUILD_TESTS=OFF -DLLAMA_BUILD_EXAMPLES=OFF -DLLAMA_BUILD_APP=OFF \
    -DLLAMA_BUILD_NUMBER="${LLAMA_TAG#b}" -DLLAMA_BUILD_COMMIT="${LLAMA_COMMIT:0:7}" \
    -DCMAKE_EXE_LINKER_FLAGS="-sectcreate __TEXT __info_plist $PWD/Info.plist"
  cmake --build build/main --target llama-server --parallel "${HELIOS_JOBS:-$(sysctl -n hw.ncpu)}"
}

names() {                                    # names <enum prefix> <file>: the quoted names of a C++ table, as JSON
  sed -nE "s/^ *\{ *$1[A-Z0-9_]+, *\"([^\"]+)\" *\},?.*$/\1/p" "$2" | grep -v '^(unknown)$' | jq -R . | jq -s 'unique'
}

collect() {
  local src=src/llama.cpp file
  rm -rf out/llama-server out/engine-support.json out/licenses
  mkdir -p out/licenses
  cp build/main/bin/llama-server out/llama-server
  jq -n --arg build "$LLAMA_TAG" --argjson architectures "$(names LLM_ARCH_ $src/src/llama-arch.cpp)" \
    --argjson projectors "$(names PROJECTOR_TYPE_ $src/tools/mtmd/mtmd-impl.h)" \
    '{architectures: $architectures, projectors: $projectors, build: $build}' > out/engine-support.json

  cp $src/LICENSE out/licenses/llama.cpp.txt
  cp $src/licenses/LICENSE-jsonhpp out/licenses/nlohmann-json.txt
  for file in cpp-httplib wuffs hash/sha256 hash/xxhash; do cp "$src/vendor/$file/LICENSE" "out/licenses/$(basename "$file").txt"; done
  cp $src/vendor/hash/rotate-bits/LICENSE.md out/licenses/rotate-bits.txt
  # These three carry their licence inside a source file.
  sed -n '/^This software is available as a choice/,/^\*\//p' $src/vendor/miniaudio/miniaudio.h | sed '$d' > out/licenses/miniaudio.txt
  sed -n '2,4p' $src/vendor/hash/sha1/sha1.c > out/licenses/sha1.txt
  sed -n '/This is free and unencumbered/,/^\*\//p' $src/vendor/sheredom/subprocess.h | sed '$d' > out/licenses/subprocess.h.txt
  for file in out/licenses/*; do grep -qiE 'permission|licen[cs]e|public domain' "$file" || die "$file is not a licence text"; done
}

case "${1:-}" in
  main) fetch llama.cpp "$LLAMA_REPO" "$LLAMA_COMMIT"; build; collect; check ;;
  fetch) fetch llama.cpp "$LLAMA_REPO" "$LLAMA_COMMIT" ;;
  check) check ;;
  *) sed -n '2,9s/^# \{0,1\}//p' "$0" >&2; exit 64 ;;
esac
