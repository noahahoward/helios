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

Helios uses a lower threshold than that, because not being heard is worse than one stranger more, who is still judged by what they say.
With one voiceprint it was 0.20:

| Threshold | Right person turned away | Strangers found |
|---|---|---|
| 0.20 | 0 to 0.34 % | 84 to 89 % |
| 0.25 | 0 to 1.0 % | 92 to 95 % |
| 0.30 | 0 to 1.7 % | 96 to 98 % |

People who sound alike reach about 0.35. A copy of a voice made by a speaking model reaches 0.7 and more and is taken for the person. It is no way
into an approval of anything that costs money, deletes or gives a secret away: those take a press. An ordinary card may be allowed by voice in a talk that began by
voice, and with "Only my voice" it takes a sentence long enough to know the voice by. A good copy of the voice would get that far.

## Through a bad microphone

Measured on 2026-12-31 with the same 40 people: eight sentences learned on the good recording, other sentences made to sound like bad microphones by
calculation. **No real cheap microphone was used.** Cheap: thin, with a hump, hiss 18 dB below the speech and a little distortion. Bluetooth: as in
a phone call, 300 to 3400 Hz. Awful: narrower, hiss 9 dB below the speech, strongly distorted.

Share of the right person's sentences that are turned away at the threshold of 0.20, and how many strangers are found:

| Microphone | Speech | Learned as today | Also learned from two worsened copies | Also 3 sentences on that microphone |
|---|---|---|---|---|
| Cheap | 1.5 s | 0.4 % (88 %) | 0 % (75 %) | 0 % (73 %) |
| Bluetooth | 1.5 s | 0.4 % (88 %) | 0 % (80 %) | 0 % (63 %) |
| Awful | 3 s | 1.7 % (90 %) | 0 % (76 %) | 0 % (67 %) |
| Awful | 1.5 s | **10 %** (92 %) | 0.8 % (82 %) | 0.4 % (74 %) |

So the sound of a voice survives most bad microphones, and only a really bad one makes Helios deaf to its user. Two worsened copies, made while the eight
sentences are read, mend that, without a profile for each microphone. They let more strangers through at the same threshold, so with them it can be higher:
losing 1 in 100 of the user's sentences they find 93 to 99 % of strangers through a cheap one or Bluetooth, and 84 to 94 % through an awful one. How loud somebody is does
depend on the microphone and has to be learned for each.

Since then the eight sentences give three voiceprints (as recorded, and two worsened copies made by Helios' own filters, which are not the ones
this table was made with), and the threshold is **0.25**. Measured with Helios' own code on 2026-12-31, two sentences of each person, turned away and strangers
found, with three voiceprints:

| Threshold | Quiet, 3 s | Cheap, 3 s | Bluetooth, 3 s | Awful, 3 s | Awful, 1.5 s |
|---|---|---|---|---|---|
| **0.25** (used) | 0 %, 93 % | 0 %, 87 % | 0 %, 86 % | 9 %, 92 % | 10 %, 94 % |
| 0.30 | 0 %, 97 % | 0 %, 93 % | 0 %, 93 % | 10 %, 96 % | 31 %, 97 % |
| 0.35 | 0 %, 99 % | 0 %, 97 % | 0 %, 97 % | 28 %, 99 % | 47 %, 99 % |

With one voiceprint the awful microphone loses 17 % (3 s) and 35 % (1.5 s) at 0.25. These are 58 sentences for each condition, so one of them is 1.7 %. The
measurement takes three and a half minutes, with LibriSpeech test-clean and the network file of the model:

    cargo build -p helios
    target/debug/helios --tell-apart FOLDER NETWORK
