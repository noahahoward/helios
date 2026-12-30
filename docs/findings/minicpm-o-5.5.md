# MiniCPM-o 5.5 on a Mac: what works, and through what

Checked on 2026-12-30, one day after the model's release, in the files and the source code named below. What was run on a
Mac is in [runtime-proof.md](runtime-proof.md).

The model can do more than any single engine offers today. So Helios uses llama.cpp for thinking, seeing and acting, and
OpenBMB's fork only for the model's own voice, which is optional and comes later.

| | The model itself | The GGUF files | llama.cpp b13812 | llama.cpp-omni | In Helios |
|---|---|---|---|---|---|
| Text | yes | yes | yes | yes | llama.cpp |
| Pictures, screenshots | yes | yes | yes, with another vision file | its chat ignores the model's picture layout | llama.cpp |
| Strict output format | yes | yes | yes, by JSON schema | only control tokens, not the arguments | llama.cpp |
| Hearing | yes | yes | no | yes | the fork, optional |
| Speaking | yes | yes | no | yes, one fixed voice | the fork, optional |
| Listening while speaking | yes | yes | no | yes, one conversation at a time | the fork, experimental |
| Video | as single frames | yes | several pictures in one message | one frame per second | llama.cpp |

## Things that go wrong without an error

- **The official vision file does not load in llama.cpp.** It calls its type `minicpmo5`, llama.cpp knows `minicpmo5_5`.
  A converted file by prithivMLmods works. All 459 tensors were compared with the official file
  (`Lab/compare_vision.py`): every value is equal, the largest difference is 3e-8 from rounding. 108 tensors only have the
  names `ffn_up` and `ffn_down` swapped, and one is new (`v.tok_embd_sep`).
- **The official language file lacks a key** (`qwen35moe.rope.section_order`). According to its source code, llama.cpp then
  counts the positions inside a picture in another order than the model was trained with, and says nothing. In our tests
  with small pictures the results were the same with and without it. Helios adds the key when it starts the model.
- **Older parts of a conversation cannot be cut out.** 30 of the 40 layers are recurrent. The engine keeps checkpoints and
  always makes one at the start of the last user message, so Helios only ever adds to a conversation and puts the current
  screen into the last message.
- **The fork's server is open to the network.** By default it listens on every address, asks for no password and writes
  sound and pictures to a temporary folder. Helios will only run a patched copy on a private socket.

## Files

| File | Size | Used for |
|---|---|---|
| `MiniCPM-o-5_5-Q4_K_M.gguf` from [openbmb/MiniCPM-o-5_5-gguf](https://huggingface.co/openbmb/MiniCPM-o-5_5-gguf) | 21.2 GB | thinking |
| `MiniCPM-o-5_5.mmproj-bf16.gguf` from [prithivMLmods/MiniCPM-o-5_5-GGUF](https://huggingface.co/prithivMLmods/MiniCPM-o-5_5-GGUF) | 1.1 GB | seeing |
| nine more from OpenBMB (`audio`, `tts`, `token2wav-gguf`, `vision`) | 3.5 GB | its own voice |

Licence of the model: Apache-2.0.
