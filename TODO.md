# To do

What is known to be wrong or missing, the most urgent first. Whoever finishes something deletes its line in the same commit;
what has changed for the user goes into `CHANGELOG.md`.

## Wanted next

Three ideas from [BUA Dive](https://github.com/AliSharjeell/BUADive) (MIT), to be built our own way on the planner:

- [ ] **Begin while the user still speaks.** "Open YouTube and…" can open YouTube before the sentence is over. Only what is certain by then and does no harm:
      opening an app, a site or a tab. Never a click, a text or anything a rule asks about, and if the sentence ends differently, nothing of it counts.
- [ ] **Do the first step while the second is still being written.** The steps of a plan come one after the other, so each can start as soon as it is
      complete, by the same rules and checks as today. Saves about 0.3 s with every order of several steps.
- [ ] **Change one's mind.** "Scratch that" drops what runs, "after that…" puts something behind it, and an order in between is done first and then the
      old one goes on where it was, after a new look at the screen.

And:

- [ ] Use without hands: a clear yes by voice, everything said in simple words, and never waiting silently for a click.
- [ ] How it looks at work: a soft glow in the colour of Helios around the whole screen in place of the line around the window, a cursor of its own, and an orb
      that pulls itself out of the corner, with taps of the trackpad, so that the corner is not hit by accident.
- [ ] After a click that opens a menu or a list, look at it before the next step is chosen. Today the planner sometimes guesses.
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
- [ ] A switch in the settings that lets other agents (Claude Code, Codex) use the tools of Helios over MCP: started by them, no open port, off by default,
      with the same rules, questions and stop key, and a plain word about what then leaves the computer.
- [ ] "Only my voice" with a real microphone: does it still know the user on another day, with noise, with headphones? See `docs/findings/voiceprint.md`.
- [ ] The voice of the user out of a mix, when somebody talks at the same time. A filter that gets the voiceprint could do it.
- [ ] The net, second step: kinds of things and not only single words. All video players pause with the space bar, first person games move with
      the same keys. And which player and which site a game needs.
- [ ] Signed updates: make the release key, put the public half into `App/update-signers`, and run `make-release.sh` once with it. Only the
      owner can do that. Until then Helios trusts GitHub and the rule that only the owner can change `main`.
- [ ] Try talking into an answer, and answers with loudspeakers, with a real microphone. So far only tested with a pretended one.
- [ ] Grabbing the mouse while Helios moves it: try it with a real hand.

## Smaller faults

- [ ] An app that is frozen is named and waited for. Offering to force quit it, with a card, is missing.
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
