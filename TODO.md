# To do

What is known to be wrong or missing, the most urgent first. Whoever finishes something deletes its line in the same commit;
what has changed for the user goes into `CHANGELOG.md`.

## Wanted next

- [ ] Merge into `main`, so that updates begin to arrive: Helios follows only that branch.
- [ ] Signed updates: make the release key, put the public half into `App/update-signers`, and run `make-release.sh` once with it. Only the
      owner can do that. Until then Helios trusts GitHub and the rule that only the owner can change `main`.
- [ ] `uninstall.sh`. The app has no way yet to take everything of itself away.
- [ ] Try talking into an answer, and answers with loudspeakers, with a real microphone. So far only tested with a pretended one.
- [ ] Grabbing the mouse while Helios moves it: try it with a real hand.

## Smaller faults

- [ ] Other people talking near the microphone: better listening gets about one word in ten wrong then. A filter that knows the voice of
      the user would help.
- [ ] Talking during a task: the answer does not see what came of each step, and does not remember the last exchange.
- [ ] Try the microphone of the Mac with Bluetooth headphones on, and with the lid closed.
- [ ] Judging what was said, with Qwen3.5 4B: 36 of 40 right. A remark without a request is sometimes taken for mumbling.
- [ ] Saved actions: measure them in a real browser, check the names of controls there, and treat wishes in nearly the same words alike.
- [ ] The thinking model: measure how much memory both take together, and how much better hard jobs get.
- [ ] Answers sometimes invent facts about a page, such as a rating nobody gave.
- [ ] The model's own ears and voice (MiniCPM-o 5.5), which need a second engine.
- [ ] The whole screen: try the Dock, Control Center and a question with a panel open on a real Mac.
- [ ] List the menu bar symbols of other apps as well.
- [ ] Measure what a closer look costs in time.
- [ ] Live picture: try it with a second display, a locked screen and Escape.
- [ ] Find out for each model whether it points well before it may click in the picture.
- [ ] Drag between two places in the picture.
- [ ] Two wishes in one sentence: Qwen3.5 4B often does only the first ("open the page and remind me").
- [ ] An answer that claims more than was done (one of two things) is not noticed.
- [ ] Measure how often small models are wrong about what their answer claims, and whether the list of English words is still needed.
- [ ] Qwen3.5 2B looks into the app in front too often (19 of 26 everyday sentences right, the others 22 to 26).
- [ ] What is said into an answer can begin with up to 0.8 s of Helios' own words.
- [ ] Text scrolled out of sight in a dialog of the system is not noticed.

- [ ] Minecraft: finding things works about every second time. Build houses and walls, not only towers. Steer while it plays, by voice.
- [ ] A video: hear what is said in it. Until now it only sees.
- [ ] Vaults: the frame search is measured in Chrome only. Safari and Firefox lose the picture on long pages. Two ids of extensions for Edge
      are not confirmed, and extensions of Safari and Firefox are not known.
- [ ] What happens to the permissions of somebody who installed from a disk image when the first update comes.

## Later

- [ ] Let the model use the separate browser window for fast jobs of its own. Before that: ask the browser itself whether anything on
      the page was not read (closed parts of a page, text made by its style sheet).
- [ ] Small programs the model writes for games and other fast things, with a list where they can be ended.
- [ ] Rules for names of buttons in other languages than English.
- [ ] Windows.
- [ ] First release with a disk image.
