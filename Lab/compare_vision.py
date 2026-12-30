"""Compares every tensor of two vision files of the same model that were converted by different people.

    /usr/bin/python3 -I Lab/compare_vision.py official.gguf community.gguf

The community file is the one the main engine can read. It names two layers the other way round (ffn_up, ffn_down) and
stores BF16 where the official one stores F16. Passes if all values are equal apart from that rounding.
Needs numpy, installed for /usr/bin/python3 (pip3 install --user numpy).
"""
import mmap
import site
import struct
import sys

sys.path.append(site.getusersitepackages())      # -I leaves it out
import numpy as np  # noqa: E402

F32, F16, BF16 = 0, 1, 30
SCALARS = {0: "B", 1: "b", 2: "H", 3: "h", 4: "I", 5: "i", 6: "f", 7: "?", 10: "Q", 11: "q", 12: "d"}


class File:
    def __init__(self, path):
        with open(path, "rb") as file:
            self.data = mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ)
        assert self.data[:4] == b"GGUF", f"{path} is not a GGUF file"
        self.at = 4
        _, count, keys = self.take("I"), self.take("Q"), self.take("Q")
        self.keys = {self.text(): self.value(self.take("I")) for _ in range(keys)}
        self.tensors = {}
        for _ in range(count):
            name, dims = self.text(), self.take("I")
            shape = [self.take("Q") for _ in range(dims)]
            self.tensors[name] = (shape, self.take("I"), self.take("Q"))
        step = self.keys.get("general.alignment", 32)
        self.start = (self.at + step - 1) // step * step

    def take(self, code):
        value = struct.unpack_from("<" + code, self.data, self.at)[0]
        self.at += struct.calcsize("<" + code)
        return value

    def text(self):
        size = self.take("Q")
        self.at += size
        return self.data[self.at - size:self.at].decode("utf-8")

    def value(self, kind):
        if kind == 8:
            return self.text()
        if kind == 9:
            inner, size = self.take("I"), self.take("Q")
            return [self.value(inner) for _ in range(size)]
        return self.take(SCALARS[kind])

    def floats(self, name):
        shape, kind, offset = self.tensors[name]
        size, at = int(np.prod(shape)), self.start + offset
        if kind == F32:
            return np.frombuffer(self.data, "<f4", size, at)
        if kind == F16:
            return np.frombuffer(self.data, "<f2", size, at).astype(np.float32)
        if kind == BF16:
            return (np.frombuffer(self.data, "<u2", size, at).astype(np.uint32) << 16).view(np.float32)
        raise SystemExit(f"{name} has the unexpected type {kind}")


def swapped(name):
    if "ffn_up" in name:
        return name.replace("ffn_up", "ffn_down")
    return name.replace("ffn_down", "ffn_up")


official, community = File(sys.argv[1]), File(sys.argv[2])
print("projector:", official.keys.get("clip.projector_type") or official.keys.get("clip.vision.projector_type"), "→",
      community.keys.get("clip.projector_type") or community.keys.get("clip.vision.projector_type"))
same = renamed = 0
worst, worst_name, bad, used = 0.0, "", [], set()
for name in official.tensors:
    mine = official.floats(name)
    best = None
    for other in dict.fromkeys([name, swapped(name)]):
        if other in community.tensors and sorted(community.tensors[other][0]) == sorted(official.tensors[name][0]):
            gap = float(np.max(np.abs(mine - community.floats(other)))) if mine.size else 0.0
            if best is None or gap < best[0]:
                best = (gap, other)
    if best is None or not best[0] <= 1e-6:
        bad.append((name, best))
        continue
    used.add(best[1])
    same += best[1] == name
    renamed += best[1] != name
    if best[0] > worst:
        worst, worst_name = best
print(f"{len(official.tensors)} tensors: {same} equal under the same name, {renamed} equal with ffn_up and ffn_down swapped")
print(f"largest difference {worst:.2e} in {worst_name or 'none'}")
print("only in the community file:", sorted(set(community.tensors) - used))
for name, best in bad[:10]:
    print("DIFFERENT:", name, best)
print("PASS" if not bad else f"FAIL: {len(bad)} tensors differ")
sys.exit(bool(bad))
