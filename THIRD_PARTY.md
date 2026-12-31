# Work by others

## Inside the app

| Project | Licence | Used for |
|---|---|---|
| [llama.cpp](https://github.com/ggml-org/llama.cpp) with ggml and mtmd, built from the commit in `Engines/pins.env` | MIT | Runs the models |
| cpp-httplib, nlohmann/json, rotate-bits | MIT | Parts of llama.cpp |
| Wuffs | MIT or Apache-2.0 | Part of llama.cpp |
| xxHash | BSD-2-Clause | Part of llama.cpp |
| miniaudio, subprocess.h, SHA-1, SHA-256 | Public domain | Parts of llama.cpp |

Rust crates of the new version, each with the crates it needs (exact versions in `Cargo.lock`):

| Crate | Licence | Why |
|---|---|---|
| getrandom | MIT or Apache-2.0 | Random identifiers |
| ureq, native-tls | MIT or Apache-2.0 | Downloads in `helios-download`, servers outside that the user connects in `helios-connect`, nowhere else; encryption comes from the system |
| sha2 | MIT or Apache-2.0 | Checksums of downloaded models |
| rquickjs with [QuickJS-ng](https://github.com/quickjs-ng/quickjs) | MIT | Runs the small scripts a model writes, only in `helios-controller`, a program of its own that has no files and no network |
| raw-window-handle | MIT, Apache-2.0 or Zlib | Reaches the system window behind a Slint window |
| slint, slint-build | GPL-3.0 (also offered under other licences) | The windows, the same on macOS and Windows |
| objc2, objc2-app-kit, objc2-core-foundation, objc2-core-graphics, objc2-foundation, objc2-quartz-core, block2, dispatch2 | MIT, Zlib or Apache-2.0 | macOS from Rust |
| objc2-screen-capture-kit | MIT, Zlib or Apache-2.0 | Pictures of windows and displays, single ones and a running one, taken by macOS |
| objc2-vision | MIT, Zlib or Apache-2.0 | Reads the words in a picture, on the Mac itself |
| objc2-image-io | MIT, Zlib or Apache-2.0 | Pictures as JPEG for the models, without a picture library of our own |
| objc2-avf-audio | MIT, Zlib or Apache-2.0 | Microphone, loudspeaker and the voice of macOS |
| objc2-av-foundation | MIT, Zlib or Apache-2.0 | The camera, only while the user has switched it on, and reading film files |
| objc2-core-media, objc2-core-video | MIT, Zlib or Apache-2.0 | Frames and times of a film file the user asks about |
| objc2-speech | MIT, Zlib or Apache-2.0 | Turns speech into text with the dictation of macOS, on this computer only |
| objc2-exception-helper | MIT, Zlib or Apache-2.0 | Comes with objc2: the sound part of macOS throws at mistakes, which would end Helios |

Planned: [llama.cpp-omni](https://github.com/tc-mb/llama.cpp-omni) (MIT) for the optional voice of MiniCPM-o.

The full licence texts are copied from their sources by `scripts/third-party.sh` and ship inside the app.

## Fetched when somebody presses Install web search, not shipped

[SearXNG](https://github.com/searxng/searxng) (AGPL-3.0), [Python](https://github.com/astral-sh/python-build-standalone) (PSF-2.0) and the
Python packages SearXNG needs. They come unchanged from their makers and run as a program of their own. Every part with its
exact version, address and licence is in `crates/helios-models/search.json`.

## Files adapted from other projects

None yet. A file that is adapted is named here in the same commit, with its source and licence.

## Tools used to build Helios, not shipped

create-dmg (MIT), CMake (BSD-3-Clause), Ninja (Apache-2.0).

The network that tells voices apart, [WeSpeaker ResNet34-LM](https://huggingface.co/Wespeaker/wespeaker-voxceleb-resnet34-LM) by the WeSpeaker
authors, is licensed under CC-BY-4.0. It is downloaded unchanged when somebody sets up "Only my voice", and runs in our own code.

Models are not part of Helios. Each has its own licence, which is shown before you download it. The short clips in
`crates/helios-models/voices` were made with the voices they let you hear: Kokoro, Phonon, ZONOS3 Mini and Qwen3-TTS (Apache-2.0) and
Chatterbox Turbo (MIT).
