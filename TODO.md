# To do

What is known to be wrong or missing, the most urgent first. Whoever finishes something deletes its line in the same commit;
what has changed for the user goes into `CHANGELOG.md`.

## Wanted next

Ideas from [BUA Dive](https://github.com/AliSharjeell/BUADive) (MIT), to be built our own way on the planner:

- [ ] **Begin while the user still speaks:** an app that is named first is opened early. Still missing: a new tab, and trying it with a real voice.
- [ ] **Changing one's mind** ("scratch that", "after that…", "first do this") with a real voice and on a real screen. So far the model sorts 39 of 40 such sentences
      right, and the rest is tested with a pretended screen.

And:

- [ ] Use without hands, with a real voice: a yes by voice, simple words, and a word now and then while something takes long. All of it is tested with a pretended
      microphone only. The same for
      the sentences that teach Helios a voice, which can be repeated after it instead of read.
- [ ] The light around the screen and the cursor in the colour of Helios: look at them on a real screen, and measure whether the light costs the model any speed.
- [ ] The orb that pulls itself out of the corner: try it with a real hand, and feel whether the taps of the trackpad are strong enough.
- [ ] Everything the best agents of this kind can do. First: pausing a film at the right picture while it plays, reacting to the camera.
- [ ] Use the computer like a very fast person, and open no windows of its own. Games such as 2048 are played in the default browser of the user, in
      front, with real keys. Today they open a small window of Helios, sometimes behind the others.
- [ ] Everyday requests, measured with the cases `day-*` and `kinds-*` of `helios --trial`: all 15 of `day-*` work
      now. Of `kinds-*` walking, turning and jumping in a game do not: it presses too short, and repeats a jump for ever. Then ten everyday tasks in the apps
      of the Mac, each checked at the end.
- [ ] Drawing on the screen: let the marks follow the window by what the system says about it, so that a slow app does not hold them up, and ask the app only
      about scrolling. An app that does not answer loses its marks today. Small diagrams are missing.
- [ ] Finding a moment in a film works for files in QuickTime Player. Still missing: films in the browser, where only the picture can be seen, other players, and
      things that happen "repeatedly".
- [ ] Working from the picture alone, as in iPhone Mirroring: find by what is written or drawn, press long, drag, and look after every step whether it worked.
- [ ] Other agents over MCP: try it with the real Claude Code and Codex, and with `helios --guest-trial FOLDER` on a real screen.
- [ ] "Only my voice" with a real microphone: does it still know the user on another day, with noise, with headphones? See `docs/findings/voiceprint.md`.
- [ ] The voice of the user out of a mix, when somebody talks at the same time. A filter that gets the voiceprint could do it.
- [ ] The net, second step: kinds of things and not only single words. All video players pause with the space bar, first person games move with
      the same keys. And which player and which site a game needs.
- [ ] Signed updates: make the release key, put the public half into `App/update-signers`, and run `make-release.sh` once with it. Only the
      owner can do that. Until then Helios trusts GitHub and the rule that only the owner can change `main`.
- [ ] Try talking into an answer, and answers with loudspeakers, with a real microphone. So far only tested with a pretended one.
- [ ] Grabbing the mouse while Helios moves it: try it with a real hand.

## Smaller faults

- [ ] Force quitting an app that hangs: try it with a real one.
- [ ] A beat in GarageBand, played on the keys and recorded there. The notes and the exact timing are done and tested without the app. What is missing: trying it on a real
      screen (`helios --music`), one track for each part, and saying "done" only if the notes really stand there.
- [ ] "Open the comments of the top story" sometimes opens the story itself and says that it was the comments. Offline, with the same page, the right link is chosen.
- [ ] Composing: melodies often follow the examples in the rules (`composer.rs`), and "a hard rock riff" becomes a whole song. 9 of 11 wishes get the right kind of piece.
- [ ] Try the microphone of the Mac with Bluetooth headphones on, and with the lid closed.
- [ ] Judging what was said (`helios --talk MODEL REPORT judge`): of 48 new sentences MiniCPM-o 5.5 gets 45 right and Qwen3.5 4B 43. The small one reacts to
      four things that were said to somebody else. When Helios ignores something, a small sign should say so.
- [ ] Saved actions: measure them in a real browser, and check the names of controls there.
- [ ] The thinking model: measured with puzzles only. Try it with jobs in apps, and find out whether the model that talks should also think by
      itself when it is stuck.
- [ ] The model's own ears and voice (MiniCPM-o 5.5), which need a second engine.
- [ ] The whole screen: try the Dock, Control Center and a question with a panel open on a real Mac.
- [ ] Measure what a closer look costs in time.
- [ ] Live picture: try it with a second display, a locked screen and Escape.
- [ ] Find out for each model whether it points well before it may click in the picture.
- [ ] Drag between two places in the picture.
- [ ] Measure how often small models are wrong about what their answer claims, and whether the list of English words is still needed.
- [ ] Qwen3.5 2B looks into the app in front too often (19 of 26 everyday sentences right, the others 22 to 26).
- [ ] What is said into an answer can begin with up to 0.8 s of Helios' own words.
- [ ] Text scrolled out of sight in a dialog of the system is not noticed.

- [ ] Files: copy them, rename by other rules than a name with a number, more than ten at once, the ones that are marked in the Finder, and search by what
      stands in them.
- [ ] Files that are opened: when nothing new comes to the front, Helios waits eight seconds before it goes on.
- [ ] Two wishes in one sentence: games and windows are cut out of it. The rest is left to the model, and only opening, reminders, notes and
      the volume are checked afterwards.
- [ ] Minecraft: finding things works about every second time, and once in four it says so wrongly. Even ground for a house is not always
      found, and other buildings than towers, houses and walls are left to the model.
- [ ] Vaults: the frame search is measured in Chrome only. Safari and Firefox lose the picture on long pages. Two ids of extensions for Edge
      are not confirmed, and extensions of Safari and Firefox are not known.
- [ ] What happens to the permissions of somebody who installed from a disk image when the first update comes.

- [ ] The camera on real hardware: the permission, the picture, and that it is off within 150 ms.
- [ ] What is heard in a film with music or noise: the model may invent words.

## Later

- [ ] Let the model use the separate browser window for fast jobs of its own. Before that: ask the browser itself whether anything on
      the page was not read (closed parts of a page, text made by its style sheet).
- [ ] Small programs the model writes for games and other fast things, with a list where they can be ended.
- [ ] Windows.
- [ ] First release with a disk image.
