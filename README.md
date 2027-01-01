# Helios

Helios runs AI models on your Mac and can use your apps for you. Press a shortcut, type or say what you want, and watch it work step by step. It asks before it sends, buys, deletes or installs anything (you can tell it to ask only before it spends money), and Escape stops it at once.

## Install

Paste this into Terminal and press Return:

```bash
curl -fsSL https://raw.githubusercontent.com/noahahoward/helios/main/install.sh | bash
```

It downloads Helios, checks it, puts it into the Applications folder of your user and opens it. It needs a Mac with Apple silicon and macOS 27.3
or later, and nothing else. Run it again to bring Helios up to date.

What is new in each version stands under [Releases](https://github.com/noahahoward/helios/releases).

### The first time you open it

Installed with the line above, Helios simply opens.

There is no disk image to download yet. These steps are for when there is one:

macOS will say it could not verify Helios. That is expected. Helios is free and not part of Apple's paid developer
program, so Apple has not checked it. You only do this once.

1. Open **Helios** from Applications. When macOS says it was not opened, click **Done** (not Move to Trash).
2. Open **System Settings**, click **Privacy & Security**, and scroll down to **Security**.
3. Next to the message about Helios, click **Open Anyway**. The button is there for about an hour after step 1.
4. Confirm with your password or Touch ID, then click **Open Anyway** again.

To check your download first, compare this with the checksum on the release page:

    shasum -a 256 ~/Downloads/Helios-X.Y.Z.dmg

### Then

Press **Download** on a model, then **Switch on**, and press ⌃Space anywhere to ask for something. macOS asks you to allow
Helios to see and control your apps first.

## What it can do today

- Work in your browser and apps: open, search, click, type, scroll, and answer questions about what is on the screen.
- Find, open and delete your files: "delete my newest screen recording". It moves them to the Trash, after you said yes.
- Watch: "What happens in this video?", "What does he say?", "Tell me when the game starts".
- Play: 2048 in about two seconds, Tetris by looking at it, and towers, holes, walls and small houses in Minecraft Classic.
- Listen and speak, remember what has worked, look things up on the web without a browser, and look through the camera if you switch it on.

How well that works is measured with real tasks and written down in [docs/findings/trials.md](docs/findings/trials.md), also what does not.

## Updates

Helios can keep itself up to date. It asks once whether it may, and you can change that under **Settings** or press
**Check for updates** there. It then looks here on GitHub, once a day, whether there is a new version, tells you in two
sentences what it brings, downloads it, checks it and restarts when you are not using it. If anything goes wrong, the Helios you have stays.

The download is compared with the checksum that stands beside it on GitHub. It is not signed by the owner yet, so for now you trust this page on
GitHub, as you do with the line that installs Helios.

### Building it yourself

You need this only if you want to change Helios or would rather build what you run. It takes Xcode from the App Store, [Rust](https://rustup.rs)
and `brew install cmake ninja`, and says what is missing:

```bash
curl -fsSL https://raw.githubusercontent.com/noahahoward/helios/main/install.sh | bash -s -- --source
```

A Helios that was built like this also builds its updates.

## Uninstall

At the very bottom of the settings, or in a terminal:

    ~/Applications/Helios.app/Contents/Resources/uninstall.sh

(`/Applications/…` if you dragged it there.) It shows everything it would delete, with sizes, and asks first. Your settings,
history and models stay unless you say otherwise. With `--list` it only shows. It needs no password.

## Privacy

- The models run on your Mac. The app itself contains no networking code. Small separate programs go online, each only for its own job:
  - **Download** fetches the model you picked from huggingface.co and sends nothing about you.
  - **Web search**, if you have installed it, sends the words of a search to search engines and reads the pages that fit.
  - **Updates**, if you have switched them on or press the button, get the newest Helios from GitHub. Nothing about you is sent.
  - Under **Advanced** you can choose a model or a web search on another server. Then what you ask goes there. Both are off
    until you switch them on.
  - Only if you also say that the model's server is your own does it get what is on your screen, and the names of files it
    looks for, so that it can work in apps. Camera pictures are never sent.
- What you ask Helios to do in your browser goes online through your browser, as if you had done it.
- Helios does not save pictures of your screen or sound.
- The list of your tasks is kept in one file on your Mac that only your user account can read: what you asked, what
  Helios answered, how it ended, when, which app and how long it took. No pictures, sound, text read from your screen or
  files. Access keys and card numbers that Helios recognises are replaced by dots; a password you type into a request is
  not recognised. Tasks are removed after 30 days. Under **Privacy** you can choose 7 or 90 days or forever, delete
  them, or keep none: then nothing is written and the list is gone when you quit.
- Whole conversations are written to a file on your Mac only if you switch that on. What has worked once is saved there
  too, so it can be done again without the model.
- Helios remembers single words of what you ask for together with the app where it was done, such as "recipe" and Notes. You can see and
  delete them under **Saved actions**. They stay on your Mac.
- When you ask for a file, Helios looks through the names, sizes and dates of your files on your Mac. It never searches your Library or hidden
  folders. A model that runs elsewhere is not told about any of them, unless it is on a server you have said is your own.
- **Save a report for a bug** writes a text file you read first. It has no requests, answers or names, and Helios sends
  it nowhere.
- No account, no analytics.

## Requirements

- A Mac with Apple silicon
- macOS 27.3 or later
- 16 GB of memory. 32 GB or more is recommended

## Licence

[GPL-3.0](LICENSE). What Helios uses from others is listed in [THIRD_PARTY.md](THIRD_PARTY.md).
