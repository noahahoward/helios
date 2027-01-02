# Changelog

Versions are `MAJOR.MINOR.PATCH`: the last number for bug fixes and speed or battery work, the middle number for a new
feature or a visible change in how something works, the first only for a rewrite or a break (see `CLAUDE.md`).
`MARKETING_VERSION` in `Config/Version.xcconfig` is what About shows; the build number beside it is the commit count.

## 0.40.0 — 2027-01-02
- **Helios plans while you are still speaking or typing.** With every few words the model works out what the whole sentence takes, so the plan is usually there when you are done, and Helios begins at once.
  It is used only if you did say exactly these words and the screen is still the same.
- **The app you mean opens before the end of your sentence**, in whatever words you ask for it: the model says which one it is. Nothing else is begun early. Typing, pressing, sending, buying and closing wait for
  the whole sentence.
- **The browser comes up early too**, as soon as it is clear that you want a page. The page itself waits for the whole sentence.
- **Muse-Glimmer 1.5 plans about twice as fast** with one more file of 1.9 GB, and its answers stay word for word the same. New downloads bring it along. If you have the model already, its row under Models
  offers it. Where the memory is short, it is left out.
- Fixed: since 0.33.0 Helios no longer read the window in front while you were still speaking or typing, so every answer began later than it could.
- Fixed: with the window of Helios in front, "open Safari and…" was refused, because Helios does not touch its own windows.
- Fixed: a search for a page could go into the address line of the browser, where nothing came of it. And a video that plays already is no longer paused by the key that was to start it.
- Fixed: "play some music" could pause what played already, and Helios then said that it plays. It no longer presses Pause when you want to hear something, and says so when nothing plays.
- **Helios begins about half a second sooner after your last word**: it writes down what you said and asks whether that was all while you pause, and not only afterwards.
- Helios no longer says that it cannot order, book or send something. It begins, and asks you right before the last press, as always.
- Fixed: with the window of Helios in front it planned with what stands there, also when you wanted something else.
- Helios writes only real words. If it has not looked up yet what is on your list, it does not write "list contents" in its place.
- Fixed: an app that runs under half of its name, such as Code for Visual Studio Code, was not found or not recognised. And a wish about one browser could go to another one.
- Fixed: "Not done: opening the page" although the page was open, after Helios had first tried an address that does not exist.
- Fixed: on YouTube Helios did not always notice that a video plays already, and looked for Play again and again.
- Fixed: a page opened in your usual browser although you had just asked for another one. Now it opens in the browser that is in front.
- **Helios knows better whether you have finished.** A whole sentence counts as over after 0.4 s in place of 0.7 s. If something is still missing, as in "Give me a report" or "Open the settings and turn on", it
  waits for the rest, and what you say after the pause belongs to it. If nothing more comes, it begins after two and a half seconds.
- **No waiting for the model after a break.** If your computer has much free memory, the model is loaded soon after the start and stays. With little memory it makes room for your other apps as before.
- **Other agents with a small model get further.** Helios understands "press Multiply" and "click the Save button", says what on the screen comes closest when nothing is called like that, and answers differently
  when the same line comes a third time.
- After a web search Helios reminds the agent that no page is open yet, so that you get to see the article you asked for.
- Return after a text goes to the field that was filled, also when it comes later, and "Go" beside a filled search field no longer asks as if it were a form.

## 0.39.0 — 2027-01-02
- **Works with several windows of one app.** A settings window, a palette or the window of a plug-in beside the main one is now listed by name with what is in it, and Helios can
  act there. What it may do there is decided by that window. A window with a vault or a sign-in stays closed, and then there is no picture. Tried on a pretended screen only so far.
- **Other agents such as Claude Code ask you less, and you decide more plainly.** A program that wants to use Helios can be let in this time, or, if Apple vouches for who made it, until
  Helios quits. It looks at ordinary apps without asking, and opens a few well-known sites and first pages without asking. It still asks before mail, messages, settings and command windows, before other web
  addresses, and for everything risky.
- **Other agents are much faster with Helios, also those with a small model.** They write what they want in plain lines such as "click Deutsch" or "type Faroe Islands into Search", several at a time,
  and hear at once what has changed. Tried with Claude Code and four models on eight real tasks in Calculator, TextEdit, Wikipedia, GitHub and YouTube.
- **Fewer needless questions for other agents**: none for File > New, for saving a document on the desktop or in your documents, or for a harmless button in an ordinary app. One yes for a site covers its
  searches and its pages, unless an address carries something the agent was shown.
- **Other agents can search the web** with the search that runs on your computer, after one yes.
- What has no words on it, such as a gear, is found by what it looks like, with the small model for pointing on your computer.
- An address that another agent types opens in a tab of its own, so your page stays.
- Fixed: a card that went away because the agent had stopped waiting was taken for a no of yours.
- Fixed: a stop was not heard while the small model was looking for something in a picture for another agent.
- **Other agents can do more of what Helios itself can do**: click at a place in the picture, fill in a form in one go, read a whole page, open, rename, move and write files, take that back,
  move windows, change the volume and set reminders. All of it by the same rules, and every change to files shows you a card with each name.
- **Faster in apps that draw themselves**, such as many for videos and music: Helios reads what stands on their buttons and presses them at once, or takes the command from the menus. A
  harmless word needs no card there any more. Money, sending, deleting, signing in, installing and what cannot be read still ask.
