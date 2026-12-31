# To do

What is known to be wrong or missing, the most urgent first. Whoever finishes something deletes its line in the same commit;
what has changed for the user goes into `CHANGELOG.md`.

## Wanted next

- [ ] Merge into `main`, so that updates begin to arrive: Helios follows only that branch.
- [ ] `install.sh`, one line for people who want to build Helios themselves. The README names it already.
- [ ] Signed updates: Helios takes only versions that carry a signature of the owner's key. Today it trusts GitHub and the rule
      that only the owner can change `main`.
- [ ] Try talking into an answer, and answers with loudspeakers, with a real microphone. So far only tested with a pretended one.
- [ ] Grabbing the mouse while Helios moves it: try it with a real hand.

## Smaller faults

- [ ] A browser that Helios has asked for its pages keeps them readable until it is closed, which costs it some memory. Undo that
      when Helios has not used it for a while.
- [ ] With better listening switched on, Helios still asks for the permission to use the dictation of the Mac, which it then does not need.
- [ ] Other people talking near the microphone: better listening gets about one word in ten wrong then. A filter that knows the voice of
      the user would help.
- [ ] Ask a browser for its page already when the bar opens over it. The first look at one takes about two seconds.
- [ ] Talking during a task: the answer does not see what came of each step, and does not remember the last exchange.
- [ ] Try the microphone of the Mac with Bluetooth headphones on, and with the lid closed.
- [ ] Judging what was said, with Qwen3.5 4B: 36 of 40 right. A remark without a request is sometimes taken for mumbling.
- [ ] Suggest a stronger model to people whose computer has room for it: Qwen3.5 4B gets lost in tasks with several steps.
- [ ] Saved actions: measure them in a real browser, check the names of controls there, and treat wishes in nearly the same words alike.
- [ ] The thinking model: measure how much memory both take together, and how much better hard jobs get.
- [ ] Answers sometimes invent facts about a page, such as a rating nobody gave.
- [ ] The model's own ears and voice (MiniCPM-o 5.5), which need a second engine.
- [ ] Choose the language you speak in the settings. Until then it is the one of the Mac.
- [ ] Started at login, Helios opens its window. It should come up as quietly as after an update.
- [ ] The whole screen: try the Dock, Control Center and a question with a panel open on a real Mac.
- [ ] List the menu bar symbols of other apps as well.
- [ ] Vaults open as a web page or as an extension of the browser: recognise the well-known ones and look away.
- [ ] A window that asks not to be captured is left out of the picture, but its text can still be read. Try both with a real one.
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

## Later

- [ ] Let the model use the separate browser window for fast jobs of its own. Before that: ask the browser itself whether anything on
      the page was not read (closed parts of a page, text made by its style sheet).
- [ ] Games in real time by looking at them, while the user gives directions: Tetris first, then Terraria and Minecraft.
- [ ] Watch a video and answer questions about it.
- [ ] Small programs the model writes for games and other fast things, with a list where they can be ended.
- [ ] Wait for a missing permission instead of ending the task.
- [ ] Rules for names of buttons in other languages than English.
- [ ] Push to talk.
- [ ] Windows.
- [ ] Remove the old Swift app.
- [ ] First release with a disk image.
