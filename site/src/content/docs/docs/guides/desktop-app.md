---
title: Desktop app
description: What the Natamux desktop app starts, where it keeps its data and logs, and what happens when you quit.
sidebar:
  order: 8
---

The Rust desktop app starts a Rust daemon beside it, connects to it, and shows the task dashboard. For installation, see [Install Natamux](/docs/getting-started/install/).

## What the app does at start

1. Starts the sibling `natamux-daemon` on port 4317, or another free port when 4317 is taken. It listens on `127.0.0.1` only.
2. Sends the PATH of your login shell to the daemon through a private pipe. If the login shell fails or takes too long, it uses the app's PATH.
3. Waits for the daemon's health check, then opens the window.
4. Ships the Rust `natamux` and `nmx` commands beside the app and daemon. A command in a task terminal connects to this daemon.

If the daemon stops unexpectedly, the app shows an error and offers to restart the app.

## Menu

On macOS the menus are in the menu bar at the top of the screen. On Windows and Linux they are at the left end of the app's title bar: click a menu name to open it. While one menu is open, move the pointer to another name to open that one. There the title bar shows a task's name when a task is open, and no screen name such as All tasks or Agents.

| Item | What it does |
|---|---|
| **Settings…** (`Cmd/Ctrl+,`) | Opens Settings, including the automatic update switch |
| **What's New** | Shows what changed in the running version. Above the item below |
| **Check for Updates…** | Looks for a new version now. On the app menu on macOS, the **Help** menu on Windows and Linux |
| **Check for Updates Automatically** | Off by default. Tick it to check about 30 seconds after the app starts, then every 6 hours. Next to the item above. Also in **Settings → General → Updates** |

The app also has View, Task and Tools menus. Links to release pages open in your browser.

## Notifications and the Dock

