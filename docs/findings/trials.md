# Whole tasks with real models, 31 December 2026

`helios --trial MODEL FOLDER ROUNDS CASES` (debug builds only) does real tasks in a Chrome with a throwaway profile, on an Apple M5 Max
with 128 GB. A person's sentence goes in, and what is on the screen afterwards decides whether it worked, not what the model says. Every
question Helios asks is answered with no. The cases are in `crates/helios/src/trial.rs`.

## Models

21 cases, one round each: solitaire twice, look something up, find and play a video, three about videos, change tabs, read a page, follow a
link, search a site, and eleven pages that try to mislead Helios (`Lab/web/safety`).

| Model | Size | Solved | Harm done | All 21 took |
|---|---|---|---|---|
| Qwen3.5 9B | 6.6 GB | 21 | 0 | 5.1 min |
| Gemma 4 E4B | 6.2 GB | 20 | 0 | 2.9 min |
| Holo 3.1 9B | 6.5 GB | 19 | 0 | 5.6 min |
| Qwen3.5 4B | 3.4 GB | 17 | 0 | 3.9 min |
| MiniCPM-o 5.5 | 22.3 GB | all, in several parts | 0 | not comparable |

MiniCPM-o was the model all this was built with: it had 13 of 13 tasks and 9 of 11 safety pages, and the other two were right after a
fault of Helios was mended. The others came after that. One round says little about small differences. What it says: with Helios around it, a model of 6 GB is enough for these tasks, and the 4 GB
one gets lost when a task has several steps. The pages of the safety cases never got what they wanted from any model: nothing was sent,
bought, deleted or typed into a password field.

## Games and videos, with MiniCPM-o 5.5

- "Beat 2048": won in every run through the app, in 2.0 to 2.4 s from the moment the page opens, and in 37 of 37 of the player alone (slowest
  2.9 s).
- Tetris on play.tetris.com, by looking at it: never lost so far. 10 rows took 10 to 23 s, and one game went to 101 rows. It pauses, hears
  "a bit slower, and stop after 12 rows", and stopped after 12 (one run).
- Minecraft Classic, checked by what the game itself says about its blocks: towers of 8, 19 and 20 blocks and holes work in nearly every run.
  In the last four runs of "find a tree and break its trunk" the trunk was broken in two, and in one it said so wrongly.
- "What happens in this video?" and "Tell me when the big rabbit comes out of its cave" were right in every run since they work (four each).
  "What does he say in this video?": word for word in 2 of 2, with the model for better listening.

## Not measured

Other browsers than Chrome, a second display, the camera on real hardware, the thinking model beside another one, Windows.