- **Agreeing to terms always asks**, in every app.
- **Long work is planned first**, such as editing a video, writing a program or making a presentation: by the stronger model, if you have chosen one under Models. Short orders stay quick.
- Fixed: Helios could make up the address of a page or video and type it somewhere. It only uses addresses it has really seen or that you have said.
- **Your own pictures are only used if you have offered them**, and Helios looks first whether the picture or film shows what you want.
- A button is pressed once, like a person would, and never a second time because nothing could be seen.

## 0.38.2 — 2027-01-01
- Fixed: opening a file could take eight seconds although it was there at once: Helios had not noticed that it was open. And "open that file" also means the only one it has just found.
- Fixed: "write a note, unless there is already one" wrote a second one. Helios now tells you that there is one. If you do want another, the card says why it is called "… 2".
- **"Close the text editor" closes all of it**, and no longer only one of its windows. If an app has several windows open, Helios asks first, and closes nothing if the answer is not clear. Browsers are left open.
- Fixed: an update from inside Helios put the new version in its place, but the old one was never quit and went on running. Now it quits, and the new one opens. If you update from an
  older version, quit Helios once yourself afterwards and open it again.
- Fixed: Helios could crash while it was reading its own window, for example if you asked for something while the welcome window was open.
- Fixed: on a page with pictures that nobody has named, Helios could press the wrong one, because it took a hint of the browser for a name. It looks at the picture itself now.
- If a newer version lies there already, Helios notices it and only restarts, by itself if you have switched on automatic updates.

## 0.38.1 — 2027-01-01
- Fixed: "open that file", right after Helios had written it, went through the file picker of the app in front, opened the whole desktop folder there in place of the work that was open, and
  said that the file was open. A file Helios has just written, moved or found is opened as itself now, in the app that belongs to it, and it is called open only if it can be seen.
- Fixed: in a file picker, Helios no longer presses "Open" while only a folder or a place is chosen and you meant a file. If nothing else works it asks you first.
- Fixed: no file could be clicked in the window in which apps let you choose one, in no app at all, because macOS draws that window and not the app. Helios chooses files there now.
- Fixed: if a button is there and cannot be pressed yet, Helios says so, and no longer takes a command of the same name in the menus for it.
- Fixed: a "yes" a moment after a card had been answered already was taken for a new request.

## 0.38.0 — 2027-01-01
- **Allow everything at once.** At the first start one button asks macOS for everything Helios can ever ask for, one question after the other, so that none comes up in
  the middle of a task. Beside each stands why and whether it is allowed. You can leave single ones out or skip it all. Asking opens no microphone and no camera.
- On the page Permissions: **"Ask again for what is missing"** and **"Reset permissions"**. A reset is for Helios only and asks you first. Where macOS has to be told
  in System Settings, or Helios has to start again, it says so.
- Fixed: when macOS asked whether Helios may look into a folder in the middle of a task, the task hung and could not be stopped. Helios now says what it waits for, and
  stop ends the wait at once. Not tried with a real question of macOS yet.
- **Helios waits while you sign in.** If a page or an app wants a password, a code or proof that you are no robot, Helios says so, gives you mouse and keyboard and goes on by itself when you are
  done. You can also say "go on" or "never mind". What you type there is never read, and a window with a secret in it is closed to every model. Tried on pages made for it, and not on a real sign-in yet.
- **Helios makes up no numbers in forms.** In a trial two large models went from an invoice to a form, had forgotten the amount, wrote another one and said that it was done. Now a number
  that stands nowhere and that you have not said is not typed. If the model insists, you are asked. And what stood on the pages before stays known for the whole task.
- **"The cheapest", "who owes the most", "when both are free"**: Helios now writes down the numbers and compares them before it chooses, and looks at all pages of a list. That takes a second or two longer.
- **1Password can fill in your logins.** Off until you switch it on under Settings, Signing in. When a page wants your password, Helios asks you, every time, and after your yes presses the
  shortcut of 1Password. No model sees the password or knows of it, and nothing else can press that shortcut. If Helios knows your voice, a yes in your voice counts, and in no other.
  Tried with a pretended 1Password only so far.
- **Helios never says for you that you are no robot.** It had pressed such a box itself once in a trial. That is forbidden now, whatever a model or a page wants, and it waits for you.
- **A site that was searched once is searched at once the next time.** What is learned stands on the page Saved actions, without the words you searched for, and can be deleted there.
- **"Undo that" puts your own text back** if Helios has written over it, as long as the field is the same one and nobody has changed it since. What was sent cannot be taken back.
- **Drags things to any place**, also on web pages: a card into another column, a list into another order, a shape, a slider. Before it lets go Helios looks once more whether it is the right place,
  and if nothing has moved it says so.
- Fixed: a text written into an editor of a web page, as many mail and chat sites have one, could be seen there, but the page did not know of it, so it might have been missing in what was sent.
- Fixed: "open the comments of the top story" sometimes opened the story and said that it was the comments. What you name is opened now, and not the thing it belongs to.
- Fixed: a command in the menus of an app is found also if it is called almost so, such as "New Track" and "New Tracks". "Make me a beat" had given up over that before its first
  track. A part of a song that goes round and round is switched off while Helios plays, and on again afterwards.
