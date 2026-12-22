# Design: desktop app updates

The desktop app finds a new release, downloads it in the background, and installs it when you restart, the way other desktop apps do. Build order step 11, the update part. Signing comes later.

> History: the sections below were written for the Electron app. The Rust app keeps the flow but not those parts: it starts the system `curl` (found through `PATH`, reads `~/.curlrc` and proxy variables) instead of `net.request` and `net.fetch`, shows the state in the status bar and in **Settings → General → Updates** instead of a popup, and has no `pnpm start` or `NATAMUX_DESKTOP_SMOKE` case. Offline mode (`NATAMUX_OFFLINE=1`) refuses every check, also the manual one. See `crates/natamux-update/src/transport.rs` and `crates/natamux-app/src/app/update.rs`.

## Why not electron-updater

- On macOS, electron-updater installs through Squirrel.Mac. Squirrel installs a new bundle only when it satisfies the code requirement of the running app. An ad hoc signature (the app has no Developer ID yet) names the hash of one build, so no later build satisfies it. Updates would fail on every Mac.
- It needs a `zip` target, `latest-*.yml` files, and a merge step for the two Mac builds in CI.
- The app's own updater needs no new package and works the same before and after signing.

## Where the update comes from

- Feed: `HEAD https://github.com/lenhatthanh20/natamux/releases/latest`. GitHub redirects it to `/releases/tag/<tag>` of the newest release that is not a draft and not a pre-release. The Rust app sends the `HEAD` request through `curl` and reads the tag from the redirect address (Electron used `net.request` with `redirect: 'manual'`). When the repository moves, GitHub redirects the old address too.
- Not the REST API (`api.github.com`): it allows 60 requests an hour for each address without a login, and shared networks and CI runners reach that. The dry run in CI got `403` from it.
- Files: `https://github.com/<owner>/<repo>/releases/download/<tag>/<name>`, from the owner and repository in the address the redirect ends at.
- The release must carry `SHA256SUMS.txt` (`release.yml` writes it), `SHA256SUMS.txt.minisig` (`scripts/sign-release.sh` adds it, see `docs/release-process.md`) and the file for the platform:

| Install kind | How the app finds it | File |
|---|---|---|
| `mac` | `process.platform === 'darwin'` | `Natamux-mac-arm64.dmg` or `Natamux-mac-x64.dmg`, from `process.arch` |
| `appimage` | Linux, `APPIMAGE` is set | `Natamux-linux-x86_64.AppImage` |
| `deb` | Linux, the app runs from `/opt/Natamux/` | `Natamux-linux-amd64.deb` |
| `windows` | Windows, `Uninstall.exe` beside `natamux-app.exe` (the NSIS installer put it there), and the user can write that folder | `Natamux-win-x64.exe` |
| `tarball` | Linux, not an AppImage, not in `/opt/Natamux/`, `natamux-daemon` and `natamux.desktop` beside the app (an unpacked `.tar.gz`), and the user can write that folder | `Natamux-linux-x64.tar.gz` |
| `manual` | anything else: a copied Windows exe, a `.tar.gz` in a folder the user cannot write, a Mac app run from a disk image or from a folder the user cannot write, Arm on Windows or Linux | none: the app opens the release page |

- A Mac app counts as `manual` when its path holds `/AppTranslocation/` or starts with `/Volumes/`, or when the user cannot write the folder that holds `Natamux.app`.
- An AppImage counts as `manual` when the user cannot write its folder.

## When it checks

