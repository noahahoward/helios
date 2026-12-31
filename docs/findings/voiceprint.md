# Telling the user from others

Measured on 2026-12-31 with public recordings: 40 people from LibriSpeech test-clean. Six sentences of one chapter to learn from, parts of
the other chapters to test. **Not measured yet: a real microphone, a real room, and the same person on another day.**

The network is WeSpeaker ResNet34-LM (26.5 MB, CC-BY-4.0). Ours in Rust gives the same voiceprints as the original (likeness 1.00000 where
both get the same sound) and takes about 80 ms for a sentence on an M5 Max.

Microphones give 24,000 to 48,000 samples a second and the network wants 16,000. The same speech at 24,000, 44,100 and 48,000 has a likeness of at
least 0.93 to itself at 16,000 (24 people), while the most similar stranger among them had 0.47.

How many strangers it finds if it may turn away the right person once in 100 times:

| Speech | Quiet | Fan, 10 dB | Another voice, 10 dB |
|---|---|---|---|
| 1 s | 93 % | 79 % | 35 % |
| 1.5 s | 99.7 % | 99 % | 96 % |
| 3 s | 100 % | 99.8 % | 99.6 % |

So with less than 1.5 seconds of speech Helios says nothing about who it was, and listens as before.

It uses a lower threshold than that, because not being heard is worse than one stranger more, who is still judged by what they say:

| Threshold | Right person turned away | Strangers found |
|---|---|---|
| **0.20** (used) | 0 to 0.34 % | 84 to 89 % |
| 0.25 | 0 to 1.0 % | 92 to 95 % |
| 0.30 | 0 to 1.7 % | 96 to 98 % |

People who sound alike reach about 0.35. A copy of a voice made by a speaking model reaches 0.7 and more and is taken for the person. That is no way
around an approval: those are given on the screen only.
