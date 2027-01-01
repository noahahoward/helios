# Releasing Helios

## Once

1. **The key that signs updates.** Make it with a passphrase, and keep a copy of both files and the passphrase somewhere
   that is not this Mac:

       ssh-keygen -t ed25519 -f ~/.ssh/helios-release -C helios-release

2. **Its public half goes into the app.** This writes the one line without the comment, then commit the file:

       echo "helios namespaces=\"helios-update\" $(cut -d' ' -f1,2 ~/.ssh/helios-release.pub)" > App/update-signers

   Until this file is in the app, updates are **not** checked for a signature.
3. **The certificate the disk image is signed with.** Then export it from Keychain Access and keep that copy too:

       ./make-signing-identity.sh --release

Whoever holds the first key can put any program on every Mac that runs Helios. If it is lost, no installed Helios
takes another update: everybody has to install again by hand.

**Changing the key** is nearly as bad, so avoid it. A last version signed with the old key can carry the new public key,
but there is only ever one signed version: a Mac that was not updated while that one was the newest refuses everything
after it and has to install again by hand. So leave it as the newest for a good while. To sign it, commit the new public
key in the release commit. `sign-release.sh` refuses then, because it checks against the new key, so sign by hand with
the old one:

    mkdir -p signed && rm -f signed/version.sig
    printf 'version X.Y.Z\ncommit %s\n' "$(git rev-parse HEAD)" > signed/version
    ssh-keygen -Y sign -f ~/.ssh/helios-release -n helios-update signed/version

## Every release

1. Raise the version, write `CHANGELOG.md` and `UPDATE-NOTE.md`, and commit. This is the release commit.
2. `./test.sh --full` has to pass on that commit: also the real install and uninstall. Read what it says the install has put there.
3. Make the disk image from that commit. It runs every test, also the one with a model, so agree on a time for it:

       HELIOS_HEAVY_OK="who agreed, when" ./make-release.sh

4. Sign the version and commit the signature. The release commit stays as it is; the signature comes after it:

       ./sign-release.sh ~/.ssh/helios-release
       git add signed && git commit -m "signature of X.Y.Z"

5. Tag the release commit (not the signature commit): `git tag -a vX.Y.Z -m "Helios X.Y.Z" HEAD~1`
6. Try the disk image in `releases/` on another account or Mac: download it, open it, follow the first-open steps.
7. Pack the ready-made app, which the one line in the README and the updates get. Build it with `HELIOS_OUT=<folder> ./build-mac.sh release`, then
   `scripts/pack-ready.sh <folder>/Helios.app <folder>`. Attach `Helios-mac.zip` and `Helios-mac.txt` to the release, **in the moment it is made and
   under these names**: the newest release without them cannot be installed.
8. Push `main` with the tag, and create the GitHub Release `Helios X.Y.Z` with the changelog entry as notes, the disk image
   and its `.sha256`, marked Latest.

Before the owner's key goes into the app, `signed/version` has to name the checksum of the ready-made app too, and `update.sh` has to check it. As
it is, an app with the key builds its updates from the source, which needs tools that hardly anybody has.

Every push that is meant to reach users as an update needs steps 1, 2, 4, 7 and 8: what is pushed without a new signature is
not offered to anybody.

## Open before the first release

The disk image is signed with "Helios Release", but an update is built and signed on the user's Mac with that Mac's own
certificate. macOS will most likely take the first update of a disk image for another program and ask for the permissions
again. Later updates keep the Mac's certificate. Decide before the first release whether that is acceptable, and say it
in the release notes if it stays.

## What the signature does and does not do

An installed Helios with a key builds only the commit that `signed/version` names, only if `signed/version.sig` is the
owner's signature of that file, and only if the version is newer than its own. Somebody who can write to the repository
can therefore not hand out code of their own, and not an old version either. They can still hold new versions back.

- Copies that were installed before the key was added have no key. Their update to the first version with one is not
  checked.
- `install.sh` builds the newest `main`, signed or not: whoever runs it trusts GitHub at that moment, as with the line
  that fetched it.
