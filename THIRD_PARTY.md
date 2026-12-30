# Work by others

## Inside the app

| Project | Licence | Used for |
|---|---|---|
| [llama.cpp](https://github.com/ggml-org/llama.cpp) with ggml and mtmd, built from the commit in `Engines/pins.env` | MIT | Runs the models |
| cpp-httplib, nlohmann/json, rotate-bits | MIT | Parts of llama.cpp |
| Wuffs | MIT or Apache-2.0 | Part of llama.cpp |
| xxHash | BSD-2-Clause | Part of llama.cpp |
| miniaudio, subprocess.h, SHA-1, SHA-256 | Public domain | Parts of llama.cpp |

Planned: [llama.cpp-omni](https://github.com/tc-mb/llama.cpp-omni) (MIT) for the optional voice of MiniCPM-o.

The full licence texts are copied from their sources by `scripts/third-party.sh` and ship inside the app.

## Files adapted from other projects

None yet. A file that is adapted is named here in the same commit, with its source and licence.

## Tools used to build Helios, not shipped

XcodeGen (MIT), create-dmg (MIT), CMake (BSD-3-Clause), Ninja (Apache-2.0).

Models are not part of Helios. Each has its own licence, which is shown before you download it.
