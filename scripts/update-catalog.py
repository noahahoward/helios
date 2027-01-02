#!/usr/bin/env python3
"""Fills crates/helios-models/catalog.json with the exact version, sizes and checksums from Hugging Face.

    python3 -I scripts/update-catalog.py

Which models Helios recommends is written by hand below. A model gets in only after it passed Lab/proof.py on a real computer
(docs/findings/models.md). Run this again to move to newer files; then the tests have to run again as well.
"""
import json
import sys
import urllib.request
from pathlib import Path

TARGET = Path(__file__).resolve().parent.parent / "crates/helios-models/catalog.json"
ENGINE = Path(__file__).resolve().parent.parent / "Engines/out/engine-support.json"

# name, what it is good for, maker, what it can do, licence, weights, vision file, and the file that guesses ahead
MODELS = [
    ("Qwen3.5 2B", "The smallest. For simple questions, not for using apps.", "Alibaba", "sees", "Apache-2.0",
     ("unsloth/Qwen3.5-2B-GGUF", "Qwen3.5-2B-Q4_K_M.gguf"), ("unsloth/Qwen3.5-2B-GGUF", "mmproj-F16.gguf")),
    ("Holo 3.1 4B", "Small and quick. Finds things on the screen.", "H Company", "sees", "Apache-2.0",
     ("mradermacher/Holo-3.1-4B-GGUF", "Holo-3.1-4B.Q4_K_M.gguf"), ("mradermacher/Holo-3.1-4B-GGUF", "Holo-3.1-4B.mmproj-f16.gguf")),
    ("Qwen3.5 4B", "The best small one in our tests. Quick, sees well and finds things on the screen.", "Alibaba", "sees", "Apache-2.0",
     ("unsloth/Qwen3.5-4B-GGUF", "Qwen3.5-4B-Q4_K_M.gguf"), ("unsloth/Qwen3.5-4B-GGUF", "mmproj-F16.gguf")),
    ("Gemma 4 E4B", "Quick and reads pictures, but does not find places on the screen.", "Google", "sees hears", "Apache-2.0",
     ("google/gemma-4-E4B-it-qat-q4_0-gguf", "gemma-4-E4B_q4_0-it.gguf"), ("google/gemma-4-E4B-it-qat-q4_0-gguf", "gemma-4-E4B-it-mmproj.gguf")),
    ("Holo 3.1 9B", "Sees well and finds things on the screen. Slower than the small ones.", "H Company", "sees", "Apache-2.0",
     ("mradermacher/Holo-3.1-9B-GGUF", "Holo-3.1-9B.Q4_K_M.gguf"), ("mradermacher/Holo-3.1-9B-GGUF", "Holo-3.1-9B.mmproj-f16.gguf")),
    ("Qwen3.5 9B", "The best in our tests, also when a task has several steps. Slower, and does not find places on the screen.", "Alibaba", "sees", "Apache-2.0",
     ("unsloth/Qwen3.5-9B-GGUF", "Qwen3.5-9B-Q4_K_M.gguf"), ("unsloth/Qwen3.5-9B-GGUF", "mmproj-F16.gguf")),
    ("MiniCPM5 15B", "The quickest. Reads text only.", "OpenBMB", "", "Apache-2.0",
     ("openbmb/MiniCPM5-15B-A2.5B-GGUF", "MiniCPM5-15B-A2.5B-Q4_K_M.gguf"), None),
    ("Muse-Glimmer 1.5 30B", "Careful and clever, but slow.", "Meta", "sees", "Apache-2.0",
     ("meta-models/Muse-Glimmer-1.5-30B-GGUF", "Muse-Glimmer-1.5-30B-INT4-Q4_K.gguf"), ("meta-models/Muse-Glimmer-1.5-30B-GGUF", "mmproj-Muse-Glimmer-1.5-30B-INT4.gguf"),
     ("meta-models/Muse-Glimmer-1.5-30B-GGUF", "dflash-Muse-Glimmer-1.5-30B-INT4-Q4_K.gguf")),
    ("MiniCPM-o 5.5", "Large and quick.", "OpenBMB", "sees", "Apache-2.0",
     ("openbmb/MiniCPM-o-5_5-gguf", "MiniCPM-o-5_5-Q4_K_M.gguf"), ("prithivMLmods/MiniCPM-o-5_5-GGUF", "MiniCPM-o-5_5.mmproj-bf16.gguf")),
]

# The first choice for its size, by the tests in docs/findings/models.md.
FIRST = ["Qwen3.5 4B"]
# And the one that comes before it from so many GB of memory on: docs/findings/trials.md.
FIRST_FROM = {"Qwen3.5 9B": 24}
# The one Helios points to where a light model is on and there is room for this one.
STRONGER = ["MiniCPM-o 5.5"]


def ask(address):
    request = urllib.request.Request(f"https://huggingface.co/api/models/{address}", headers={"User-Agent": "Helios"})
    with urllib.request.urlopen(request, timeout=30) as answer:
        return json.load(answer)


def main():
    known, entries, support = {}, [], json.loads(ENGINE.read_text())
    for name, line, maker, can, licence, *wanted in MODELS:
        files, architecture = [], None
        for role, choice in zip(("weights", "vision", "drafter"), wanted):
            if not choice:
                continue
            repo, path = choice
            if repo not in known:
                info = ask(repo)
                known[repo] = info, ask(f"{repo}/tree/{info['sha']}?recursive=true")
            info, tree = known[repo]
            found = [f for f in tree if f["path"] == path]
            if len(found) != 1:
                sys.exit(f"{name}: {path} matches {[f['path'] for f in found]} in {repo}")
            if role == "weights":
                architecture = info["gguf"]["architecture"]
            files.append({"role": role, "repo": repo, "revision": info["sha"], "path": found[0]["path"], "bytes": found[0]["size"], "sha256": found[0]["lfs"]["oid"]})
        if architecture not in support["architectures"]:
            sys.exit(f"{name}: the engine does not know {architecture}")
        entries.append({"name": name, "line": line, "maker": maker, "sees": "sees" in can, "hears": "hears" in can, "licence": licence,
                        "first": name in FIRST, **({"first_from": FIRST_FROM[name]} if name in FIRST_FROM else {}), "stronger": name in STRONGER, "architecture": architecture, "files": files})
    TARGET.write_text(json.dumps(entries, indent=1, ensure_ascii=False) + "\n")
    for entry in entries:
        print(f"{sum(f['bytes'] for f in entry['files']) / 1e9:6.1f} GB  {entry['name']}")


main()
