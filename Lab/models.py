"""Runs Lab/proof.py for the models of the catalogue that are on this Mac, one after the other, and prints one line for each.

    python3 -I Lab/models.py [NAME...]        all, or those whose name contains one of these

It loads models, so run it through scripts/heavy.sh. The full results are in Lab/out/<name>.json.
"""
import json
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OWN = Path.home() / "Library/Application Support/Helios/Models"
SHARED = Path.home() / ".cache/huggingface/hub"
TESTS = "R2,R3,R4,R6,R7,R9,R10,R13,R12"


def find(file):
    own = OWN / file["repo"] / file["revision"] / file["path"]
    shared = SHARED.glob(f"models--{file['repo'].replace('/', '--')}/snapshots/*/{file['path']}")
    return next((path for path in [own, *shared] if path.exists() and path.stat().st_size == file["bytes"]), None)


for entry in json.loads((ROOT / "crates/helios-models/catalog.json").read_text()):
    name = entry["name"]
    if sys.argv[1:] and not any(part in name for part in sys.argv[1:]):
        continue
    files = {file["role"]: find(file) for file in entry["files"]}
    if None in files.values():
        print(f"{name}: not complete on this Mac", flush=True)
        continue
    out = ROOT / "Lab/out" / (name.lower().replace(" ", "-") + ".json")
    command = [sys.executable, "-I", ROOT / "Lab/proof.py", "--weights", files["weights"], "--name", name, "--tests", TESTS, "--out", out]
    command += ["--vision", files["vision"]] if "vision" in files else []
    command += ["--override", "qwen35moe.rope.section_order=str:zyxt"] if "MiniCPM-o" in name else []
    began = time.monotonic()
    done = subprocess.run(command, capture_output=True, text=True, timeout=400)
    print(f"== {name}: {done.stdout.strip().splitlines()[-1] if done.stdout.strip() else done.stderr.strip()[-300:]} ({time.monotonic() - began:.0f} s)", flush=True)
    for line in done.stdout.splitlines():
        if line.startswith("R"):
            print("  ", line[:330], flush=True)
