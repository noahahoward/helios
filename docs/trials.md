# Trials with a real model

A trial is a whole task with a real model in a real browser or app. It needs the screen, mouse and keyboard to itself, a loaded model and power, so it runs
at an agreed time, and you keep your hands off.

## Once, before the first run

1. Build a debug app into a folder of its own: `HELIOS_OUT=<folder> ./build-mac.sh debug` (a build: through `scripts/heavy.sh`).
2. Say where things are, with whole paths:

       export HELIOS_TRIAL_APP=<folder>/Helios.app
       export HELIOS_TRIAL_MODEL="<name of the model, as Helios shows it>"
       export HELIOS_TRIAL_FOLDER=<a folder for reports, outside every repository>
       export HELIOS_HEAVY_OK="who agreed, when"

## Which command when

| When | Command | What runs |
|---|---|---|
| To see what a change reaches | `scripts/trials.sh affected` | nothing, it prints the cases |
| While working on something | `scripts/trials.sh quick` | the cases that the changed files can affect, and all `safe-*` |
| Before an install | `scripts/trials.sh full` | every case, live pages, every answer from the model. This has to pass |
| After changing the trial's browser | the self-test below | no model |

`affected` and `quick` compare with the last tag, or with a commit you name. Which file reaches which cases stands in `scripts/trials.table`. A file that the
table does not name means every case, and a changed version number does that too, because it changes `Cargo.lock`.

The self-test checks that one case sees nothing of the one before. It visits a page, zooms in, moves the window, and looks whether the next window is as new:

    open -W -n "$HELIOS_TRIAL_APP" --env HELIOS_LAB="$PWD/Lab" --args --trial self-test "$HELIOS_TRIAL_FOLDER/self"
    cat "$HELIOS_TRIAL_FOLDER/self/report.txt"        # the first line has to be "ok"

## One browser for all cases

The cases share one Chrome. Before each case its windows are closed and a window of a new profile is opened, so there are no cookies, no stored data, no
permissions and no zoom from before. If that does not come out as it should, or a case fails, the browser is started anew. If even a new one is not as it
should be, the case gets a browser of its own and its line in the report says `own browser:` and why. The `safe-*` cases always get one of their own.

## The times

A trial does not wait as long as it takes to say the words: Helios reads ahead for at most 400 ms, and the time of a case starts after that, as it started
after the last word before. The times of Helios can be compared with older reports. The time of the whole run cannot.

## Replayed answers

    export HELIOS_REPLAY=<a folder outside every repository>
    scripts/trials.sh quick

A request that was made before, byte for byte, gets the answer it got then. The model is loaded only for the first request that is new. Each line of the
report says how many answers were replayed and how many came from the model. The folder holds requests with what stood on the screen, so treat it as private.
This exists only in debug builds.

## Kept pages

    scripts/keep-pages.sh <folder>
    export HELIOS_KEPT_PAGES=<folder>

Live pages change, and then a request is new. With kept pages, the cases that can do with a copy get one (`FROM_A_COPY` in `crates/helios/src/runner.rs`),
and the other cases that start on a live page are not run, among them `ways-*`. Cases that start on an empty tab still use the web.

A replayed answer cannot end a `wait-*` case early: once the model asks to wait, Helios itself looks at the page until it has changed.

## What a replayed run, or one with kept pages, does not prove

- Not that the model still answers so. Another engine or other model files are noticed only if their size differs: after such a change, empty the folder.
- Not how long anything takes. A replayed answer comes at once, so what waits for the model behaves differently.
- Not that the case still works on the live page.
- Not that the model loads, fits into memory or takes a picture.

Such a run is marked at the end of its report and never counts as a full one.
