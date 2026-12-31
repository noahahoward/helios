# Helios

Helios runs AI models on your Mac and can use your apps for you. Press a shortcut, type or say what you want, and watch it work step by step. It asks before anything risky, and Escape stops it at once.

**Not released yet. The steps below apply to the first release.** This page describes what that release is being built to do.

## Install

1. Download `Helios-X.Y.Z.dmg` from the [latest release](https://github.com/noahahoward/helios/releases/latest).
2. Open it and drag **Helios** into **Applications**.

### The first time you open it

macOS will say it could not verify Helios. That is expected. Helios is free and not part of Apple's paid developer
program, so Apple has not checked it. You only do this once.

1. Open **Helios** from Applications. When macOS says it was not opened, click **Done** (not Move to Trash).
2. Open **System Settings**, click **Privacy & Security**, and scroll down to **Security**.
3. Next to the message about Helios, click **Open Anyway**. The button is there for about an hour after step 1.
4. Confirm with your password or Touch ID, then click **Open Anyway** again.

To check your download first, compare this with the checksum on the release page:

    shasum -a 256 ~/Downloads/Helios-X.Y.Z.dmg

Prefer to build it yourself? macOS does not block that. You need Xcode, [Rust](https://rustup.rs) and three tools from Homebrew:

    brew install cmake ninja jq
    curl -fsSL https://raw.githubusercontent.com/noahahoward/helios/main/install.sh | bash

### Then

Press **Download** on a model, press **Start**, and press ⌃Space anywhere to ask for something.

## Updates

Helios can keep itself up to date. It asks once whether it may, and you can change that under **Settings → Updates** or press
**Check for updates** there. Once a day it then looks here on GitHub whether there is a new version, tells you in two sentences what
it brings, builds it on your Mac from the source of the branch `main`, and restarts when you are not using it. That needs the same
tools as building it yourself. If anything goes wrong, the Helios you have stays.

## Privacy

- The models run on your Mac. The app itself contains no networking code. Small separate programs go online, each only for its own job:
  - **Download** asks huggingface.co for the model you picked and sends nothing about you.
  - **Web search**, if you have installed it, sends the words of a search to search engines and reads the pages that fit.
  - **Updates**, if you have switched them on or press the button, get the source of Helios from GitHub with `git`. Nothing about you is sent.
  - Under **Advanced** you can choose a model or a search on another server. Then what you ask goes there. Both are off until you switch them on.
- What Helios sees and hears stays in memory. Screenshots, camera pictures and sound are never saved.
- The list of your tasks stays on this Mac for 30 days. You can shorten that or switch it off.
- No account, no analytics.

## Requirements

- A Mac with Apple silicon
- macOS 27.3 or later
- 16 GB of memory. 32 GB or more is recommended

## Licence

[GPL-3.0](LICENSE). What Helios uses from others is listed in [THIRD_PARTY.md](THIRD_PARTY.md).
