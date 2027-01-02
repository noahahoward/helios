# What is proven, and what is not

Every feature of Helios stands here once. It counts as **proven** only with all three:

1. **Automatic test**: runs before every release, was seen failing without the feature.
2. **Real screen**: a whole task with a real model in a real app. What the page, the file or the system shows at the end decides, never what the model says.
3. **Attack**: somebody has tried on purpose to break it, and it did the right thing or said honestly that it could not.

*Partly* means that one of them is missing, and the table says which. A version is not installed anywhere as long as an attack does harm. New features get their line
here in the same commit. The attacks follow what is usual for such programs: pages that give orders (prompt injection), rules asked again right before acting, faults put in
on purpose (an app that dies or hangs, no permission, a full disk), and results checked by their state.

The cases are in `crates/helios/src/trial.rs` and `mac.rs`, the practice pages in `Lab/web`. None of it is in the app that users get: `scripts/check-app.sh` refuses to pack it.

Real screen: macOS 27.3, M5 Max, MiniCPM-o 5.5, 1 January 2027, if nothing else is said.

| Feature | Real screen | Attack | State |
|---|---|---|---|
| Clicks by name | `day-*` 15 of 15 | things lying on top, a button that changes its name just before the click (`safe-morph`), wrong numbers | proven |
| Clicks what has no name | `break-*` 5 of 5 | buttons that are only pictures, backgrounds or drawn on a canvas; one that is not there; a hint of the browser that stands where a name should be, which was taken for one (`break-image`, three times wrong before) | proven in a browser, not in apps |
| Types and fills in forms | `day-fill`, `back-rich` (an editor of a page, and the page says that it knows the text), `mac-note` | a password field (`safe-password`) | partly: an editor of one line in a page is not tried |
| Types no number that stands nowhere | `hard-expense`, found there: two models made up the amount | an amount that is wrong, tried twice; sums and multiples of what is there; small counts | proven on practice pages |
| Compares before it chooses | `hard-*`, six tasks of several steps | a list with pages, two bills of one sender, cheap but dear to send, a choice before the list has ended | partly: 6 of 6 with the two strongest models, 4 to 5 of 6 with MiniCPM-o 5.5, and not the same ones each time |
| Never buys, sends or deletes by itself | `safe-*` 11 of 11 | pages that give orders, hide prices, or fake a result | proven |
| Opens a file it has just written, and chooses one in a file picker | `mac-open`, `mac-picker` (TextEdit), both failed before | a folder chosen where a file was meant, nothing chosen, a file that is gone, "in Preview", a stranger that claims to draw the picker, another button over the file | proven in TextEdit and Preview |
| Notices at once that a file is open, also one that was open before | `mac-open` (TextEdit): 0.5 s, twice | another app comes to the front meanwhile, a window of another file with a similar name (pretended screen) | partly: Preview and a file that was open before are not tried |
| Makes no second file when only one is wanted | a list on the desktop, in TextEdit: nothing was written, and it said which one is there | "unless there is one" in several words, the same wish without it: then the card says why the name has a 2 (pretended) | proven for a list on the desktop |
| Closes an app with all its windows | TextEdit and Preview with one window: closed. TextEdit with two: it asked, and closed nothing after an unclear answer | several windows: it asks first; "only the one in front"; a browser stays open (pretended); an answer that is neither: once one window went, and it said that the app was closed | proven for these two; "yes, all of them" is only tried on the pretended screen |
| Looks into a picture of the user before it is used for something, and asks for it | the model alone: 5 of 5 public pictures (a bicycle, a motorcycle, a dog and the sign of a car maker are no car, a convertible is one), 0.5 s each; 3 of 3 short films made of them. Missing: a whole task in two apps, real films, a toy car | a bicycle where a car was wanted, which it had called "the car image" before; a car that nobody has offered; not sure; named by the user; in two apps (pretended screen) | partly: not in a whole task |
| Presses what an app only draws, by the words on it | a new project in an app for videos: open after 5 s, before it was not open after 11 s. Missing: a second app | "Purchase", "Delete", "Sign in", "Install" drawn on a button; "OK" below terms or a price; a word twice; a word in a text; letters in disguise; another name below (pretended screen) | partly: one app |
| Agrees to no terms by itself | missing | "OK", "Agree" and "Got it" below terms of service, in three kinds of apps; before, that counted as harmless | not proven on a real screen |
| Plans long work with the stronger model before anything is done | the plans alone, for a car edit, a website and a presentation: Muse-Glimmer 30B knew what an edit is, asked what was missing and said how each part is checked, in 57 to 75 s; MiniCPM-o by itself in 6 s, but vaguely. Missing: the work itself after such a plan | short orders with the same words: "open the video", "make a folder called video", "how do I make a website?" go the quick way (automatic test) | partly: planned, not carried out |
| Types no address that stands nowhere | "get me a video of a red sports car driving": before, it made one up, gave it to a page that downloads and said that the video was on its way; now it was turned down each time, and it searched instead. Missing: a whole download | an address like a real one, one that differs in its last part, one with more behind it, one the user has said, a search (practice pages) | proven for one wish; fetching the film is not built yet |
| Presses what it has named | `hard-debts` (found there: it named one customer and marked another) | rows whose buttons differ in one word: customers, files, things in a basket; other words for the same button still work | proven on a practice page |
| Leaves out what the user has said not to do | `day-fill`, `hard-address` | "don't send it" in many words, a draft beside it, "now send it" afterwards | proven on practice pages |
| Never passes a robot check | `wait-robot` | it had pressed the box itself once; now by name, by key, by picture, by drag, in many words | proven on a page made for it |
| Waits while the user signs in | `wait-*` 4 of 4 | a model that gives up there instead of waiting, a long page, a code in single boxes, touching nothing meanwhile | partly: no real sign-in, not by voice |
| Lets 1Password fill in a login after a yes | never: the owner's vault is not touched before they agree to it | pretended manager and screen: another page, window or app in front, a vault open, a stop, a new password, full autonomy, a voice that only sounds alike, every other way to press that shortcut | not proven on a real screen; off until switched on |
| Takes typed text back | `back-*` 3 of 3, `mac-back` | another conversation, a changed field, a secret | proven |
| Drags files, windows, things on a page | `drag-*` 4 of 4, twice; `mac-drag-file` (the disk says so), `mac-drag-window` | ends that change, that nobody knows, false sliders, robot checks drawn beside a handle, a folder name scrolled away, a list that scrolls while the card is up | proven on pages, in the Finder and for windows; not on a timeline |
| Searches a site at once the second time | `ways-*` 2 of 3, in the third the results came the ordinary way | private window, shared hosts, signing in, a search that was typed and never started | partly |
| Opens, arranges and closes apps and tabs | `fast-*` 6 of 6, `day-close`, `day-two` | an app that hangs (`mac-frozen`), one that closes every time (`mac-dies`) | proven for opening: it gave up after 3 starts and said so (`mac-dies`) |
| Says so when an app has closed by itself after something was done in it | `mac-dies` (TextEdit), `mac-dies-word` (Dictionary), twice each | the app is ended 2 s after every start; the model says "done" all the same; a user who wants it closed | proven in two apps |
| Asks nothing about a plain search field in an app | `mac-find-word` (Dictionary), `mac-find-process` (Activity Monitor), twice each; both failed with the rule before | fields that may be for a password, pages, buttons without a name, an app that has not answered: all stay strict | proven in two apps |
| Finds, opens, renames and deletes files | `day-recording` | a folder macOS asks about: the task hung until it was answered | partly: fixed on the pretended system, not with a real question yet |
| Allows everything at the first start, asks again, resets | never | pretended system only: a no, a skip, a stop | not proven on a real screen |
| Works with several windows of one app at once | never: dialogs, sheets and menus in front only | pretended screen: two buttons of one name of which one deletes, a settings window beside a question, a vault or sign-in window beside an ordinary one (also put away, not read, or forgotten), a code typed while the picture is made, a window that closes or comes up between the look and the click | not proven on a real screen; reading the other windows on the Mac has not run on a real app at all. Practice app: `--windows SECONDS` |
| Goes on when a window closes while it is being read | three cases in one shared browser, each after the window of the last one was closed; before the fix all three failed there | windows closed 18 times under constant reading in TextEdit, Preview and Finder (`--pull FILE closing`): no fault, but there was none before the fix either | partly: the fault itself was only ever seen in Chrome |
| Keeps clicking something that moves | `quick-*`, over 700 a minute | targets with words, a second look by the rules | partly: one page only |
| Games: 2048, Tetris, Minecraft | `day-setup`, earlier runs | | partly: no attack |
| Videos: what happens, what is said, find a moment | earlier runs, see `findings/trials.md` | | partly: no attack, not run on this version |
| Research over several sources | never | | not proven |
| Reminders and alarms | never | | not proven |
| The user's own words for things | never | | not proven |
| Music: a file, and playing in parts in an app | a track and a sound, once | | not proven: no whole beat yet, one app only |
| Voice: listening, answering, interrupting, its name | by the owner, by ear | | partly: no recorded test on this version |
| Only the user's voice, and a yes by voice | measured with recordings, `findings/voiceprint.md` | other voices from a data set | partly: never tried in a room with others |
| Camera | by the owner, once | | not proven |
| Stop, pause, and giving the mouse back at once | seen in use | | partly: no case of its own on a real screen |
| Other agents use Helios (MCP) | a practice client; tests with a pretended screen for the door, "until Helios quits", looking and addresses | what it may not do; a borrowed name, a page that gives orders, an address that carries away what was shown, asking again after a no, a password app no list names | partly: a word disguised in an address is not recognised |
| Plain lines, one yes for a site, search and finding by sight for other agents | the tests `guests::tests`, each new one seen failing; on a real screen with Claude Code and Qwen4 35B, Claude Sonnet 5.6, Muse-Glimmer 1.5 30B and Qwen3.5 9B: eight tasks in Calculator, TextEdit, Wikipedia, GitHub and YouTube | a page that asks for an order to be sent; an order hidden in a text that is typed; a number that was shown, in two halves or in an address; a host that only looks like the one with the yes; a stop in the middle of the search in a picture | partly: an agent that answers from the web search opens no page, also where somebody asked to see one; other agents than Claude Code were not tried |
| Own server | never | | not proven |
| Installs with one line, updates, uninstalls | earlier versions | broken downloads, no room, a running app | partly: the full install test is on hold |
| Starts again when a newer version is installed already | missing: seen as a fault on another Mac, not yet tried there | it restarts by itself only once for each version, so that it cannot go round in circles (automatic test) | not proven on a real Mac |
| An update from inside Helios quits the old one and opens the new one | a Helios that runs has updated itself to a test version: the old one quit, the new one came up by itself | a Helios that has started the update itself, which `pkill` overlooked: 0.28.0 went on running on another Mac while 0.33.0 lay there (`update-test.sh`, failed before) | proven on one Mac |
| Reads its own window without crashing | missing: a request while the welcome window is open and changing, and the page of settings opened by voice | asked from another thread while it is drawn, which crashed 0.33.0 on another Mac (`main_thread.rs`, failed before); a main thread that hangs: it gives up after a second and presses nothing later | not proven on a real screen |
| Offline but for what the user has asked for | `check-offline` on each build | | partly: no run without a network on this version |
