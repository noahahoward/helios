#!/bin/bash
# Starts the engine in its sandbox with a real model and asks it one question. Takes the smallest model Helios finds.
set -uo pipefail
cd "$(dirname "$0")/.."
smallest=""
while IFS= read -r file; do
  size=$(stat -L -f %z "$file")
  if [ -z "$smallest" ] || [ "$size" -lt "$bytes" ]; then smallest=$file; bytes=$size; fi
done < <(find -L "$HOME/Library/Application Support/Helios/Models" "${HF_HUB_CACHE:-$HOME/.cache/huggingface/hub}" -name '*.gguf' -size +500M \
  -not -iname '*mmproj*' -not -iname '*vision*' -not -iname '*audio*' -not -iname '*tts*' -not -name '*-of-*' 2>/dev/null)
[ -n "$smallest" ] || { echo "No model on this Mac to try the engine with." >&2; exit 1; }
memory=$((bytes / 1000000000 + 6))
echo "Trying the engine with $(basename "$smallest"), about $memory GB of memory"
extra=()
[[ "$smallest" == *MiniCPM-o* ]] && extra=(--override qwen35moe.rope.section_order=str:zyxt)
scripts/heavy.sh --what "engine smoke test" --mem "$memory" --disk 0 --minutes 2 --ok "${HELIOS_HEAVY_OK:-}" -- \
  python3 -I Lab/proof.py --weights "$smallest" --name smoke --tests R1,R2,R11 ${extra[@]+"${extra[@]}"} --out Lab/out/smoke.json | tee /dev/stderr | grep -q '^3 passed, 0 failed'
