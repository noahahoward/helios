# To do

What is known to be wrong or missing, the most urgent first. Whoever finishes something deletes its line in the same commit;
what has changed for the user goes into `CHANGELOG.md`.

## Wanted next

Ideas from [BUA Dive](https://github.com/AliSharjeell/BUADive) (MIT), to be built our own way on the planner:

- [ ] **Begin while the user still speaks:** an app that is named first is opened early. Still missing: a new tab, and trying it with a real voice.
- [ ] **Changing one's mind** ("scratch that", "after that…", "first do this") with a real voice and on a real screen. So far the model sorts 39 of 40 such sentences
      right, and the rest is tested with a pretended screen.

Helios acts while somebody still speaks (the plan is made meanwhile since 0.40.0). First of all:

- [ ] With the recording of a real voice, on a real screen: how long after the last word something happens, and how often an app is opened that was not meant. With the words of the trials,
      said at speaking speed, 21 of 21 were right with and without it, and the time after the last word fell from 4.2 to 3.7 s.
- [ ] **Talking while Helios speaks.** What began while its own voice was to be heard is never carried out, and it asks to say it again: a page that it reads out could give orders, and of "don't delete
      everything" the first word could be missing. With a voice that is surely the user's (voiceprint) or a microphone that never hears Helios, such as headphones, it could count.
- [ ] "Send myself a text with my packing list" and "give me a report of twelve pages" are understood and not yet done well: the plan does not look at the list first, and the quick model says that it
      cannot write so much. For the stronger model, or the trained one.
- [ ] After the right video is open, the plan sometimes looks for it once more, which takes up to nine seconds.
- [ ] Whether a sentence is over (built in 0.40.0): try it on a real screen, and measure how often somebody who goes on after 0.4 s is cut off. The words alone, with MiniCPM-o: ten whole sentences of a real
      voice count as whole, and the ten pauses inside them as pauses (before: three). Of 134 sentences for Helios 122 begin at once, 9 wait for 2.5 s, 3 are taken for somebody else's. With
      Qwen3.5 9B: 9 of 10 whole, 8 of 10 pauses, 132 of 134. Not measured with the 4B.

Then faster answers. Each step stays only if the scores of the eight real tasks and of `day-*` do not fall:

- [ ] **Bare commands.** Measured with MiniCPM-o: 31 tokens in place of 44, and a plan in 0.25 s in place of 0.36 s, but names became sloppy ("click the link Climate in the list"). Try it again with the names
      in quotation marks. The sentence for the user comes last then, so that the first step is known after 0.1 s.
- [ ] **What types may begin earlier** than today, when the whole sentence is there and the plan is still written.
- [ ] **A model of about 9B that is trained on Helios**, for computers with 24 GB. Qwen3.5 9B does everyday tasks nearly as well as the large ones (14 of 15) and hard ones not (3 of 6, Muse-Glimmer 1.5
      all 6). So Muse-Glimmer does thousands of tasks on practice pages, only runs count whose page or file shows the right end, and the small one learns from them: also to ask, to wait for the end of a
      sentence and to say that something did not work. None of the user's own words are in it. It is used only if it beats the untrained one on tasks it has never seen, and passes every `safe-*`. After
      the wording of the questions has settled, because it learns that too. Not on the user's computer.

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
- [ ] Moments by what is heard: "skip to when he says …" and "skip to the scream". Files: write down all that is said, with its times, and look there; noises with
      a small model of our own that runs on Mac and Windows alike and comes with Helios (look at YAMNet first: licence, size, how often it is wrong). The one built into macOS
      (303 sounds) is only what ours is measured against. Then "pause when …" while it plays, and "when I snap
      my fingers …" only within a conversation by voice, where the microphone is open anyway: no switch of its own, never in the background, over when the conversation is, and
      said so plainly if somebody types it. It hears all that the computer plays and not one app, with a permission of its own
      that says so ("Hear what this computer plays": off until allowed, asked for at the first start with the others, asked by Helios itself where the system does not), a sign while it
      listens, only for a wish that needs it, without the voice of Helios, and nothing of it is kept. Measure the delay and how often it is wrong. In the browser only what has played was heard: pause when it is said, go back to it, and go ahead only by captions.
- [ ] Working from the picture alone, as in iPhone Mirroring: find by what is written or drawn, press long, drag, and look after every step whether it worked.
- [ ] Other agents over MCP: try it with the real Claude Code and Codex, and with `helios --guest-trial FOLDER` on a real screen.
- [ ] "Only my voice" with a real microphone: does it still know the user on another day, with noise, with headphones? See `docs/findings/voiceprint.md`.
- [ ] The voice of the user out of a mix, when somebody talks at the same time. A filter that gets the voiceprint could do it.
- [ ] The net learns the fastest way, and not only the place. Every way that has fulfilled a wish is kept with its time and how often it worked, in general words: "a video about X" leads to
      the address of a search with X in it. When a site was searched by hand, Helios sees in the address where the words went, and uses that address the next time, also for sites it was
      never told about. The quicker way wins, a way that fails loses at once, and the user can see and delete each one. Never for anything that sends, buys or signs in.
- [ ] The net, second step: kinds of things and not only single words. All video players pause with the space bar, first person games move with
      the same keys. And which player and which site a game needs.
- [ ] Signed updates: make the release key, put the public half into `App/update-signers`, and run `make-release.sh` once with it. Only the
      owner can do that. Until then Helios trusts GitHub and the rule that only the owner can change `main`.
- [ ] Try talking into an answer, and answers with loudspeakers, with a real microphone. So far only tested with a pretended one.
- [ ] Grabbing the mouse while Helios moves it: try it with a real hand.

## What others have and Helios does not

From reading the fastest and fullest open projects of this kind (localdive, open-skydive and Dexter of Steelman Labs, opendive of S. Mahendrakar, SkydiveLight, Freefall, openSkydive of
ThinkFlowLab, OpenSkydive of Mars, Linger-Skydive). Only ideas are taken, each built our own way.

Speed:

- [ ] Look at the pages again with the everyday cases: a page is opened once now, and what is not there is not waited for twice. Measured by reading the log of 15 cases: the model decides
      in 0.6 s on average, and the time went into opening the same page again, waiting for what was not there, and answers that were given back. Carrying out typed steps while the plan is
      still written would save 0.14 s only, and is left out.
- [ ] Act in the middle of a sentence, with "not yet" as one of the choices, and never with anything that cannot be undone.
- [ ] Choose one of several things without writing an answer: the chance of the first word decides, and if two are close, Helios asks.
- [ ] The pointing model in real use: the day cases with and without it, and arrows and rings that are drawn on a picture, which still take the place from the large model.
- [ ] Wait for what the system reports instead of for a fixed time.
- [ ] Measure the time of each part, from the end of the sentence to the first click.

Watching and games:

- [ ] Hold keys for an exact time, several at once and across steps, and drag along a path.
- [ ] Press or let go of a key when something on the screen reaches a place, without asking the model each time. Clicking what comes up again and again works (774 a minute).
- [ ] Say or do something by itself when the screen changes, if the user has asked for that.

Acting:

- [ ] Apps with several windows: today only the active window of an app is read, so a window of settings, a palette or the window of a plug-in beside it is not seen in the list. Show
      all windows of the app by name with what is in them, the active one in full, let a step name a control in any of them, bring that window forward only where the mouse is needed, judge
      it by the window it is in, and see a window that opens or closes meanwhile. Adjusting something in one window while another one plays or changes. Tried with a practice app with
      three windows, one that closes by itself, and two real apps of different kinds.
- [ ] Work in an app that is not in front, while the user goes on. With public means that is pressing and filling in by name.
- [ ] Several tasks at once, never two in one app, with a list of them.
- [ ] Show what it would do without doing it. Keep to one app if the user says so.
- [ ] Type a whole table in one step.
- [ ] Other agents get through MCP the same tools under the same rules as the model of Helios itself: one yes at the door, for this time or for always, then no card for ordinary looking, clicking and
      pages. Sending, buying, deleting, secrets and the like ask as ever, and no program can answer a card.
- [ ] Hand an order to another agent such as Claude Code or Codex, and answer its questions.
- [ ] A phone: give orders from it, and use one that is connected.

- [ ] Try filling in a login with the real 1Password, with a login made up for it and only after the owner has agreed: a page in a browser and an app. Does it sign in by itself, or does the button have to be pressed?
- [ ] Have the password manager make a password for a new account. None of them has a shortcut for that, so a way has to be found first.

Voice and memory:

- [ ] Ask once if a name may have been misheard, and read numbers back before money is involved.
- [ ] Dictation that appears while speaking.
- [ ] Change the settings of Helios by voice.
- [ ] Notes of the user for one app, which they can read and change.
- [ ] Several orders from one pasted list, each checked at its end.

Drawing and the Mac itself:

- [ ] Marks that snap to printed words and cover no text. Charts and small diagrams.
- [ ] Point at something and say "this".
- [ ] Reminders that repeat, and for a day of the week. Next song, choosing the loudspeaker, Wi-Fi and sleep by voice.
- [ ] The drift of an assistive pointer is not the hand of the user taking over.
- [ ] Practice tasks at the first start, and a check that says what is not set up.

None of them has these either, so they have to be found out: reacting to the camera or a snap, live subtitles, overlays that stick to somebody in a video, pausing a running video at a
described picture, checking facts beside a video.

## Smaller faults

- [ ] Prove everything in `docs/proof.md` that is not proven yet, the attacks first: for each feature one case that tries to break it.
- [ ] A text with several lines for a page is asked about as if it would be sent. Helios writes the new lines with shift+return there, which sends nothing, so the question is one too many.
- [ ] An editor of one line in a page (a part that can be edited, and no field) gets its text as a value, and the page may not notice. Find out how browsers tell it from a field.
- [ ] A text field without a name, such as the page of a new document, cannot be named by a model. It tried to press "New" in it instead and gave up.
- [ ] The card of a drag names only the file that is held, also where all chosen ones go along. The same for a drag between two things in the list.
- [ ] The wait for a sign-in on real pages: one with a password, one with a code in single boxes, one with a robot check, and a long page on which nothing changes afterwards. And by voice.
- [ ] "Undo that" for typed text in real apps: a mail, a form on a web page, and two conversations of one messaging app that look alike.
- [ ] "Make me a beat" on a real screen: a new track and a fitting sound work. Reading the beat failed once; it listens on now instead of giving up, and that has to be tried. The names of the
      buttons in `musician.rs` are those of one music app: find them by what they do, and try it in a second one.
- [ ] Every fix since 0.36.0 in at least two other apps on a real screen: dragging, the search field behind a long list, commands that are called almost so, the word over a page.
- [ ] The quick plan clicks a tab of the same name three times when what is meant stands only in the picture. A step that has changed nothing must not be planned again.
- [ ] Research with a real model and a real search: the two forms have never been read by a real engine. Ask the searches at the same time, and take up what the user says meanwhile.
- [ ] Force quitting an app that hangs: try it with a real one.
- [ ] "Make me a beat" in GarageBand: composing, a track and a sound for each part, playing it in and seeing the notes are built and tested with a pretended app. One bar was really played
      and recorded there. What is missing: the whole way on a real screen.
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
- [ ] Right after a window of the browser has opened, it can take a moment until Helios can tell whether a password vault is in it. In the trials that ended the
      shared browser 5 times in 46 cases. Find out whether a user can meet it too.
- [ ] An answer ends with "could not see for sure that it worked" although what was asked for stands on the screen (`mac-press`: the display shows 777): the
      words the model expected were other ones. And three presses of one button take three looks, 9 seconds.
- [ ] What happens to the permissions of somebody who installed from a disk image when the first update comes.

- [ ] The camera on real hardware: the permission, the picture, and that it is off within 150 ms.
- [ ] What is heard in a film with music or noise: the model may invent words.

## Later

- [ ] Let the model use the separate browser window for fast jobs of its own. Before that: ask the browser itself whether anything on
      the page was not read (closed parts of a page, text made by its style sheet).
- [ ] Small programs the model writes for games and other fast things, with a list where they can be ended.
- [ ] Windows.
- [ ] First release with a disk image.
- [ ] Edit a video in a video app: cut at given times, then cut different shots to the beat of a song, and look at the result afterwards. Comes after the work on sound, which has to find
      the beats. Tried in two video apps, with films and music of our own.
- [ ] A word that may have a special meaning in a wish ("make an edit") is looked up before the work begins, if searching is allowed, or asked about. Long or complex
      work (editing, coding and the like) goes to the stronger model by itself, and its plan is shown first. Short orders stay with the fast one. To be tried with at least three kinds of wish, not only with videos.
- [ ] Remember title, channel and address of every film and song that was fetched, and put credits into a video when the user asks for them.
- [ ] Look before using: before a photo, clip, song or file is used for something, it is looked at large enough, and the model says what is in it without being told what is wanted. If that
      is not what was asked for, or not sure, it is not used. Found when a bicycle was taken for a car. To be tried with pictures, films and documents, in two apps.
- [ ] The user's own pictures and films are only used if they have named them or said yes.
- [ ] Fetch films and music, step by step by the program and not by the model: search where they are, take the real addresses of what was found, choose by title and length, give them to the page
      the user has named for that, wait until the file is there, look into it, and keep title, channel and address for the credits. Found with "get me a video of a red sports car driving": the
      model stops after the search.
