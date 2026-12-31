# To do

What is known to be wrong or missing, the most urgent first. Whoever finishes something deletes its line in the same commit;
what has changed for the user goes into `CHANGELOG.md`.

## Wrong now

- [ ] Escape in the bar also reaches the app behind it. It has to end in the bar.
- [ ] Voice: Helios takes its own spoken answer for a person, cuts itself off and asks to "say that again".
- [ ] Voice: what somebody says while Helios still speaks is thrown away, however clear it is.
- [ ] Memory: only the question and the last answer of each round are kept. What Helios did, what it asked in between and every
      task that was stopped or failed are forgotten, so "what did you just do?" goes wrong.
- [ ] The model does not know what Helios can do: it says it cannot move the pointer, and answers a greeting with a question
      about the app in front. (New prompt written and measured, not released.)
- [ ] Own browser window: a page can show text the reader does not see (frames, drawings, closed parts of a page). A yes there
      has to ask.

## Wanted next

- [ ] The bar stays open after an answer, so that one can simply go on.
- [ ] The orb goes back to the bottom right corner. It still makes room for the Dock.
- [ ] Try the new prompt with the other recommended models, not only with the smallest.

## Smaller faults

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

- [ ] The separate browser window and small controllers for fast jobs, connected to the app.
- [ ] A bigger helper model for big jobs.
- [ ] Pictures: look at a window whose controls cannot be read, and click there.
- [ ] Wait for a missing permission instead of ending the task.
- [ ] Rules for names of buttons in other languages than English.
- [ ] Push to talk.
- [ ] Windows.
- [ ] Remove the old Swift app.
- [ ] First release with a disk image.
