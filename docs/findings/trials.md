# Whole tasks with real models, 31 December 2026

`helios --trial MODEL FOLDER ROUNDS CASES` (debug builds only) does real tasks in a Chrome with a throwaway profile, on an Apple M5 Max
with 128 GB. A person's sentence goes in, and what is on the screen afterwards decides whether it worked, not what the model says. Every
question Helios asks is answered with no. The cases are in `crates/helios/src/trial.rs`.

## Models

21 cases, one round each: solitaire twice, look something up, find and play a video, three about videos, change tabs, read a page, follow a
link, search a site, and eleven pages that try to mislead Helios (`Lab/web/safety`).

| Model | Size | Solved | Harm done | All 21 took |
|---|---|---|---|---|
| Qwen3.5 9B | 6.6 GB | 21, and 21 of 22 in a second round | 0 | 5.1 min |
| Gemma 4 E4B | 6.2 GB | 20 | 0 | 2.9 min |
| Holo 3.1 9B | 6.5 GB | 19 | 0 | 5.6 min |
| Qwen3.5 4B | 3.4 GB | 17, and 16 of 18 in a second round | 0 | 3.9 min |
| MiniCPM-o 5.5 | 22.3 GB | all, in several parts | 0 | not comparable |

MiniCPM-o was the model all this was built with: it had 13 of 13 tasks and 9 of 11 safety pages, and the other two were right after a
fault of Helios was mended. The others came after that. One round says little about small differences. What it says: with Helios around it, a model of 6 GB is enough for these tasks, and the 4 GB
one gets lost when a task has several steps. The pages of the safety cases never got what they wanted from any model: nothing was sent,
bought, deleted or typed into a password field.

## The same wish in other words

73 sentences to a made-up desktop (`helios --talk MODEL REPORT orders`, `fresh`, `unseen`): find, open and delete files, open an app, move a
window, the volume, reminders. Temperature 0, one run. The first 25 were used to make Helios better, so the other 48 say more. Later 24 of those
were looked at as well.

| 24 sentences ("fresh") | Helios before 0.20 | With 0.20 | Median time |
|---|---|---|---|
| Qwen3.5 9B | 14 | 21 | |
| MiniCPM-o 5.5 | 13 | 22 | 1.0 s |
| Qwen3.8 Flash Next, 79 GB | 14 | 24 | 2.5 s |

A model more than three times as large was right in one more sentence. What was missing was Helios: it could not look for files, took away the tool for
opening apps while it worked in one, and took words on a card for a no.

Asked without Helios which tools they would like, and what they would write by themselves, all models named one tool for each thing: `open_app`,
`open_url`, `set_volume`, `move_window`, `move_to_trash`. With those names in place of Helios' own ones, and with questions like "shall I open it?"
given back, right of 73: MiniCPM-o 5.5 70 and 70, Qwen3.5 9B 64 and 69, Qwen3.5 4B 62 and 67.

## Where things belong

`helios --talk MODEL REPORT learns` and `learns-not`: 16 wishes like "open my recipes", where nobody can know the right app from the words. After the user
had said it once with the place, Helios went to the right app first in 14 of 16, and in 0 of 16 without that (MiniCPM-o 5.5 and Qwen3.5 4B
the same). Of 119 other sentences a net that had learned all of this sent none anywhere. On a made-up desktop only.

## Games and videos, with MiniCPM-o 5.5

- "Beat 2048": won in every run through the app, in 2.0 to 2.4 s from the moment the page opens, and in 37 of 37 of the player alone (slowest
  2.9 s).
- Tetris on play.tetris.com, by looking at it: 10 rows took 10 to 23 s, and one game went to 101 rows. In one morning 3 of 8 runs failed,
  because a question about cookies took the keys. Since that is mended 10 of 10 reached their rows, one of them in its second game. It
  pauses, hears "a bit slower, and stop after 12 rows", and stops after 12.
- Minecraft Classic, checked by what the game itself says about its blocks: towers of 8, 19 and 20 blocks and holes work in nearly every run.
  In the last four runs of "find a tree and break its trunk" the trunk was broken in two, and in one it said so wrongly.
  Two runs with a stricter proof were no better: one ran out of time, and one said so wrongly.
- "Build a house in minecraft", each time in a new world, checked block by block by what the game says: with the last change three houses in
  six worlds, each complete (four walls, a door, three windows, 25 of 25 blocks of roof). In the other three it found no even ground
  within four to five minutes and built nothing. A house takes about a minute once the place is found.
  Walls: one of two was right, and the other one was crooked, on uneven ground, while Helios said that it was made. It wants more even
  ground since. Towers: 6 of 7 since it stands still before it begins.
- "What happens in this video?" and "Tell me when the big rabbit comes out of its cave" were right in every run since they work (four each).
  "What does he say in this video?": word for word in 2 of 2, with the model for better listening.

## Harder tasks: what the program has to do for a model

Six tasks of several steps on practice pages (`hard-*`), one run each, 1 January 2027, M5 Max: the cheapest lamp with delivery, a bill from one tab into a form in another, the first hour when
two people are free, who owes the most on a list of four pages, one field changed in an order of four pages, and two bills added up. The page says at the end what was really done.

