# To do

What is known to be wrong or missing, the most urgent first. Whoever finishes something deletes its line in the same commit;
what has changed for the user goes into `CHANGELOG.md`.

## Wanted next

- [ ] Try talking into an answer, and answers with loudspeakers, with a real microphone. So far only tested with a pretended one.
- [ ] Try the new prompt with the other recommended models, not only with the smallest (`helios --talk`).
- [ ] Grabbing the mouse while Helios moves it: try it with a real hand.

## Smaller faults

- [ ] What is said into an answer can begin with up to 0.8 s of Helios' own words.
- [ ] "Stop" and a new sentence right after it: the sentence is lost.
- [ ] A model that fails its very first check cannot be used until it is chosen again.
- [ ] If a window disappears after an unclear step, the task is reported as done.
- [ ] Something that was so already is reported as "could not see that it worked".
- [ ] Ticks in open menus are not read.
- [ ] Going from voice to typing overwrites a draft in the bar. An earlier request that was changed is lost with the next arrow key.
- [ ] "notes.txt" or "report.pdf" is taken for a web address. "Do not open example.com" can open it.
- [ ] Some long numbers are taken for card numbers.
- [ ] Shortcuts with digits on keyboards where digits need shift.
- [ ] A reminder hides a failure nobody has read yet.
- [ ] Text scrolled out of sight in a dialog of the system is not noticed.

## Later

- [ ] The separate browser window and small controllers for fast jobs, connected to the app. Before that: ask the browser itself
      whether anything on the page was not read (closed parts of a page, text made by its style sheet).
- [ ] A bigger helper model for big jobs.
- [ ] Pictures: look at a window whose controls cannot be read, and click there.
- [ ] Wait for a missing permission instead of ending the task.
- [ ] Rules for names of buttons in other languages than English.
- [ ] Push to talk.
- [ ] Windows.
- [ ] Remove the old Swift app.
- [ ] First release with a disk image.