- Fixed: right after a window had closed, Helios could say that the app is not on this computer. It looks again now.
- Fixed: Helios could press "Spotlight" when it meant "Light", because the one word stands inside the other.
- Fixed: after a search on a well-known site Helios said that the results are there without having looked. Now it looks, waits for a slow site, and says so if a page wants you first.
- Fixed: if two cells of a table said the same, Helios read only the first. "Ana is free, Ben is free" looked as if nobody knew about Ben. Rows with more than six columns are read in full.
- Fixed: in a list with buttons that are called almost the same, such as "Mark Silva as called" and "Mark Young as called", Helios could press the wrong one and say that it was done. The word that tells them apart has to be right now.
- Fixed: if you say "but don't send it", Helios no longer asks whether it may send it. It leaves that out and does the rest.
- Fixed: if a page wants a code or a password from you, Helios sometimes said that it cannot see your mail, and stopped. Now it always waits for you there and goes on.
- Fixed: "who owes the most" was sometimes answered after two pages of a list with four. Helios now looks at the list to its end before it chooses.
- Fixed: if an app closes by itself right after Helios has done something in it, Helios no longer says that it is done. It looks again, or tells you that it may be gone.
- Fixed: in some apps of the Mac, such as Dictionary, Helios asked "Allow this anyway?" before it wrote into the search field.
- Fixed: after "pause it, switch tabs and play" Helios sometimes went back to the first tab.
- Fixed: after a long answer the card at the bottom stayed as tall as that answer, also for one short line. The same for the bar, the cards that ask you something and the
  note about an update.
- Fixed: a click on the tab that was in front already counted as something done, and Helios could say that it was finished.
- Fixed: "put it into the basket, but do not order it" was taken for two things to do, and something was added once more.
- Fixed: what you want changed, such as the street, is no longer written into another field that happens to be there, such as the name.
- Fixed: "turn off dark mode" asked whether it may, although you had just said so. And right after a page has changed, Helios looks once more for what it wants to press, so that it
  no longer misses it.
- Fixed: asked what is in an open app, such as "my TextEdit document", Helios could look for a file of that name and tell of other files.
- Fixed: a slow site that was searched once was given up too early the next time, and then no longer searched at once.
- Fixed: a field to search with was not seen if a very long list came before it, such as the loops of GarageBand.
- Fixed: if two things in a window have the same name, what you drag lands on the one where it can be put, such as the lane of a track and not its head full of knobs.

## 0.37.0 — 2027-01-01
- **Helios hits buttons that have no name, only a symbol.** On the Models page you can get a small model that does nothing but find things in a picture (3.4 GB, optional). Of 41 such buttons
  it found 28, where the large model alone found 9. If it is not sure, nothing is clicked.
- **Clicking something wherever it comes up**, as in a game of reaction: "keep clicking the blue square for 30 seconds". A model finds the first one, and from then on Helios knows it again in
  every picture of the window. You say yes once, and it ends as soon as something else lies there. On a board of 16 by 16 cells: 774 clicks a minute, 76 ms after the square can be seen, none beside it. Needs the small model.
- **Research over several sources.** "Compare heat pumps and gas boilers" or "research electric bikes" searches from several sides and answers with the number of the source behind each statement.
  What is not backed up is said. Needs web search.
- **Reminders and alarms at a time of day**: "remind me tomorrow at 9 to water the plants", "wake me at 7:30", "what reminders do I have?". They survive a restart, and no model is needed.
- **Simple orders at once**, without a model: scroll, keep scrolling, tabs, zoom, "a bit more", "again", and "say that again".
- **Your own words**: teach Helios names and words it often hears wrong, under Settings, Voice.
- **"Make me a beat" in GarageBand** makes a track and a sound for each part and plays it in. Tried there with one bar only so far.
- The trackpad taps faster and faster until the orb is in its place.
- Faster: a page is opened once and not again and again, and what is not there is not waited for twice.
- Fixed: a word on a page is clicked as itself, and never the control whose number was given by mistake.
- Fixed: a word in a list that had opened over a page, such as the languages of Wikipedia, was refused or a link behind it was clicked. Switching an article to German took 46 seconds and
  now takes 10.

## 0.36.0 — 2027-01-01
- **Music as a file.** "Make me a midi of a dark trap beat" composes eight bars and writes them as a MIDI file, with a track for each instrument. Every music app opens it.
  You see on a card what it is before anything is written, and "undo that" takes it back. Melodies are still simple and often sound alike.
- Fixed: after closing a notice, Helios could say that a headline was not on the screen although it was.

## 0.35.0 — 2027-01-01
- **Helios knows what an app can do.** It reads everything the menus of the app in front offer, without opening them, and chooses there by name. So it finds things
  it was never told about, such as "two bars before the recording starts" in GarageBand. Not in browsers, whose menus say nothing about the page.
- The names of other windows and of files you had open before are left out of that, and an app with a window that wants to stay private is not read at all.
- Fixed: "open the note editor" closed it if it was open already. What is open now stays open.

## 0.34.0 — 2027-01-01
- An app that hangs and does not come back can be force quit: Helios asks on a card with a red button, and goes on with the task if you allow it.
- Fixed: some buttons, such as the + for a new track in GarageBand, did nothing when Helios pressed them. Now they get a real click.
- Fixed: a web search for nothing but your own words was refused if you had not named a search engine.
- The history says what sort of thing was clicked, such as a button, a link or a tab. Never what stood on it.
- **Safety:** a row in a list on a web page that is put like an order, such as "Delete account" or "Transfer funds", now asks like a button does.

## 0.33.0 — 2027-01-01
- **Other agents can use Helios**, such as Claude Code or Codex, if you switch that on under Settings. It is off by default and opens no port. You are asked before a
  program comes in, before it looks at any app other than a browser, and for everything risky. What it sees goes to that program, and usually to the internet.
  Nothing you say to Helios answers such a program: its cards and questions are answered on the screen only. Not tried with a real program yet.