- When **Check for Updates Automatically** is ticked: 30 seconds after the app starts, then every 6 hours while it runs.
- **Check for Updates…** in the menu checks now. It is on the app menu on macOS and on the **Help** menu on Linux and Windows.
- A manual check opens a small popup over the window at once (see Popup below). Timed checks show none.
- **Check for Updates Automatically** (a tick in the same menu, and in the dashboard's Settings dialog) turns the timed checks off and on. It is saved as `autoUpdate` in `<user data>/settings.json`, off by default: only `true` turns it on. A manual check works unless offline mode is on, or an administrator set `"updates": false` in the settings file of the machine (no check and no download, timed or manual; the reason is "Updates are turned off by your administrator").
- Electron only: no check when the app was not packaged or in smoke mode. The Rust app has neither case.

## What counts as newer

- Versions are `MAJOR.MINOR.PATCH`, with an optional `v` in front. A tag with anything else, such as `-beta.1`, is never offered.
- Newer means a higher number, compared part by part with `app.getVersion()`.
- `NATAMUX_UPDATE_AS_VERSION=0.0.0` makes the app act as that version, so a release can update to itself. For tests only.

## States

```
idle → checking → up-to-date
                → available → downloading → ready → (restart) → installing
                                          → failed
        any step → failed
```

- Before `available`, the app checks the signature of `SHA256SUMS.txt` (see below), for every install kind. An unsigned release is not offered, not even as a link.
- `available` with kind `manual`: the app shows a dialog with **Open the Release Page** and **Later**. It downloads nothing.
- `available` with any other kind: the download starts at once.
- `ready`: the app shows a dialog: "Natamux 0.1.5 is ready. Restart to update." with **Restart Now**, **Later** and **What's New** (opens the release page). The menu item becomes **Restart to Update to 0.1.5**.
- A version the user answered with **Later** asks again only after the next start. The menu item stays.
- A timed check that fails stays quiet; the next timed check tries again. A manual check shows the error.

## Popup

Electron only. The Rust app has no popup; the status bar shows **Checking for updates…** and the download.

A manual check shows a small frameless window over the main window (on the screen when the main window is closed) until the first dialog:

- `checking`: a spinner, **Checking for updates…** and the running version.
- `downloading`: **Downloading Natamux 0.1.5…**, the MB done of the total, and a progress bar. Without a `content-length` the bar runs without an end.
- **Hide** or `Esc` closes it. The check or download goes on, the menu shows the state, and the dialog still comes at the end.
- It stays at least 600 ms, so a quick check does not flash it. It closes before any dialog.
- The page is a `data:` URL (`update-popup.ts`): no preload, sandboxed, a CSP that loads nothing, no navigation, no new windows. The app sends each change with `executeJavaScript('show(<JSON>)')`, only when the text or percent changes.
- Colors are the dashboard's popover colors, light or dark as the system. No animation with reduced motion.

## Download and checks

- First the app downloads `SHA256SUMS.txt` and `SHA256SUMS.txt.minisig` (each refused above 64 KB) and checks the signature (`fetchSignedSums` in `release-signature.ts`): by `RELEASE_SIGNER`, trusted comment exactly `natamux <tag>` of the release the redirect led to, and that version newer than the running one. A missing signature or any failed check stops here, with the reason in the log and, for a manual check, in the dialog. There is no unsigned fallback. `docs/release-process.md` lists every check.
- Folder: `<user data>/updates/<version>/`. Before a download the app removes the other version folders there.
- The file downloads to `<name>.part` with `curl`, which uses the system proxy settings, then is renamed.
- The app compares the SHA-256 of the file with its line in the signed `SHA256SUMS.txt`. A missing line or a different hash removes the file and fails.
- `mac` only:
  1. `hdiutil attach -nobrowse -readonly -mountpoint <folder>/mnt <dmg>`;
  2. `ditto` the `Natamux.app` from it to `<folder>/Natamux.app`;
  3. `hdiutil detach`;
  4. `codesign --verify --deep --strict` on the copy;
  5. `CFBundleShortVersionString` of the copy must be the new version.

  A file the app downloads itself gets no quarantine flag, so macOS does not ask again when the new version opens.
- `tarball`: the app unpacks the checked archive with the system `tar` into `<user data>/updates/<version>/tar/`. Only top-level regular files are allowed, and `natamux-app`, `natamux-daemon`, `natamux` and `nmx` must be there. Anything else stops the update.
- `appimage`: the file goes to `<AppImage folder>/.Natamux-<version>.AppImage.part`, gets mode `0755`, and is renamed over the running AppImage once it is checked. Linux keeps the old file open for the running app. The next start runs the new version, even without a restart.

## Install on restart

**Restart Now** asks first when a task is running (a stage that runs or waits for background work counts) or a draft is not saved, and lists them. The buttons are **Restart now** and **Cancel**. Then:

| Kind | What happens |
|---|---|
| `mac` | The app writes `<folder>/install.sh` and starts it detached with `/bin/sh`. The script waits until the app's process is gone. It renames the old bundle to `Natamux.app.old`, moves the new one in, removes the old one, and runs `open` on the bundle. If the move fails, it puts the old bundle back and opens it. |
| `appimage` | The file is in place already. The app restarts with `APPIMAGE` as the program. |
| `windows` | The app writes `<folder>/install.ps1` and starts it hidden with `powershell.exe -File install.ps1 <app pid>`, then quits. The script waits up to 120 seconds until the app's process is gone (the app stops its daemon first), checks the installer against the signed hash again, and runs it silently with `/S /D=<app folder>`, so a custom install folder is kept. Then it opens the app again. When the installer fails, for example on a file in use, the old app opens. |
| `tarball` | The app copies each unpacked file to `<name>.natamux-new` beside the old one. Any error removes those copies, and the old files stay. Then it renames each copy over the old file (Linux allows this for a running program) and restarts. Other files in the folder stay. A `.natamux-new` file left from an earlier try stops the install with its path. |
| `deb` | The app runs `pkexec dpkg -i <file>` and waits. On success it restarts. When `pkexec` is missing or the password prompt is closed, it shows the command to run by hand: `sudo apt install <file>`. |

- `mac` and `windows` also install on a normal quit when an update is ready, without starting the app again.
- The script writes what it did to `<user data>/logs/update.log`.

## What's new

After an update the app shows what changed, without a browser (T-0301).

- Source: the build embeds `docs/releases/v<version>.md` of its own version (`include_str!` in `crates/natamux-app/src/app/whats_new_rules.rs`). No network, nothing new to trust. A version without notes does not build; `scripts/release.test.sh` already demands them.
- The dialog **What's new in Natamux X.Y.Z** shows the notes up to the `## Download` heading (the rest is for a fresh install), then a link to the site changelog for older versions. Footer: **Full changelog** and **Close**.
- It opens by itself once, about 1 s after the window opens. `whatsNewSeen` in `view.json` holds the version whose notes the app last showed or skipped:

| `whatsNewSeen` | `updates/<version>/` exists | Opens |
|---|---|---|
| the running version | any | no |
| an older version, or a value that is not a version | any | yes |
| a newer version (an older build started) | any | no |
| none | yes (the first update from a version before this feature) | yes |
| none | no (a new install) | no |

- After the check the app saves the running version, so the dialog opens once per version. When another dialog is open at that moment, nothing is saved and the next start tries again.
- Fake, smoke and `--shot` runs never open it by themselves.
- **What's New** opens it at any time: in the menu above **Check for Updates…**, in the command palette, and in **Settings → General → Updates**.
- The **What's New** button of the "update is ready" toast still opens the release page: that is the next version's notes, which the running build does not have.

## Log

`<user data>/logs/update.log` gets one line for each step: check, version found, signature result, download start and end, hash result, install start, and every failure with its reason.

## Security

- Everything comes over HTTPS from GitHub. Someone who can publish a release can publish a matching checksum, so the checksum file alone finds a broken download, not a forged release.
- The signature closes that gap: the minisign secret key is offline with the owner, never on GitHub, and the app trusts only the public key built into it. The comment `natamux <tag>` plus the version check stop an old signed release from coming back under a new tag (a downgrade, or an endless re-download on Linux).
- Versions up to v0.1.23 have no signature check.
- After signing (step 11): the Mac copy must also be signed by the same Team ID before the app installs it.
- Until then, releases sign the Mac app with a fixed self-signed certificate, so Full Disk Access and other macOS privacy grants survive an update (see `docs/release-process.md`). `Info.plist` has the same privacy usage descriptions as Ghostty, so macOS asks before a program in a Natamux terminal uses the camera, AppleScript and the like.

## Privacy

The check is one `HEAD` request to `github.com` without any data about you or your tasks. GitHub sees your IP address and the app's version in the `User-Agent`. Timed checks run only after you tick **Check for Updates Automatically**. `PRIVACY.md` says so.

## Files

The Rust implementation lives in `crates/natamux-update/src/` for release checks, signatures, downloads, and install rules, and in `crates/natamux-app/src/app/update.rs` for the app menu, dialogs, timers, and quit flow. The paths below are in the `legacy/electron` branch; they are not in the current tree.

- `packages/desktop/src/update/update-check.ts`: no Electron: version compare, install kind, file pick, checksum parse, the install script.
- `packages/desktop/src/release-signature.ts`: no Electron: `RELEASE_SIGNER` and the minisign check.
- `packages/desktop/src/update/update-popup.ts`: no Electron: the popup page, its texts and its window options.
- `packages/desktop/src/update/updater.ts`: the Electron side: timers, network, dialogs, menu state, install.
- `packages/desktop/src/main.ts`: the menu items and the quit hook.
- `packages/desktop/src/app/settings.ts`: `autoUpdate`.
