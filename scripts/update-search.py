#!/usr/bin/env python3
"""Fills crates/helios-models/search.json: every part of the web search with its exact version, address, size and checksum.

    python3 -I scripts/update-search.py          needs uv

Helios fetches the parts from their makers when somebody presses Install web search. Nothing is built or changed by us. Run this
to move to newer versions; afterwards the search has to be tried again (helios --search in a debug build).
"""
import hashlib
import json
import re
import subprocess
import tempfile
import urllib.request
from pathlib import Path

TARGET = Path(__file__).resolve().parent.parent / "crates/helios-models/search.json"
PYTHON, SYSTEM = "3.13", "aarch64-apple-darwin"


def get(address):
    request = urllib.request.Request(address, headers={"User-Agent": "Helios"})
    with urllib.request.urlopen(request, timeout=60) as answer:
        return answer.read()


def main():
    parts = []
    release = json.loads(get("https://api.github.com/repos/astral-sh/python-build-standalone/releases/latest"))
    python = next(a for a in release["assets"] if re.fullmatch(rf"cpython-{re.escape(PYTHON)}\.\d+\+\d+-{SYSTEM}-install_only_stripped\.tar\.gz", a["name"]))
    parts.append({"name": "Python " + python["name"].split("-")[1].split("+")[0], "licence": "PSF-2.0", "address": python["browser_download_url"],
                  "bytes": python["size"], "sha256": python["digest"].removeprefix("sha256:"), "into": "", "strip": 0})
    commit = json.loads(get("https://api.github.com/repos/searxng/searxng/commits/master"))["sha"]
    address = f"https://codeload.github.com/searxng/searxng/tar.gz/{commit}"
    source = get(address)
    parts.append({"name": f"SearXNG {commit[:7]}", "licence": "AGPL-3.0", "address": address, "bytes": len(source), "sha256": hashlib.sha256(source).hexdigest(), "into": "searxng", "strip": 1})
    with tempfile.TemporaryDirectory() as folder:
        wanted = Path(folder, "requirements.txt")
        wanted.write_bytes(get(f"https://raw.githubusercontent.com/searxng/searxng/{commit}/requirements.txt"))
        lock = subprocess.run(["uv", "pip", "compile", wanted, "--python-version", PYTHON, "--python-platform", SYSTEM, "--only-binary", ":all:", "--quiet", "--no-header", "--no-annotate"],
                              check=True, capture_output=True, text=True).stdout
    for name, version in re.findall(r"^([a-z0-9_.-]+)(?:\[[^]]*\])?==(\S+)", lock, re.M):
        info = json.loads(get(f"https://pypi.org/pypi/{name}/{version}/json"))
        tag, wheels = "cp" + PYTHON.replace(".", ""), [f for f in info["urls"] if f["packagetype"] == "bdist_wheel"]
        fits = [f for f in wheels if f["filename"].endswith("-none-any.whl")] or [
            f for f in wheels if re.search(rf"-({tag}-{tag}|cp3\d+-abi3)-macosx_\d+_\d+_(arm64|universal2)\.whl$", f["filename"])]
        file = sorted(fits, key=lambda f: ("universal2" in f["filename"], f["filename"]))[0]
        licence = info["info"].get("license_expression") or next((c.split(" :: ")[-1] for c in info["info"]["classifiers"] if c.startswith("License ::")), info["info"].get("license") or "?")
        parts.append({"name": f"{name} {version}", "licence": licence[:60], "address": file["url"], "bytes": file["size"], "sha256": file["digests"]["sha256"], "into": "site", "strip": 0})
    TARGET.write_text(json.dumps(parts, indent=1) + "\n")
    print(f"{len(parts)} parts, {sum(part['bytes'] for part in parts) / 1e6:.0f} MB to download")
    print("licences:", ", ".join(sorted({part["licence"] for part in parts})))


main()