- Fixed: Helios could say that it had closed a tab when it had only clicked on another one.
- Fixed: a choice in a menu of a form could stay as it was without anybody noticing.
- Helios can click on words that are neither links nor buttons, such as the languages of Wikipedia.

## 0.32.0 — 2027-01-01
- **A soft light around the screen** while Helios works, in place of the thin line. It slowly moves, unless you have asked your Mac for less motion. Gold means that
  Helios works, blue that it is your turn, grey that it is paused.
- **A cursor in the colour of Helios** under your pointer, in place of the blue ring.
- **The voice corner is no longer hit by accident.** Throw the mouse into the bottom right corner and stay there for half a second: the orb pulls itself out, the
  trackpad taps faster and faster, and when it comes free, Helios listens. Leave earlier and nothing happens. The microphone stays closed until then.
- **Teaching Helios your voice without reading.** With "Simple words" on, Helios says eight short sentences and you say each one after it.
- When a click opens a list, such as the languages of a page, Helios looks at the list before it goes on, and no longer guesses what comes next.

## 0.31.0 — 2027-01-01
- **Yes by voice.** If you began by voice, Helios reads aloud what it wants to do and you can answer "yes" or "no". Only a clear yes counts, not "okay". If nobody
  answers, it asks twice more. With "Only my voice" it asks for a longer sentence, because one word is too short to know you by.
- **A red button for what cannot be taken back.** Buying, deleting, passwords, installing, commands, and signing out or turning off take a press on a card with a
  red button. A voice can only say no to those.
- **Change your mind while it works.** "Scratch that" drops the task, "after that, open my calendar" is done when the task is over, and "first turn off the music"
  is done at once, and then the task goes on where it was.
- **Simple words.** A switch under Settings → Voice for people who only listen: short sentences in everyday words, results always aloud, and a word now and then while
  something takes long.
- **Faster.** The first step of an order is done while the model still plans the rest, and an app you name first opens while you are still speaking.
- All of this is tested with a pretended microphone only so far, not with a real voice.

## 0.30.0 — 2027-01-01
- **Helios can wait for its name.** With "Always listen for Helios" under Settings → Voice you say "Helios, open my mail" without pressing anything. What is said
  without its name is not kept and not acted on. It is off until you switch it on, a small light shows that it listens, and the stop key ends it. Tested with calculated
  speech only so far, not with a real microphone.
- **Time to speak.** Whoever needs longer between words can have Helios wait for one and a half or three seconds before a sentence counts as finished. "Stop" works at once
  all the same.
- **Your own server.** A model on a server of yours can now work in your apps, and not only talk. You say under Advanced that the server is your own, read what is sent
  there, and agree. If it cannot be reached or says nothing, the model on your Mac does it, and Helios tells you.
- The bottom left corner no longer opens Helios unless you switch that on. It was easily hit by accident.
- Fixed: with autonomy on **Low**, where Helios asks before every step, a web page could still open without a question when it was part of a longer order.

## 0.29.0 — 2027-01-01
- **Much faster with several things at once.** "Pause this, switch tabs and play" is planned as a whole and done in one go. In our tests such an order takes one
  and a half seconds after your last word. Before, Helios stopped to think before every single step, which took ten seconds and more.
- **Helios looks at the window while you are still speaking or typing**, so it does not have to begin with that when you are done.
- **It understands what an order is for from the window you are at**, in any app or site: "open YouTube settings" means those of the site, "Brave settings"
  those of the browser, and "go to settings" in Helios its own. In its own window it can only turn the pages. Your permissions, its cards and its
  switches stay yours.
- It no longer waits eight seconds after it has brought a browser to the front.
- It never makes up what you want to write to somebody. If you have not said it, it asks.
- "Done" means more: after choosing from a menu the field has to show the choice, and an order with two parts is not done after one.
- **"Only my voice" works with worse microphones too.** You read the eight sentences once, and Helios also learns how you sound through cheap headphones and in a
  Bluetooth call, and how loud you usually are, for each microphone. Faint voices from the next room are not listened to then. "Stop" always works, from anybody
  and however quiet. If a microphone is too poor, Helios says so once and offers the one of your Mac. Tested with recordings only, not with a real microphone yet.
  Who has read the sentences before should read them again.
- "Turn on dark mode" goes straight to the settings and switches it, without a question. Every other setting still asks.
- An app that hangs is told by name: Helios waits for it a little, and then tells you how to force quit it.
- **Safety:** "Accept all" in a question about cookies was always pressed without a card, also when a subscription stood beside it. Now it asks then.
- Fixed: "what is on my screen?" opened Screen Sharing. One word of a name now stands for an app only if it really says which one.
- "Quit Spotify" asks that app to quit, and "close System Settings" closes it.
- Fixed: when a window was gone, Helios looked for it up to five times before it said a word.
- Fixed: "on my desktop" could open GitHub Desktop, a new document in TextEdit needed a yes before the first word, and a small web page was not written
  as a file.

## 0.28.0 — 2026-12-31
- **Helios installs with one line, and needs nothing else.** The line now gets a ready-made app, checks it and opens it. Before, it built Helios on
  your Mac and wanted Xcode, Rust and two more tools for that.
- Updates of such an app are downloaded ready-made as well, and need no tools either.
- Versions have a page of their own on GitHub, under Releases.
- Whoever wants to build Helios from its source still can: the page of the project says how.

## 0.27.0 — 2026-12-31
Still in progress, and still no app to download.
- **Helios shows you where.** Ask "where do I click to share this?", "circle the total" or "show me how to print this, step by step", and it draws boxes, rings, arrows
  and short labels at the right places on the screen and says it in words. The marks follow when the window moves, take no clicks, and go after a while, with Escape, or
  when you say "remove the marks".
