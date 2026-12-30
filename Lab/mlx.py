"""The same questions to a model in Apple's MLX, to compare with Lab/proof.py (R9, R10, R12).

    uv run --with mlx-lm python3 Lab/mlx.py FOLDER_WITH_THE_MODEL

It loads a model, so run it through scripts/heavy.sh.
"""
import statistics
import sys
import time

import mlx.core as mx
from mlx_lm import load, stream_generate


def loaded():
    began = time.monotonic()
    model, tokenizer = load(sys.argv[1])
    mx.eval(model.parameters())
    return model, tokenizer, time.monotonic() - began


def ask(text, limit):
    prompt = tokenizer.apply_chat_template([{"role": "user", "content": text}], add_generation_prompt=True, enable_thinking=False)
    began, first, last = time.monotonic(), None, None
    for last in stream_generate(model, tokenizer, prompt, max_tokens=limit):
        first = first or time.monotonic() - began
    return first, last


model, tokenizer, one = loaded()
print(f"loaded in {one:.1f} s", flush=True)
ask("Say hello.", 10)
runs = []
for turn in range(3):
    words = " ".join(f"item {turn}{number} costs {number * 7 % 90} euros;" for number in range(220))
    first, last = ask(f"Here is a list: {words}\nWrite a story of 300 words about the three most expensive ones.", 300)
    runs.append((last.prompt_tps, last.generation_tps, first))
    print(f"{last.prompt_tokens} tokens read at {last.prompt_tps:.0f}/s, {last.generation_tokens} written at {last.generation_tps:.1f}/s, first word after {first:.2f} s", flush=True)
print("median: read %.0f/s, written %.1f/s, first word %.2f s" % tuple(statistics.median(column) for column in zip(*runs)))
print(f"most memory: {mx.get_peak_memory() / 1e9:.1f} GB")
