# Working on Helios

If this clone has `docs/private/`, read `handoff.md` (what the owner wants) and `helios-rust-plan.md` (how it is built) there
first, and `CLAUDE.local.md` for the rules of this machine.

- Engine builds, big downloads, models and benchmarks run only through `scripts/heavy.sh`, one at a time.
- When a task ends, stop every process you started and delete your temporary files. Check `ps` and `du`.
- Nothing personal in tracked files. `scripts/check-private.sh` looks for home folder paths and email addresses.

## Commits

- The author is `285120651+noahahoward@users.noreply.github.com`, set locally in this clone. Never the global address.
- Commit locally as the plan says. Do not push, tag or publish until the owner says so.
- Do not rewrite pushed history or move a pushed tag without the owner saying so.
- Never put a tester's name in a commit, comment or test.

## Versions (every push)

`MARKETING_VERSION` in `Config/Version.xcconfig` is the version About shows. Bump it with every push:

- Bug fix, speed or battery work, anything with no new capability: last number, 0.3.0 → 0.3.1.
- A new feature, or a visible change in how something works: middle number, last back to 0, 0.3.1 → 0.4.0.
- A rewrite or a break: first number. Only when the owner says so.

When several kinds are in one push, the biggest wins. Then, in the same push:

1. Add the new version at the top of `CHANGELOG.md` (date, plain bullets for the person using the app).
2. Rewrite `UPDATE-NOTE.md`: two plain sentences saying what this update is.
3. Tag the release commit `vX.Y.Z` (annotated) and push the tag with the branch.
4. Create the GitHub Release for that tag, titled `Helios X.Y.Z`, notes = that changelog entry, marked Latest, with
   the disk image and its checksum attached. Only after the owner says push.

`ReleaseFilesTests` fails if the version, the top changelog entry and the note disagree. Run `./test.sh --full` before a push.

## Rules the code must keep

- Our code is Rust. The Swift app in this repository is being replaced; do not add to it.
- No networking code in the app. Only the small programs for downloads, web search and outside models may reach the internet,
  each only for its job and only after the user turned it on or asked for it.
- No debugging ports and no local server ports. The user's own apps and browser are used through screen, cursor and keyboard.
- Nothing a model writes acts without the validator and the risk rules. That includes controllers.
- No private system interfaces. Few crates, each with a reason in `THIRD_PARTY.md`.
- No text from the screen, files or the user in logs.
- A feature is called supported only after its named test passed on that system.