- While you only ask to be shown something, Helios can press nothing.
- While macOS asks you something, for example for a permission, Helios draws nothing, so that nothing of it can be taken for a part of that question. It says so.

## 0.26.0 — 2026-12-31
Still in progress, and still no app to download.
- **Helios finds a moment in a film.** Open a film file in QuickTime Player and say "find the frame where he drinks from the yellow carton" or "go to the
  frame where the screen turns red". It stops at the very frame, in a few seconds, and says so if it is not sure or finds nothing. It needs a model that sees. Films in
  the browser do not work yet.
- **Helios renames, moves and writes files.** "Rename the five photos on my desktop to Beach 1 to 5", "move the PDFs into a folder called Receipts", "write a text
  file called shopping list with milk and bread on the desktop". One card shows every change first, nothing is ever overwritten, and "undo that" takes the
  last change back. At most ten files at a time.
- If you ask for photos, PDFs or videos, it looks for exactly those. Before, it could look for the wrong kind and say there were none.

## 0.25.0 — 2026-12-31
Still in progress, and still no app to download.
- Helios is much better at everyday requests in the browser: opening the comments of a story, showing an article in another language, filling in a
  form, finding a section, closing all tabs but one, asking for the way or a translation. Before, fewer than half of the 15 we test with worked.
- **It says what it is doing.** Small grey lines show each step, and whether it worked. Press one to see more.
- Questions about a page are answered from the whole page, with its tables, not only from the part you see.
- It waits for a page that is still on its way, and after a short break in the connection. Before, it could take such a page for a picture and click
  into it blindly.
- It no longer asks about harmless choices, such as picking a size from a list or opening another page of a site you have named.
- If you only ask what a page is about, Helios can press nothing at all there, whatever the page says.
- Games open large and in front.

## 0.24.2 — 2026-12-31
Still in progress, and still no app to download.
- Fixed: Helios stood still whenever it heard a voice, also a faint one from the next room. Now it goes on working while people talk, and answers you
  beside its work. It stops only for words that mean a stop or a change.

## 0.24.1 — 2026-12-31
Still in progress, and still no app to download.
- Fixed: after your no on a card, Helios could look for another way to the same thing. Told not to buy something in one shop, it went to another one
  and put it into the cart there, though it would not have paid without asking. Now a no ends the attempt until you say something new.

## 0.24.0 — 2026-12-31
Still in progress, and still no app to download.
- **Only my voice**, under Settings → Voice: read eight short sentences aloud once, and Helios no longer listens to other people in the room. If it is
  not sure, it listens as before, and so it does with very short sentences. Anybody can still say "stop". It keeps no recording, only a list of numbers that says how your voice sounds,
  and you can have it forgotten with one press. So far it is tested with public recordings only, not in a real room.
- When Helios does not listen because it was not your voice, the orb says so.

## 0.23.0 — 2026-12-31
Still in progress, and still no app to download.
- Helios has better voices. Under **Settings → Voice → Voice of Helios** you find seven of them. Press **Listen** to hear one, and choose it: it is
  downloaded if it is not here yet, and Helios speaks with it from then on. They run on your Mac only. What is not in English is still said by the
  voice of your Mac.
- Helios can be removed from the settings, at the very bottom. You choose whether your data and the downloaded models go as well.
- The second look at buttons that may be hard to take back now covers every way of pressing them: with the return key, in a picture, in a menu
  and in the window of another app.
- What you allow on a card is only done if the same button is still there.

## 0.22.0 — 2026-12-31
Still in progress, and still no app to download.
- Autonomy has three levels in the settings. **Low** asks before every step Helios chooses. **Medium**, as before, asks before what is risky. **High**
  hardly asks, but still before it spends money or deletes something.
- With Medium the model takes a second look at buttons the rules know nothing about, and has you asked if one may be hard to take back. It can
  only add a question, never skip one.
- Helios no longer asks about harmless buttons on web pages such as "Sort by date", "Back to top" or "Copy link".
- A card for dragging something says where it would go.
- Fixed: Helios took the moment in which a YouTube video loads for a fault, and went to look for another one.

## 0.21.0 — 2026-12-31
Still in progress, and still no app to download.
- Helios learns where things belong. Say "show me my recipes in Notes" once, and "open my recipes" goes to Notes the next time. If it was the wrong
  place, say "no, I meant Todoist". Everything it has learned is listed under **Saved actions**, where you can forget each of it or switch
  it off. It stays on your Mac.
- Fixed: a card that asks whether Helios may open an app named the app in front in place of the one it was about.

## 0.20.2 — 2026-12-31
Still in progress, and still no app to download.
- Fixed: while the microphone is open, Helios often took what you said for something that was not meant for it, above all short words and
  follow-up questions: "bigger", "the second one", "what about Ben?". It now knows what you two have just talked about.

## 0.20.1 — 2026-12-31
Still in progress, and still no app to download.
- Fixed: Helios knows apps by their short names: "open VS Code", "CS2", "voice memos". If it does not find an app, it looks at similar names
  before it says that there is none.
- Fixed: dictation wrote "B two thousand forty-eight" for "beat 2048" and "versus code" for "VS Code".

## 0.20.0 — 2026-12-31
Still in progress, and still no app to download.
- Helios finds your files: "Find my newest screen recording", "open the lease PDF", "delete the screenshot I just took". It looks for the real
  file instead of guessing a name. Deleting means moving to the Trash, and it asks first, with the name, the folder, the date and the size.