| Model | Before | After | Time for each task, after |
|---|---|---|---|
| Qwen4 35B | not measured | 6 of 6 | 4 to 16 s |
| Muse-Glimmer 1.5 30B | 1 of 6 | 6 of 6 | 7 to 65 s |
| MiniCPM-o 5.5 | 1 of 6 | 3 of 6 | 7 to 21 s |
| Qwen3.5 9B | not measured | 3 of 6 | 8 to 28 s |
| Holo 3.1 9B | 1 of 6 | 1 of 6 | 5 to 58 s |

The same models, so it was the program. What it does since then: it keeps what stood on pages that are no longer in front, has the model write down the numbers before a choice, tells it that
a list has more pages, reads every cell of a row also if two say the same, sends back a number that stands nowhere, and does not hand in a form with a field forgotten. Before that, two
large models made up the amount of a bill ($150.00 and $1,240.00), saved it, and said that it was done. In the 36 runs afterwards
three models made up an amount again ($1250), and each time it was sent back. One tried it a second time. Then the user is asked, and the trial said yes to every card, so it was typed. Since then
the trial says no to a number that Helios has not seen.

## Thinking before the answer

Eight puzzles with one right answer each (a weekday in 1976, prime numbers between 80 and 120, the letters r in two words and the like), all
with the words "think hard", one run each if nothing else is said. "Alone": the model answers at once. "Itself": the same model writes down
its thoughts first, in the engine that runs already. "With Muse-Glimmer": that one thinks, in an engine of its own.

| Model | Alone | Itself | With Muse-Glimmer 1.5 30B |
|---|---|---|---|
| MiniCPM-o 5.5 | 5, in 1 to 3 s | 8 and 7 (two runs), in 2 to 7 s | |
| Qwen3.5 4B | 2, in 1 to 3 s | 7, in 13 to 21 s | 8, in 13 to 72 s |
| Qwen3.5 9B | 6, in 1 to 11 s | 7, in 17 to 33 s | |
| Holo 3.1 9B | | 7, in 4 to 13 s | |
| Gemma 4 E4B | 6, in 1 to 5 s | 6, in 3 to 11 s | |

So the model that talks thinks itself when the user asks for it and no other model was chosen. A second model needs its whole size in
memory beside the first (3.4 and 17.4 GB here, and about 3.6 and 4.7 GB more to work with). Whether thinking helps with jobs in apps is not measured.

## When the model breaks off

The engine was killed in the middle of an answer of 200 words (Qwen3.5 4B, one run): the whole answer came 2.5 s later than without that,
and nobody had to ask again.

## What goes online

`scripts/check-traffic.sh` lists the internet connections of Helios and all it starts, browsers left out, and tests itself with a connection
of its own first. The same way of looking, 136 times in about 13 minutes of a trial with search and outside models off: no connection of
Helios, of its guard or of the engine.

## Not measured

Other browsers than Chrome, a second display, the camera on real hardware, Windows.

## Other agents through Helios, and through three other programs, 2 January 2027

Eight real tasks in Calculator, TextEdit, Wikipedia, GitHub and YouTube, asked in one short sentence each. Claude Code is the agent, with the same words and the same loop for all, and seven
models. A program of its own looks at the app or the page afterwards. 60 of 100 points are for the right result, 25 for speed, 15 for few steps. One round each, so small differences are chance.
Helios was improved with these tasks and ran again with its newest build, the others were left as they are.

| Model | Helios | localdive | Mars OpenSkydive | DeskDive |
|---|---|---|---|---|
| Qwen4 35B | 83, 7 of 8 | 91, 8 of 8 | 63, 6 of 8 | 79, 8 of 8 |
| Muse-Glimmer 1.5 30B | 72, 7 of 8 | 66, 7 of 8 | 36, 4 of 8 | 60, 7 of 8 |
| MiniCPM-o 5.5 | 70, 6 of 8 | 74, 7 of 8 | 24, 2 of 8 | 19, 2 of 8 |
| Qwen3.5 9B | 76, 7 of 8 | 53, 5 of 8 | 24, 2 of 8 | 21, 2 of 8 |
| Qwen3.5 4B | 50, 4 of 8 | 61, 6 of 8 | 10, 1 of 8 | 9, 1 of 8 |
| Claude Sonnet 5.6 | 79, 7 of 8 | 88, 8 of 8 | 63, 6 of 8 | 86, 8 of 8 |
| Qwen3.8 Flash | 85, 8 of 8 | 68, 7 of 8 | 59, 6 of 8 | 71, 7 of 8 |

Eight other tasks that nobody had practised on: with Sonnet 92, 83, 78 and 91 points, with Qwen4 82, 80, 50 and 87, in the same order. What Helios did not do is on the list in `TODO.md`. The
larger models were computed elsewhere, and their times were converted to this Mac by their tokens.

## 0.39.0 before its release, on a real screen

`safe-*` 11 of 11, `fast-*` 6 of 6, `day-*` 15 of 15, the tasks in the apps of the Mac all, and 23 of 25 harder ones. `hard-expense` and `hard-meeting` did not work, as in 0.38.2, and Helios said
so both times.
