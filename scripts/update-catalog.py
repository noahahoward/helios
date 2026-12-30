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

# name, what it is good for, maker, what it can do, licence, weights, vision file
MODELS = [
    ("Qwen3.5 2B", "The smallest. For simple questions and old Macs.", "Alibaba", "sees", "Apache-2.0",
     ("unsloth/Qwen3.5-2B-GGUF", "Qwen3.5-2B-Q4_K_M.gguf"), ("unsloth/Qwen3.5-2B-GGUF", "mmproj-F16.gguf")),
    ("Holo 3.1 4B", "Small, and made for using apps.", "H Company", "sees", "Apache-2.0",
     ("mradermacher/Holo-3.1-4B-GGUF", "Holo-3.1-4B.Q4_K_M.gguf"), ("mradermacher/Holo-3.1-4B-GGUF", "Holo-3.1-4B.mmproj-f16.gguf")),
    ("Qwen3.5 4B", "Quick answers with little memory.", "Alibaba", "sees", "Apache-2.0",
     ("unsloth/Qwen3.5-4B-GGUF", "Qwen3.5-4B-Q4_K_M.gguf"), ("unsloth/Qwen3.5-4B-GGUF", "mmproj-F16.gguf")),
    ("Gemma 4 E4B", "Sees and hears, and stays small.", "Google", "sees hears", "Apache-2.0",
     ("google/gemma-4-E4B-it-qat-q4_0-gguf", "gemma-4-E4B_q4_0-it.gguf"), ("google/gemma-4-E4B-it-qat-q4_0-gguf", "gemma-4-E4B-it-mmproj.gguf")),
    ("Holo 3.1 9B", "Made for using apps, and still light.", "H Company", "sees", "Apache-2.0",
     ("mradermacher/Holo-3.1-9B-GGUF", "Holo-3.1-9B.Q4_K_M.gguf"), ("mradermacher/Holo-3.1-9B-GGUF", "Holo-3.1-9B.mmproj-f16.gguf")),
    ("Qwen3.5 9B", "A good all-rounder.", "Alibaba", "sees", "Apache-2.0",
     ("unsloth/Qwen3.5-9B-GGUF", "Qwen3.5-9B-Q4_K_M.gguf"), ("unsloth/Qwen3.5-9B-GGUF", "mmproj-F16.gguf")),
    ("MiniCPM5 15B", "Very quick for its size. Reads text only.", "OpenBMB", "", "Apache-2.0",
     ("openbmb/MiniCPM5-15B-A2.5B-GGUF", "MiniCPM5-15B-A2.5B-Q4_K_M.gguf"), None),
    ("Muse-Glimmer 1.5 30B", "Careful and clever, but slow.", "Meta", "sees", "Apache-2.0",
     ("meta-models/Muse-Glimmer-1.5-30B-GGUF", "Muse-Glimmer-1.5-30B-INT4-Q4_K.gguf"), ("meta-models/Muse-Glimmer-1.5-30B-GGUF", "mmproj-Muse-Glimmer-1.5-30B-INT4.gguf")),
    ("MiniCPM-o 5.5", "Large and quick. Later it can hear and speak as well.", "OpenBMB", "sees", "Apache-2.0",
     ("openbmb/MiniCPM-o-5_5-gguf", "MiniCPM-o-5_5-Q4_K_M.gguf"), ("prithivMLmods/MiniCPM-o-5_5-GGUF", "MiniCPM-o-5_5.mmproj-bf16.gguf")),
]

# The first choice for its size, by the tests in docs/findings/models.md.
FIRST = ["Holo 3.1 4B", "Holo 3.1 9B"]


def ask(address):
    request = urllib.request.Request(f"https://huggingface.co/api/models/{address}", headers={"User-Agent": "Helios"})
    with urllib.request.urlopen(request, timeout=30) as answer:
        return json.load(answer)


def main():
    known, entries, support = {}, [], json.loads(ENGINE.read_text())
    for name, line, maker, can, licence, *wanted in MODELS:
        files, architecture = [], None
        for role, choice in zip(("weights", "vision"), wanted):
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
                        "first": name in FIRST, "architecture": architecture, "files": files})
    TARGET.write_text(json.dumps(entries, indent=1, ensure_ascii=False) + "\n")
    for entry in entries:
        print(f"{sum(f['bytes'] for f in entry['files']) / 1e9:6.1f} GB  {entry['name']}")


main()