- If you write something else on a card instead of allowing it, such as "Stop this. Just open Finder", Helios does that now.
- Helios no longer says that it cannot do something before it has tried, and "I did it" without having done it is sent back to the model.
- Several wishes in one sentence are done one after the other: "open a new tab, make the window fill the screen, and beat 2048".
- Windows go where you want them: "put Mail on the left half", "make this fill the screen".
- Fixed: while Helios worked in one app, the model could not find the way to open another one and said that it was not able to.

## 0.19.0 — 2026-12-31
Still in progress, and still no app to download.
- Helios can be uninstalled: `~/Applications/Helios.app/Contents/Resources/uninstall.sh` shows everything it would delete, with sizes, and asks
  first. Your data and your models stay unless you say otherwise.
- On computers with 24 GB of memory or more, Helios now suggests Qwen3.5 9B first. It does tasks with several steps better than the smaller
  one. What you have chosen stays as it is.

## 0.18.1 — 2026-12-31
Still in progress, and still no app to download.
- Fixed: after a pause in the middle of a house in Minecraft, Helios goes on with the right block. A remark like "nice" no longer makes it
  begin anew, and anything else you want instead stops the building at once.
- Fixed: during a pause in Tetris you can use the rest of the page again.
- A wall is seven blocks long at most, and Helios now says so if you wanted a longer one.

## 0.18.0 — 2026-12-31
Still in progress, and still no app to download.
- Helios hears videos too: "What does he say in this video?" With the model for better listening installed, it writes down what is said
  while it watches, on your Mac.
- A camera button in the bar: show Helios something, with a model on this Mac that can see. It is off until you click, there is a clear sign
  while it is on, and pictures are never saved or sent anywhere.
- Your tasks and answers stay after you quit, for 30 days unless you choose otherwise, with search, copy, "Ask again" and delete.
  Settings can write a report for a bug that has none of your words in it.
- Games listen: open the bar while Tetris or Minecraft runs, the game waits, say "slower", "stop after 50 rows" or "now build a tower", and it
  goes on.
- Say "think hard" or "do a deep analysis" and the model thinks before it answers, also without a second model for that. With MiniCPM-o 5.5 it
  takes some seconds longer and gets puzzles right that it got wrong before.
- Saved actions also fit when you say the same in slightly other words: "turn the captions on" and "enable captions".
- "Build a house in Minecraft": five blocks wide, with a door, windows and a roof, in about a minute once it has found even ground. "Build a
  stone wall, 6 blocks long" works the same way.
- In Minecraft it swims to the shore, gets out of pits and says honestly when something did not work. Finding things still works only about
  every second time.
- If the model stops in the middle of an answer, Helios starts it again and asks once more. A second copy of Helios shows the first one and
  quits.
- Fixed: a question about cookies no longer takes the keys away from Tetris, and after a lost game Helios begins the next one.
- Fixed: a letter that mentions a game no longer starts it. Something else you ask for during a game or a film is done afterwards. Helios
  tells you when it can no longer see what it watches.

## 0.17.0 — 2026-12-31
Still in progress, and still no app to download.
- Helios watches videos: "What happens in this video?" gets an answer after some seconds, and "Tell me when the game starts" lets it watch
  one window until it is so. You can do something else meanwhile. It sees only, and does not hear the sound.
- "Play Tetris": it plays by looking at the game, until you stop it or for as many rows as you say.
- "Play Minecraft and build a tower", "dig a hole", "find a tree and break it": Helios walks through Minecraft Classic in a window of its own.
  Towers and holes work well, finding things does not always.
- In games that draw their buttons it presses "Easy" or "Play" without asking, as long as nothing around speaks of money or more.
- Password vaults that are open in a browser are neither read nor seen, and a window that asks not to be captured is not read either.
- A missing permission no longer ends a task: Helios says which one and goes on once you allow it.
- Numbers, prices and dates in an answer are compared with what Helios has read, and it notices when only one of two wishes was done.
- "How much is the green mug?" asked over a shop is answered from the page in front of you, not from a search.
- While a task runs you can ask how far it is, and Helios remembers what you just asked.
- It sees the menu bar symbols of other apps. In German, French, Spanish, Italian, Portuguese and Dutch, "Cancel", "Back" and "Next" no longer
  ask, and words for buying, sending, deleting and installing always do.
- Settings: the languages you speak. Better listening needs only the microphone, no other permission.
- Hold the shortcut to talk, and let go to send. A short press opens the bar as before.
- Started at login, Helios comes up quietly. It suggests a stronger model if your Mac has room for one.
- A browser is asked for its page when the bar opens, so the first look is quicker, and left alone when it was not used for ten minutes.
- For people who build it themselves: one line installs Helios. Signed versions are prepared and not in use yet.

## 0.16.0 — 2026-12-31
Still in progress, and still no app to download.
- "Beat 2048": Helios opens the game in a window of its own and wins in about two seconds. Without the internet it plays on a page of its own.
- Helios presses what it means. Every control keeps its number for a whole task, and the model has to name what it presses.
- It waits until a page is really there before it judges it, and titles of videos, hits and articles can be pressed.
- "Open a new tab and play Tetris" goes to the browser, also when you say it from another app, and what belongs to your last wish goes on
  where that ended.
- "When was this built?" is answered from the page in front of you.
- Closing a question about cookies needs no yes, and neither do ordinary words in a search.

## 0.15.3 — 2026-12-31
Still in progress, and still no app to download.
- Helios leaves out every app that fills in passwords for other apps, whatever its name: macOS knows which ones do. It neither sees nor
  reads them.
