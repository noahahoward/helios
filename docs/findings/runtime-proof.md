# Two models on a real Mac

Measured on 2026-12-30 with `Lab/proof.py`: a Mac with M5 Max (40 GPU cores, 128 GB), macOS 27.3.1, llama.cpp b13812,
started exactly the way Helios will start it. Nothing else used the GPU. Both models are 4-bit versions.

**Both passed every test.** MiniCPM-o 5.5 is several times faster, so it stays the first choice for the main model.

| # | Test | MiniCPM-o 5.5 (Q4_K_M) | Muse-Glimmer-1.5-30B (INT4-Q4_K) |
|---|---|---|---|
| R1 | Starts in its sandbox, with no internet socket | yes, ready after 4.1 s | yes, ready after 3.1 s |
| R2 | 17 + 26, without thinking aloud | 43 | 43 |
| R3 | 20 steps in the strict format | 20 of 20 valid, 19 of 20 sensible | 20 of 20 valid, 19 of 20 sensible |
|  | … writing speed with 30 and with 220 controls on the screen | 122 and 121 tokens/s | 32 and 30 tokens/s |
| R4 | Reads a 5-digit number in a picture | 5 of 5 | 5 of 5 |
| R6 | Points at a button in a picture, first look | 12 of 12 | 12 of 12 |
|  | … after a second look at a close-up | 9 of 12 | 12 of 12 |
|  | … time for one answer | 0.52 s | 4.69 s |
| R7 | Reuses the unchanged part of a conversation, from step 3 on | 92% or more | 100%, but see below |
| R8 | Control tokens on the screen stay plain text | yes | yes |
| R9 | Reads | 3253 tokens/s | 427 tokens/s |
|  | Writes | 138.9 tokens/s | 23.3 tokens/s |
|  | First word after 2,500 new tokens | 0.77 s | 5.8 s |
| R10 | Memory with 65,536 tokens of context, measured and planned | 25.9 GB, 26.2 GB | 21.0 GB, 20.8 GB |
| R11 | Idle again after the connection closes | 24 ms | 103 ms |
| R12 | Loads, first and second time | 4.1 s, 1.5 s | 3.1 s, 1.4 s |

Files were already in the Mac's file cache, so a first load after a restart takes longer than these numbers.

## What follows from it

- **Pointing works.** We had found no published test of how well MiniCPM-o finds things in a picture. It hit 12 of 12
  buttons of 70 to 120 by 24 to 40 points at the first look, counting from 0 to 1000 as asked. A second look at a close-up
  made it worse (9 of 12), so Helios only uses it for models that need it.
- **Helios sends its step format as a grammar, not as a JSON schema.** The template of Muse-Glimmer writes a schema into the
  system text, about 2,700 tokens. Helios changes the schema at every step, because it names the controls on the screen, so
  the model would read everything again each time. In the test above the schema stayed the same, which hid this. A grammar
  adds nothing to the text of any model.
- **More controls on the screen do not slow the writing down.** So the list of controls can stay in the format, and a model
  cannot name one that does not exist.
- **The memory plan is right** to within 1%.
- **Stopping is quick:** the engine is idle 24 to 103 ms after Helios closes the connection.
- **The key for picture positions made no difference here.** Without `qwen35moe.rope.section_order`, MiniCPM-o read
  5 of 5 numbers and hit 12 of 12 buttons as well. Helios still sets it, because the
  model's own configuration asks for it and larger pictures may show a difference.

## Later runs on the same day

- **Tighter sandbox, own grammar, other controls at every step:** MiniCPM-o passed again, 19 of 20 sensible, 92 to 95% of the conversation reused.
- **Muse-Glimmer needed another way to take the format:** it writes a header before every reply. Helios now begins the reply and the engine continues it.
  6 of 6 tests passed, 19 of 20 sensible, 94 to 96% reused. With the JSON schema nothing was reused and every step took about 10 s.
- **Loading on demand:** with the files in the file cache MiniCPM-o gave its first answer 1.5 s after loading began, and was gone 0.1 s after it was ended.

## How each test works

`Lab/proof.py` has the code. R3 gives 20 short requests about a made-up Finder window, 10 of them with 220 controls. "Sensible"
means the step is one a person would accept. The one miss was the same for both models: asked to move a file into a folder,
they did not drag it at once but selected it or made a plan first. R6 draws three windows with four buttons each at random
places. R8 puts the model's own end-of-turn mark into the name of a button and checks that it is read as text.
