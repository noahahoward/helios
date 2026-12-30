"""Downloads models of the catalogue for the lab, into the folder Helios itself uses. Continues where it stopped.

    python3 -I Lab/get-models.py NAME...      parts of the names, for example "Holo" "Qwen3.5 4B"

More than 2 GB, so run it through scripts/heavy.sh.
"""
import hashlib
import json
import subprocess
import sys
from pathlib import Path

CATALOG = Path(__file__).resolve().parent.parent / "crates/helios-models/catalog.json"
MODELS = Path.home() / "Library/Application Support/Helios/Models"

for entry in json.loads(CATALOG.read_text()):
    if not any(name in entry["name"] for name in sys.argv[1:]):
        continue
    for file in entry["files"]:
        target = MODELS / file["repo"] / file["revision"] / file["path"]
        if target.exists() and target.stat().st_size == file["bytes"]:
            print(f"{entry['name']}: {target.name} is here already", flush=True)
            continue
        target.parent.mkdir(parents=True, exist_ok=True)
        part = target.with_name(target.name + ".part")
        address = f"https://huggingface.co/{file['repo']}/resolve/{file['revision']}/{file['path']}"
        subprocess.run(["curl", "--fail", "--location", "--silent", "--show-error", "--retry", "5", "--retry-connrefused", "--continue-at", "-", "--output", part, address], check=True)
        with part.open("rb") as data:
            if hashlib.file_digest(data, "sha256").hexdigest() != file["sha256"]:
                sys.exit(f"{target.name}: wrong checksum, delete the .part file and try again")
        part.rename(target)
        print(f"{entry['name']}: {target.name}, {file['bytes'] / 1e9:.1f} GB, checksum matches", flush=True)