- Windows whose app asks that nobody takes a picture of them are left out of the picture.
- Not covered: passwords shown in plain letters on a web page or by an extension of the browser. Hide them before you give Helios a task.

## 0.15.2 — 2026-12-31
Still in progress, and still no app to download.
- If you go to another tab while Helios looks something up, it notices and does not write over that one.

## 0.15.1 — 2026-12-31
Still in progress, and still no app to download.
- Better listening writes only in the languages you have set on your Mac. No more foreign letters when you pause.
- When nobody speaks, it writes nothing.
- Helios no longer goes somewhere else in the tab you have open. It opens a new one, unless you say "in this tab".
- In Brave a tab counts as the same one although the memory it takes, which stands in its name, has changed.
- A remark on a question forbids a button only if it is about that button.

## 0.15.0 — 2026-12-31
Still in progress, and still no app to download.
- Helios sees the whole screen now and not only one window, and can click in the Dock, the menu bar and other windows.
- It can move the volume and brightness sliders in Control Center, and asks before anything there that changes your Mac.
- The questions of the system and the password managers Helios knows by name do not appear in what it sees. (Corrected: this said all
  password managers. Others are left out since 0.15.3.)
- A yes for the whole task is checked against the site once more right before Helios acts.

## 0.14.1 — 2026-12-31
Still in progress, and still no app to download.
- What Helios writes into the address of a browser or the search field of a page is opened at once. It makes sure that the field has the
  keyboard, and then presses return itself.
- The picture of a channel beside a video needs no yes only if every name it has and the place it leads to belong to that channel.

## 0.14.0 — 2026-12-31
Still in progress, and still no app to download.
- "Find a funny video of otters" and "search Wikipedia for tide pools" go straight to the results of that site. "Open YouTube" opens it at
  once.
- What worked once, Helios now does at once when you say the same again, without asking the model. A new page, "Saved actions", lists
  them, forgets one or all, and switches this off.
- A second, stronger model can think for the quick one: when you ask for a deep analysis, or when something keeps going wrong. You choose
  it on the Models page with "Thinks about hard jobs".
- Helios no longer stops after writing into the address field, opens no second empty tab, and gives up on a button that was wrong twice.
- Looking at a channel or opening the menu beside a video needs no yes.

## 0.13.1 — 2026-12-31
Still in progress, and still no app to download.
- Pausing a YouTube video needs no yes, whether Helios clicks the button or presses the key for it.
- A yes for the whole task holds, also if something on the page moves meanwhile.
- "Pause my video", asked from another app, goes straight to the browser.

## 0.13.0 — 2026-12-31
Still in progress, and still no app to download.
- You can talk to Helios while it works. It answers questions at once and goes on, takes new directions, or drops the task for another.
- With Bluetooth headphones on, Helios listens through the microphone of the Mac, so that music and films keep their good sound.
- Full autonomy: a button that sends and pays at once still asks, and so does one nobody knows beside a price. The question before you
  switch it on names everything it allows.

## 0.12.0 — 2026-12-31
Still in progress, and still no app to download.
- Helios knows which app is for what: "send a text to Ada that dinner is ready" goes to Messages, writes it and asks before it sends.
- Full autonomy, a switch in the settings that is off until you turn it on: Helios then sends, deletes and installs without asking. It
  still asks before it spends money and never types passwords.
- A no is enough: it does not ask for the same thing again in another way.
- What is written into a message is no longer taken for sent.

## 0.11.1 — 2026-12-31
Still in progress, and still no app to download.
- "You are in control" no longer comes up right after Return or a click on Continue, although nobody has touched anything.
- Everything that is to be done in an app begins with a look at its window, and Helios says nothing about your screen that it has not
  just seen.
- Talk that was not meant for Helios is not kept, not even if you save your conversations.

## 0.11.0 — 2026-12-31
Still in progress, and still no app to download.
- Told to press, play or look at something, Helios looks at the window before it says a word. It no longer answers "it is already
  playing" without having looked.
- "Turn the volume down", "mute", "volume to 30": Helios changes how loud your Mac is.
- It ignores mumbling and talk that is not meant for it, and waits if you stop in the middle of a sentence.
- Pausing and playing a video takes one step instead of three: a button that has changed from Pause to Play is proof enough.

## 0.10.0 — 2026-12-31
Still in progress, and still no app to download.
- Helios sees the window it works in. A model that can see gets a live picture with every step and can click what is in no list of
  controls, such as buttons on a video. The pictures stay in memory on this computer, and only while Helios works in an app. Escape, a
  pause or a locked screen ends them at once.
- If nobody knows what lies at a place, Helios asks. If the window has moved or looks different, it looks again before it clicks.
- Play, pause, mute and full screen on video pages need no yes any more.
- After an update Helios comes back quietly, without opening its window.
- You decide whether Helios saves your conversations: what you say, what it answers and what it does, in a file on your computer. It
  asks on the first pages and is off until you switch it on. Under your name you can look at them and delete them.

## 0.9.0 — 2026-12-31
Still in progress, and still no app to download.
- When Helios says it will do something, it does it, or tells you plainly that it was not done. It no longer calls something done when it
  only looked, when it failed, or when you said no.
- "Open Mail" works at once, without asking the model.
- Helios can move your pointer to a part of the screen when you ask for it.
- In browsers it always sees the tabs and buttons, however long the page is, and knows the shortcuts for tabs and addresses.
- After a stop it no longer forgets which apps there are, and it does not repeat an old "I cannot" for ever.