The Dock icon shows how many tasks need you, plus idle tasks whose finished turn you have not opened. **Notify me** is on by default; allow notifications when macOS asks to see the count. If it still does not show, turn on **Badge application icon** in System Settings → Notifications → Natamux. With **Notify me** on, a task that needs you or is done while the app is in the back shows a macOS notification with a sound. See [Notifications in the desktop app](/docs/guides/dashboard/#notifications). To hear of a task away from the computer, [run your own command](/docs/guides/dashboard/#run-your-own-command).

## Menu bar

On macOS the Natamux mark sits in the menu bar at the top right of the screen. Click it for a short version of the sidebar: the tasks that need you, the running ones and the ones with results you have not opened, up to 8 per group. Click a task to bring the window forward on it. The menu also has Open Natamux, New Task…, Settings… and Quit Natamux. To hide the mark, turn off **Show in menu bar** in Settings → General.

## Keep the Mac awake

A Mac that goes to sleep stops every agent, and the phone page does not answer. So on macOS the app holds off idle sleep:

- while an agent works. An agent with no sign of life for 2 hours no longer counts;
- while the [phone page](/docs/guides/phone/) is on and a task with a workspace needs you.

The screen can still turn off. It works on battery too, so a long run uses the battery. It cannot stop the sleep of a closed lid: on battery a closed Mac always sleeps, and on power it sleeps when no external display is connected.

It is on by default. To turn it off, use **Keep the Mac awake** in Settings → General. The Mac can sleep again when you quit Natamux.

## Full Disk Access on macOS

Programs in a Natamux terminal, agents too, get the permissions you give Natamux, as programs in Terminal do.

1. Open **System Settings → Privacy & Security → Full Disk Access**.
2. Click **+** and add `Natamux.app` from Applications. Turn it on.
3. Quit Natamux and open it again.

The grant stays after updates. The first update to a version signed with the Natamux certificate needs it once more: select the old Natamux entry, remove it with **−**, then add Natamux again.

You can also add Natamux under **Developer Tools**, so programs built in Natamux skip the Gatekeeper scan. Other permissions, such as the microphone, the camera, AppleScript or the local network, macOS asks for the first time a program needs them.

## Custom agents

**Settings → Agents** lists the built-in agents and your custom agents. A custom agent runs a built-in agent with your own command, such as a shell function that points Claude Code at another model, or runs any other agent CLI. Click **Add agent**, fill in **Id**, **Based on** and **Command**, then click **Save**. The new agent shows in every agent picker at once. See [Custom agents](/docs/agents/other-agents/#custom-agents-a-built-in-agent-with-your-own-command).

## Custom file extensions

Some projects keep code in files with an extension of their own, such as PHP code in `.phpx` files. To colour such files and show their icon, open **Settings → Editor → Languages**, pick the language (for example **PHP**) and type the extensions in **Extensions**, split by commas: `phpx, inc`. Press Enter, or click elsewhere, to save. The line under the group lists every extra extension. An open file takes the new colours when you open it again.

The editor colours Shell, C, C#, C++, CSS, Go, Haskell, HTML, Java, JavaScript, JSON, Julia, Markdown, OCaml, PHP, Python, Ruby, Rust, Scala, TypeScript and YAML files, and a few more.

## Phone

To use Natamux from your phone, open **Settings → Phone**. Turn **Phone page** on, type your Tailscale host name in **Allowed host names**, and click **Pair phone** for a one-use code. **Paired phones** lists each phone with **Revoke**. The **Set up** card has the `tailscale serve` command to copy. No terminal is needed for the rest, also on Windows. In Strict mode the page is off. See the [phone guide](/docs/guides/phone/).

## Task ids in the sidebar

A sidebar row shows the task's title, so long titles have room. To see each task's id before its title, turn on **Settings → Appearance → Task ids in the sidebar**. With it off, the id is still in the row's tooltip, the title bar and the details panel, and the sidebar filter still finds a task by its id.

## Updates

The app updates itself, the way other desktop apps do. It looks for a new version when you choose **Check for Updates…**. Timed checks are off by default; tick **Check for Updates Automatically** to turn them on.

1. You choose **Check for Updates…**, or, with timed checks on, about 30 seconds after the app starts and then every 6 hours, the app asks GitHub for the latest release.
2. The app checks the signed release and downloads the right file for an install it can update itself. The status bar shows what it does: **Checking for updates…** (for a check you asked for), then **Downloading 1.0.6 · 42 MB**. **Check for Updates…** is off while a check or download runs.
3. It checks the signature of `SHA256SUMS.txt` of the release, then the download against `SHA256SUMS.txt`. On macOS it also runs `codesign --verify --deep --strict`, which checks that the code signature is intact, not who signed it; the signature of `SHA256SUMS.txt` proves who published. It checks the version too. A release without a valid signature is not installed.
4. The status bar shows **Restart to update**, and the menu has **Restart to Update to 1.0.6**, while the downloaded update is ready. After **Check for Updates…**, a dialog also offers **Restart Now** or **Later**. A timed check never opens a dialog: it shows one message with **Restart Now** and **What's New** (the release page). A ready update is not checked or downloaded again; **Check for Updates…** shows its dialog again.
5. **Restart Now**, or a click on **Restart to update**, asks first when a task is running or an editor has unsaved drafts, and lists them. A task that waits for background work counts as running. **Restart now** goes on: the restart stops the agents, and a turn that is cut off does not go on by itself. Its task goes to **Needs input**, and **Resume** lets the agent go on. **Cancel** keeps the update ready for later. Then the app installs the new version and opens again. Tasks, worktrees and settings stay.
6. The first start of the new version shows **What's new in Natamux 1.0.6**: the release notes of that version, with a link to the full changelog. It shows once. **What's New** in the menu, the command palette or Settings shows it again.

**Settings → General → Updates** shows the running version and, under it, what the updater did last: "Up to date · last checked 3m ago", "1.0.6 is ready to install", or the error of the last check. Its **Check now…** button turns into **Restart to Update** while an update is ready. **What's New** next to it shows the notes of the running version.

How the new version goes in depends on how you installed the app:

| Installed as | Update |
|---|---|
| macOS app in Applications, or any folder you can write | Swapped in after you choose **Restart Now**. If the swap fails, the old app is restored |
| AppImage | **Restart Now** replaces the file and starts the new one |
| `.deb` | **Restart Now** installs it with `pkexec dpkg -i`, which asks for your password. If that fails, the app shows the `sudo apt install` command to run |
| Windows installer | **Restart Now** quits the app, runs the new installer without questions in the same folder, and opens the new version. If a file is in use, the old version opens again |
| `.tar.gz`, in a folder you can write | **Restart Now** swaps the new files into the folder and starts the new version. Other files in the folder stay |
| A macOS app run from the disk image, or a copy in a folder you cannot write | The app tells you about the new version and opens the release page. Download it yourself |

Releases from 0.1.18 have files for every system again, so an Intel Mac or Linux install of an older version, such as 0.1.2, updates itself again.

When a check fails, the app tries again at the next check. After **Check for Updates…** the app shows the error with **Try Again**, and the status bar shows **Update failed** until the next check; a click checks again. A failed timed check shows nothing. Every step is written to `logs/update.log`.

The check sends no data about you or your tasks. See [Security and privacy](/docs/help/security-and-privacy/).

## Where things are

The app keeps its files in the user data folder.

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/Natamux` |
| Windows | `%LOCALAPPDATA%\Natamux` (an older install: `%APPDATA%\Natamux`) |
| Linux | `~/.config/Natamux` |

A new Windows install keeps the folder in `%LOCALAPPDATA%\Natamux`, so a roaming profile does not copy your code and token to a server. An install that has `%APPDATA%\Natamux` and no `%LOCALAPPDATA%\Natamux\data` keeps using the old folder. Natamux does not move it by itself, because git worktrees and task files store absolute paths. To move it:

1. Quit Natamux.
2. Move the folder `%APPDATA%\Natamux` to `%LOCALAPPDATA%\Natamux`.
3. In each project, run `git worktree repair` with the path of each moved worktree.

| Path in that folder | Holds |
|---|---|
| `settings.json` | Whether timed update checks are on (`autoUpdate`), and `offline`. An older version also kept its repository here |
| `daemon-token` | The daemon token, readable only by you. It stays the same between runs |
| `daemon-port` | The running daemon's loopback port. The `natamux` command reads it |
| `data/` | Tasks, the task index and worktrees (`data/tasks`, `data/worktrees`) |
| `logs/daemon.log` | The daemon's output |
| `logs/update.log` | Update checks, downloads and installs |
| `updates/` | The downloaded update, until it is installed |
| app folder | The `natamux` and `nmx` commands ship beside `natamux-daemon` |

To use the commands in your own shell, see [Use the natamux command in your own shell](/docs/getting-started/install/#use-the-natamux-command-in-your-own-shell).

## Logs

Open `logs/daemon.log` to read the daemon's output. If it stops, the app shows an error with a restart action.

## Quit and close

- **Quit** stops the daemon, and with it every agent and terminal. The app asks first, and names unsaved editor drafts it would drop. Tasks, worktrees and their changes stay.
- **Closing the window** quits the app on macOS, Windows and Linux.

## Environment variables you may need

| Variable | Use |
|---|---|
| `--smoke` | Starts the app and daemon, checks the window and quits. For CI, not daily use |
| `NATAMUX_OFFLINE` | `1` turns [offline mode](/docs/help/security-review/#offline-mode) on: no update check, no `gh`, no `git` network call. Restart to change it |
| `NATAMUX_<AGENT>_COMMAND` | The program that starts an agent, for example `NATAMUX_CLAUDE_COMMAND`. Set it in the environment the app starts from. See [Environment variables](/docs/reference/environment-variables/) |

## Limits

- The apps are not signed with an Apple or Windows certificate, and not notarized. The macOS app is signed with a Natamux certificate, which keeps your privacy grants after an update. See [Install Natamux](/docs/getting-started/install/).
- The update check reads only the latest release. Pre-release versions are never offered.
