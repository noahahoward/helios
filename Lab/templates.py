"""Does the reply format of Helios work with other models? Tries the chat template of every model that llama.cpp's source knows.

    Lab/get-files.sh toy && python3 -I Lab/templates.py

A toy model writes nonsense, so whatever is right in a reply comes from the rules and not from the model. It runs on the CPU
and takes half a minute. Run it whenever the engine is updated. Speech models have templates too, but nothing to say here.
"""
import collections
import concurrent.futures
import importlib.util
import json
import os
import shutil
import signal
import sys
from pathlib import Path

sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("proof", Path(__file__).with_name("proof.py"))
proof = importlib.util.module_from_spec(spec)
spec.loader.exec_module(proof)

TOY = proof.ROOT / "Lab/out/ggml-org/tinygemma3-GGUF/c287502cd9e278dac8eed805c112cce5d0081e0b/tinygemma3-Q8_0.gguf"
FOLDER = proof.ROOT / "Engines/src/llama.cpp/models/templates"
RUN = proof.ROOT / "Lab/out/run/templates"
SHORT = {"type": "string", "maxLength": 6}
FORMAT = {"oneOf": [{"type": "object", "properties": {"say": SHORT, "do": {"const": verb}, "expect": SHORT}, "required": ["say", "do", "expect"], "additionalProperties": False}
                    for verb in ("click", "look")]}
MESSAGES = [{"role": "system", "content": "You are Helios."}, proof.user("Task"), {"role": "assistant", "content": '{"say":"a","do":"look","expect":"b"}'}, proof.user("Screen")]
running = {}


def attempt(number, file):
    """How the format got through: direct, continued, schema, or what went wrong."""
    engine = proof.Engine(str(TOY), None, "", RUN / f"{number}.log", cpu=True, run=RUN / str(number), reads=[file],
                          more=["--chat-template-file", str(file), "--threads", "2", "--no-warmup", "--ctx-size", "8192"])
    running[number] = engine
    try:
        with engine:
            for seed in range(3):
                reply = engine.chat(MESSAGES, FORMAT, 80, temperature=1, seed=seed)
                if engine.how == "schema" and reply["thought"] and not reply["text"]:
                    continue                                  # here the model may think first, and a toy never stops thinking
                if not proof.fits(FORMAT, json.loads(reply["text"])):
                    return f"wrong reply: {reply['text'][:80]}"
            return engine.how
    except (RuntimeError, ValueError, SystemExit) as problem:
        return f"{problem}"[:200]


def stop(*_):
    for engine in running.values():
        if engine.process and engine.process.poll() is None:
            engine.process.kill()
    os._exit(143)


signal.signal(signal.SIGTERM, stop)
files = sorted(file for file in FOLDER.glob("*.jinja") if "tts" not in file.name.lower() and "asr" not in file.name.lower())
if not TOY.exists() or not files:
    sys.exit("Get the toy model with Lab/get-files.sh toy and the engine's source with Engines/build.sh fetch main")
RUN.mkdir(parents=True, exist_ok=True)
with concurrent.futures.ThreadPoolExecutor(8) as pool:
    found = dict(zip((file.stem for file in files), pool.map(attempt, range(len(files)), files)))
ways = collections.Counter(how for how in found.values() if how in ("direct", "continued", "schema"))
for how in ("continued", "schema"):
    print(f"{how}: " + ", ".join(name for name, value in found.items() if value == how))
broken = {name: how for name, how in found.items() if how not in ways}
for name, how in broken.items():
    print(f"FAILED {name}: {how}")
shutil.rmtree(RUN)
print(f"{len(files)} templates: " + ", ".join(f"{count} {how}" for how, count in ways.most_common()) + f", {len(broken)} failed")
sys.exit(bool(broken))