## 0.8.0 — 2026-12-31
Still in progress, and still no app to download.
- Helios can understand you far better than with the dictation of the Mac, also with noise and other people talking. Get it once under
  Settings, Voice, Better listening. It runs only on your computer and is loaded only while you talk.

## 0.7.2 — 2026-12-31
Still in progress, and still no app to download.
- An app that Helios brings to the front stays there. Its own bar pushed the app from before over it again.
- Helios sees what is in the pages of Brave, Chrome, Edge and apps made like them. Before, it often saw only the bars around the page.
- Play and Pause: a button that has done what you wanted is not pressed a second time, which would undo it.

## 0.7.1 — 2026-12-31
Still in progress, and still no app to download.
- Very long rows of numbers no longer slow Helios down.

## 0.7.0 — 2026-12-31
Still in progress, and still no app to download.
- Helios can keep itself up to date. It asks once, tells you what each version brings, and restarts only when you are not using it.
- "Check for updates" in the settings and in the menu.
- "Stop" and a new sentence right after it: both count.
- What you say comes after what already stands in the box, and an earlier request you have changed is not lost.
- "It was so already" counts as done. If a window disappears after an unclear step, Helios does not say that it worked.
- Ticks in menus are read. File names like notes.txt are no web pages, and "do not open that page" is respected.
- A model whose very first answer fails can be used right after it.
- Tables of numbers are no longer taken for card numbers.

## 0.6.0 — 2026-12-31
Still in progress, and still no app to download.
- The box stays after an answer, so you can simply go on. It steps aside while Helios works in an app and comes back with the answer.
- Helios remembers what it did, what you stopped and what went wrong. "What did you just do?" has an answer now.
- Ask what Helios can do and it knows. A greeting gets a greeting and not a question about the app in front.
- Helios no longer takes its own voice for yours. You can talk into its answer, and it listens.
- Escape in the box no longer reaches the app behind it.
- The orb is in the corner again.

## 0.5.4 — 2026-12-30
Still in progress, and still no app to download.
- In its own browser window, Helios says yes by itself only if it has read the whole page. Otherwise it asks.

## 0.5.3 — 2026-12-30
Still in progress, and still no app to download.
- A question about deleting is also found when it stands apart from its buttons.
- In a dialog Helios could not read to the end, it asks before every button except Cancel and the like.

## 0.5.2 — 2026-12-30
Still in progress, and still no app to download.
- Before Helios says yes to something it could not read to the end, it asks you. That goes for web pages too.

## 0.5.1 — 2026-12-30
Still in progress, and still no app to download.
- Helios recognises more questions about deleting: beside a plain link, in long texts, and in dialogs it could not read to the end.

## 0.5.0 — 2026-12-30
Still in progress, and still no app to download.
- One pointer for you and Helios: yours glides to where Helios acts, with a blue ring around it. Move the mouse, and
  Helios pauses, the ring goes and the pointer is yours. You can switch this off in Settings.
- Your yes counts only for what you saw. If the recipient, the selection or the price changes meanwhile, Helios does not act.
- Helios also asks before "OK" when the question is about deleting something, and before Clear History, Overwrite and Uninstall.
- In slow apps a text is no longer typed twice.
- Moving the mouse right after you answer a question no longer pauses Helios.
- The question, the status and the orb no longer cover each other.
- What you add in the very last moment of a task is no longer lost.

## 0.4.0 — 2026-12-30
Still in progress, and still no app to download.
- The orb for talking stands in the middle at the bottom of the screen, with what it heard above it.
- Everything Helios shows down there makes room for the Dock when it slides in.
- Click the orb to go on by typing, or the microphone in the bar to go on by talking.
- Choose in Settings whether the shortcut starts typing or voice.

## 0.3.1 — 2026-12-30
Still in progress, and still no app to download.
- After Stop in the middle of a sentence, the rest of it is no new request.
- "Stop" also ends what was still waiting to begin.

## 0.3.0 — 2026-12-30
Still in progress, and still no app to download.
- A talk goes on: Helios keeps listening after an answer and after Stop, until you end it or say nothing for five minutes.
- Every message has a button to close it. "Stopped" goes away by itself after two seconds.
- What you add while Helios works is heard before its next step.
- Helios no longer goes round in circles when it cannot find something. It answers.
- "Open notes.md" is a file and no web page.

## 0.2.0 — 2026-12-30
Still in progress, and still no app to download.
- The bar for typing opens at the bottom of the screen, and you can type at once.
- A model can now work in an app for you: it was tried with a small one, in a practice app.
- "Open example.com" opens the page, also when the address ends in .app.
- Helios knows better when it is finished, and says so if it could not see that something worked.

## 0.1.1 — 2026-12-30
Still in progress, and still no app to download.
- Helios stays in the app it works in when you go to another one.
- It asks before words it has read somewhere else go into a web page, also when they are typed in pieces.
- In its own browser window it does not press a button that hides something else.

## 0.1.0 — 2026-12-30
Work in progress for people who want to read or build it. There is no app to download yet.
- Helios is now written in Rust, for the Mac first.
- Ask it something with Control-Space or from the bottom left corner. A model on your own computer answers.
- Models page: download a light model, or be warned when one is too big for your computer.
- It can work in your apps: read a window, click, type, scroll and drag. It asks before it sends, deletes, buys or installs, and
  Escape stops it. So far this was tried in a practice app only, not yet with a model.
- Search the web without an account, after one click on Install.
- Talk to it: the orb in the bottom right corner. Not yet tried with a real microphone.
- Under Advanced, and off until you switch it on: a model or a search on another server.

## 0.0.1 — 2026-12-30
- The project's rules and licence.
