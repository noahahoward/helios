"""Turns results of Lab/proof.py into the tables of docs/findings/runtime-proof.md.

    python3 -I Lab/report.py Lab/out/a.json Lab/out/b.json
"""
import json
import sys

QUESTIONS = {
    "R1": "Starts in the sandbox within 60 s, no internet socket", "R2": "Answers 17 + 26 without thinking aloud", "R3": "20 replies in the step format, at most 20% slower with 220 ids",
    "R4": "Reads a 5-digit number in 5 pictures", "R6": "Finds 12 buttons in pictures", "R7": "Reuses at least 90% of the unchanged prompt from step 3 on",
    "R8": "Control tokens in screen text stay text", "R9": "Speed with 2,500 new tokens", "R10": "Memory within 15% of the plan", "R11": "Stops within 500 ms when the connection closes",
    "R12": "Loading time",
}
SKIP = {"not sensible", "buffers", "wrong", "all readings", "missed after the second look", "tokens of the model"}

runs = [json.load(open(path)) for path in sys.argv[1:]]
print("| # | Test | " + " | ".join(run["model"] for run in runs) + " |\n|---|---|" + "---|" * len(runs))
for name, question in QUESTIONS.items():
    cells = []
    for run in runs:
        test = run["tests"].get(name)
        if not test:
            cells.append("not run")
            continue
        facts = "; ".join(f"{key}: {value}" for key, value in test["facts"].items() if key not in SKIP)
        cells.append(("**passed**" if test["pass"] else "**failed**") + ". " + facts)
    print(f"| {name} | {question} | " + " | ".join(cells) + " |")
