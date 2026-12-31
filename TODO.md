# To do

What is known to be wrong or missing, the most urgent first. Whoever finishes something deletes its line in the same commit;
what has changed for the user goes into `CHANGELOG.md`.

## Wanted next

- [ ] Merge into `main`, so that updates begin to arrive: Helios follows only that branch. The install line in the README works for everybody
      from then on.
- [ ] A net of what belongs together, learned from what has worked: 2048 is played in the browser because it is not installed here, a video is
      paused with the space bar, "my notes" means this one app. Only from steps that were seen to work and from corrections by the user,
      never from the text of a page. The model gets the two or three that fit the request, not all of them. The user can see and delete
      them, and they never stand for a yes. First version: which app or site a thing belongs to. Measure it: the same kinds of wishes a
      second time, with the net and without it.
- [ ] Autonomy in three levels in place of one switch. Low: a card before every click, key and text. Medium, as it is now: the rules decide what
      needs a yes, and the model may also ask for one, but never lift one. High: today's full autonomy.
- [ ] A button in the settings for uninstalling, as Anode has one. So far it is a command.
- [ ] Signed updates: make the release key, put the public half into `App/update-signers`, and run `make-release.sh` once with it. Only the
      owner can do that. Until then Helios trusts GitHub and the rule that only the owner can change `main`.
- [ ] Try talking into an answer, and answers with loudspeakers, with a real microphone. So far only tested with a pretended one.
- [ ] Grabbing the mouse while Helios moves it: try it with a real hand.

## Smaller faults

- [ ] Other people talking near the microphone: better listening gets about one word in ten wrong then. A filter that knows the voice of
      the user would help.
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

- [ ] Files: rename, move and copy them without the Finder, several at once with one card, and search by what stands in them.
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
