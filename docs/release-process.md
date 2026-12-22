# Release process

How a version gets from `main` to users. The desktop app installs an update only when `SHA256SUMS.txt` of the release is signed with the release key, so every release has a signing step on the owner's Mac.

## One command

Once per Mac, run `scripts/setup-release-signing.sh` (see [The tag key](#the-tag-key)). Then, after the release pull request is merged and the `main` dry run in step 1 passes:

```sh
git fetch --no-tags origin main && git switch --detach origin/main
scripts/release.sh vX.Y.Z
```

It does steps 2 to 5: it asks before it makes and pushes the signed tag, waits for the Release run, and runs `scripts/sign-release.sh`, which asks y/N and the minisign password. Run it again with the same tag if it stops after the tag is pushed.

## Steps

1. On a branch: set the version in every `crates/*/Cargo.toml`, `Cargo.lock`, the macOS app bundle, `plugins/natamux/.claude-plugin/plugin.json`, and the homepage. Write `docs/releases/vX.Y.Z.md` and the changelog section (the docs skill says how). `scripts/release.test.sh` and the required Rust checks must pass on the pull request. Merge to `main`.
   The `main` push with the new release note warms the Intel macOS build cache. Run `gh workflow run release.yml --ref main -f tag=main -f publish=false`, then wait for that Release run to pass before tagging. A dry run (`publish=false`) may reuse compiled output from the Intel and Windows caches. A run that publishes (a tag push) is a clean build: it restores no `target` folder and no file times, only the cargo download folders that `Cargo.lock` checksums. A cargo version bump or a change of `Cargo.lock` needs `THIRD-PARTY-RUST.md` made again: the `supply-chain` job runs `cargo about generate --locked --fail about.hbs`, fails on a difference and uploads the made file as the artifact `third-party-rust`. Replace the file from it.
2. A release tag must be on `main`: the Release run fails when the tagged commit is not on `main`. Tag the merge commit with a tag signed by your SSH key (see [The tag key](#the-tag-key)) and push it:

   ```sh
   git tag -s vX.Y.Z -m "Natamux vX.Y.Z" <commit on main>
   git push origin vX.Y.Z
   ```

3. The Release workflow (`.github/workflows/release.yml`) builds the app on every system, runs `scripts/advisory-dates.py` and `scripts/audit.sh` before the build (a passed review date, or an advisory that is not ignored, fails the run), uses fixed runner labels (`ubuntu-24.04`, `windows-2025`), starts the Linux build for about 12 seconds under `strace` (`connect`, `sendto`, `sendmsg`, `sendmmsg`) to check its network calls, twice: with default settings, and with the update check on plus `NATAMUX_OFFLINE=1`, checks the app icons (the Windows exe has its icon resource; the deb, AppImage and tar.gz carry `natamux.desktop` with `StartupWMClass=natamux` and a 256 px icon), writes the build record of each platform (`Natamux-<platform>.buildenv.txt`: `rustc -vV`, `cargo -V`, the runner image name and version, and on Linux the installed build packages), writes `SHA256SUMS.txt` and the SBOM files (`Natamux-<platform>.cdx.json`, from v1.0.31; they hold the bundled SQLite as its own component and name the `rustc` version), gives each download, SBOM and build record file a build provenance attestation, and makes a **draft** release with every file. The workflow runs only for `v*` tags and by hand (`tag=main` for a dry run), never on pull requests. `/releases/latest` skips drafts, so no app and no download link sees it yet.
4. On the Mac that holds the secret key and the tag you made, after the run is green and **within 3 days** of it:

   ```sh
   scripts/sign-release.sh vX.Y.Z
   ```

   It checks that:
   - the tag is `vX.Y.Z`, signed by a key in your allowed signers file (`git verify-tag`), and the same object here and on GitHub. It trusts your local, signed tag, not GitHub's: someone who can push could move the tag there, and a `git fetch` can bring their tag here, but they cannot sign it with your key;
   - the tag's commit is on `main`;
   - the release is a draft, not marked as a pre-release, with exactly the six download files, the four SBOM files (`Natamux-<platform>.cdx.json`), the four build record files (`Natamux-<platform>.buildenv.txt`) and `SHA256SUMS.txt`, and `SHA256SUMS.txt` lists them with the SHA-256 digests GitHub computed;
   - the push Release run of the tag succeeded and built that commit;
   - the build artifacts of that run hash to exactly the lines of `SHA256SUMS.txt`. A stolen token can replace release files and `SHA256SUMS.txt` together, but not the artifacts of a finished run. The artifacts last 3 days (`retention-days` in `release.yml`). After that the script stops; re-run the Release workflow, then sign within 3 days.

   It shows the commit, the run, `SHA256SUMS.txt`, and from your local repository the commits and the changed files since the previous release tag. Read them, then answer. On `y` it signs `SHA256SUMS.txt` in minisign's legacy form (`-l`) with the trusted comment `natamux vX.Y.Z`, checks the signature against `RELEASE_SIGNER`, uploads `SHA256SUMS.txt.minisig`, and publishes the draft as the latest release. minisign asks for the key's password. It works in a new `mktemp -d` folder and leaves it there.
5. Check the published release: `scripts/release.test.sh --published` (needs `minisign`).

The install scripts `site/public/install.sh` and `install.ps1` download the release files by name, with `SHA256SUMS.txt` and `SHA256SUMS.txt.minisig`. They install the newest release, or the one named in `NATAMUX_VERSION` (a tag such as `v1.1.0`). Renaming a file means changing the scripts; `scripts/install.test.sh` checks the names against `release.yml`.

Never publish the draft by hand: a release without `SHA256SUMS.txt.minisig` updates no app, and timed checks keep failing until it is signed.

Do not re-run the Release workflow once signing has started. A re-run replaces the files and `SHA256SUMS.txt` of the draft (`--clobber`), so a signature made before it no longer matches and apps refuse the release. That fails closed: sign again.

## The release key

- A [minisign](https://jedisct1.github.io/minisign/) key pair, made once on the owner's Mac: `minisign -G -p ~/.minisign/natamux.pub -s ~/.minisign/natamux.key`. The secret key has a password, stays on that Mac and an offline backup, and is never on GitHub or in CI. `NATAMUX_MINISIGN_SECRET` points the script at another file.
- The public key (key id `3F449A1E170BB7A0`) is `RELEASE_SIGNER` in `crates/natamux-update/src/signature.rs`, and it is printed on the install page, the security page and in `SECURITY.md`. The release checks fail when it is not the pinned minisign key.

  ```
  RWSgtwsXHppEP5n4kgg1Q3yNIYODQNGsMQBKF93tjSRwzL1BrjeGoBpo
  ```
- If the key leaks, follow "If the release key leaks" in [`SECURITY.md`](../SECURITY.md): advisory, new key pair, release with the new public key, manual reinstall for users. A second public key kept offline is planned so that a leak needs no reinstall.

## The macOS signing certificate

Release runs sign `Natamux.app` with a fixed self-signed certificate (`scripts/sign-mac-app.sh`). macOS ties Full Disk Access and other privacy grants to the app's designated requirement. An ad hoc signature names the hash of one build, so every update lost the grants; with the certificate the requirement is `identifier "dev.natamux.app" and certificate leaf = H"<SHA-1>"`, which every later release meets. It is not an Apple Developer ID: Gatekeeper still blocks the first open, and the Developer ID will replace it.

- Make it once on the owner's Mac: `scripts/make-mac-sign-cert.sh`. It writes `natamux-codesign.p12` and its password into a new `mktemp -d` folder and prints the next steps: pin the SHA-1 in `mac_sign_sha1` of `scripts/package-rust-desktop.sh`, store the repository secrets `MACOS_SIGN_P12` (base64) and `MACOS_SIGN_P12_PASSWORD`, keep both files in 1Password, then delete the folder.
- A tag run (or a `publish` run) imports the certificate into a job keychain (`scripts/import-mac-sign-cert.sh`) and fails when a secret is missing or the certificate is not the pinned one. Main dry runs sign ad hoc. `scripts/mac-sign.test.sh` checks the scripts with a throwaway certificate on every run.
- The certificate is valid for 20 years. A new certificate, also after a leak, means every user grants Full Disk Access once more.
- Risk: whoever has the `.p12` can sign an app that macOS takes as Natamux and that gets its grants. It still has to reach the user's Mac some other way, and updates still need the minisign signature. Make a new certificate if the secret leaks.

## The tag key

Release tags are signed with the owner's SSH key. Set it up once:

```sh
scripts/setup-release-signing.sh             # ~/.ssh/id_ed25519.pub
scripts/setup-release-signing.sh <file.pub>  # another key
```

It sets this repository to sign tags with the key (`gpg.format ssh`, `user.signingkey`), adds the key to `~/.ssh/allowed_signers` when it is not there, and signs and checks a tag in a new, empty repository.

`scripts/sign-release.sh` checks the tag against `~/.ssh/allowed_signers` (or the file in `NATAMUX_TAG_SIGNERS`). Keep that file outside the repository: anyone who can push could add a key to a file in it.

## Package formats

`scripts/package-rust-desktop.sh` and `scripts/natamux-windows.nsi` make the downloads (T-0438: smaller packages; `dmg_mb` and `windows_installer_mb` in `docs/perf.md`).

| File | Format | Why |
|---|---|---|
| `Natamux-mac-*.dmg` | `hdiutil create -format ULMO` (lzma). It was `UDZO` (zlib). The app needs macOS 11 and `ULMO` needs 10.15, so every supported Mac mounts it. | Smaller download. If `ULMO` adds more than 1 s to the mount step of the update, use `ULFO` (lzfse) |
| `Natamux-win-x64.exe` | NSIS with `SetCompressor /SOLID lzma` as the first command after the includes. The unpack checks of the release job (`7z l`, `7z x`) read it as before. | Smaller download |
| `Natamux-linux-x64.tar.gz` | gzip, unchanged. `natamux-update` reads this format. | Installed apps update from it |
| `Natamux-linux-x86_64.AppImage`, `Natamux-linux-amd64.deb` | unchanged | |

An installed older app updates itself from the new dmg or exe: the dry run (`tag=main`) must show this on macOS and Windows before a release.

## What the app checks

Before it trusts any hash in `SHA256SUMS.txt`, the Rust app downloads `SHA256SUMS.txt.minisig` from the same release and checks it with `natamux-update`:

- the signature file has the four minisign lines, and its algorithm is `Ed`, the legacy form: Ed25519 over the file itself. The last Electron release also needs this form to read the new Rust release;
- its key id is the id of `RELEASE_SIGNER`;
- the Ed25519 signature of `SHA256SUMS.txt` is valid for `RELEASE_SIGNER`;
- the signature of the trusted comment is valid;
- the trusted comment is exactly `natamux <tag>`, where `<tag>` is the release `/releases/latest` led to;
- that tag's version is newer than the running app.

Any failure, including a missing `.minisig`, stops the update before the download. The check runs before the app offers anything: a copy that cannot update itself (a Mac app run from the disk image, a copied Windows exe) is not even shown the release page of an unsigned release. `SHA256SUMS.txt` and its signature larger than 64 KB are refused. A manual **Check for Updates…** shows the reason; a timed check writes it to `logs/update.log`. There is no fallback to the checksum alone.

The comment check ties a signature to one release. An old signed `SHA256SUMS.txt` uploaded under a new tag fails, so a stolen GitHub account cannot push an old, vulnerable version as an update.

## Limits

- Versions up to v0.1.23 do not check the signature. They still trust `SHA256SUMS.txt` of the release alone. Only versions with this check are protected, so the first signed release should ship soon, and users should update to it.
- The key is in the app. To change it, ship a release with the new key, signed with the old one. A leaked key lets its holder sign updates until every app runs a version with a new key. A lost key means apps cannot update themselves any more; users must download a new version by hand.
- The build is not bit-for-bit reproducible, and the apt packages of the runners are not pinned. The `buildenv.txt` files record the tools that were used instead.
- The signature proves the files are what the Release run built from the tagged commit. It does not prove the build is clean: a bad action or a bad dependency inside the build makes artifacts that pass every check. Only an independent rebuild would catch that. Read the change list the script shows.
- Freeze: GitHub, or someone who controls the repository, can keep serving an older signed release as the latest. Apps then see no update. They never go back to an older version, but they can miss a fix.
- The `main` ruleset blocks delete and force-push and requires the status check `rust-ok` to merge. No review is required (one maintainer). The tag ruleset "Release tags" covers `v*`: an existing tag cannot be deleted or moved, and creating a new tag is allowed. Secret scanning push protection is on. Still missing: a required review, so a stolen token with the right to merge can still change `main` through a pull request. The script's signed-tag check covers the tag, not what is on `main`.
