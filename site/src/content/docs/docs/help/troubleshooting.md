---
title: Troubleshooting
description: Fixes for the most common problems when you install and run Natamux.
sidebar:
  order: 1
---

Find the problem, then follow the fix. If nothing helps, check the [daemon log](#where-the-logs-are) and open an issue on [GitHub](https://github.com/lenhatthanh20/natamux/issues).

## macOS says the app is blocked

The app has no Apple Developer ID signature and is not notarized, so macOS blocks it the first time.

1. Open Natamux once.
2. Open **System Settings → Privacy & Security** and click **Open Anyway**.

If there is no button, remove the quarantine flag:

```sh
xattr -dr com.apple.quarantine /Applications/Natamux.app
```

## Windows says it protected your PC

The installer is not signed with a Windows certificate, so SmartScreen shows **Windows protected your PC**. Click **More info**, then **Run anyway**. Check the file against `SHA256SUMS.txt` first if you like; see [Verify the download](/docs/getting-started/install/#verify-the-download).

## Smart App Control blocks Natamux

Windows 11 can have **Smart App Control** on. It blocks every app that has no code signature, with no **Run anyway** button. Natamux is not code signed yet, so the installer and the app are blocked. The install command then says **An Application Control policy has blocked this file**.

To install Natamux, turn Smart App Control off: open **Windows Security → App & browser control → Smart App Control settings** and choose **Off**. On some Windows 11 versions you cannot turn it back on without a reset of Windows.

## Windows says VCRUNTIME140.dll was not found

Natamux 1.0.30 and older need the Microsoft Visual C++ runtime, which a new Windows install may not have. Then the app does not start after install, and Windows says **The code execution cannot proceed because VCRUNTIME140.dll was not found**.

Install the newest version of Natamux: it has the runtime built in. To keep an older version, install the [Visual C++ Redistributable for x64](https://aka.ms/vs/17/release/vc_redist.x64.exe), then start Natamux again.

## Natamux is not in Installed apps on Windows

Natamux 1.0.31 and older do not add an entry to **Settings → Apps → Installed apps** (Windows 10: **Apps & features**), so you cannot see or uninstall Natamux there.

Quit Natamux and run the install command again. It installs the newest version over the old one and adds the entry. Your tasks and settings stay: they are in `%LOCALAPPDATA%\Natamux` (`%APPDATA%\Natamux` on an older install).

## The AppImage does not start

An AppImage mounts itself with FUSE, which some systems do not have. Either install the `.deb`, or start the AppImage without FUSE:

```sh
./Natamux-linux-x86_64.AppImage --appimage-extract-and-run
```

## "command not found" when I start an agent

**Start agent** types the agent's command into the task's terminal. If the program is not installed, or not on the PATH, the shell prints `command not found`.

The commands are `claude`, `codex`, `gemini`, `copilot`, `cursor-agent`, `opencode`, `qwen`, `droid`, `amp`, `kimi`, `goose`, `aider`, `crush`, `cline`, `kiro-cli` and `muse`.

1. Check in your own terminal: `command -v claude`.
2. Install the agent and log in to it once, outside Natamux.
3. If the program has another name or path, set `NATAMUX_<AGENT>_COMMAND` for the daemon, with `<AGENT>` one of `CLAUDE`, `CODEX`, `GEMINI`, `COPILOT`, `CURSOR`, `OPENCODE`, `QWEN`, `DROID`, `AMP`, `KIMI`, `GOOSE`, `AIDER`, `CRUSH`, `CLINE`, `KIRO` or `MUSE`:

   ```sh
   export NATAMUX_CLAUDE_COMMAND=/opt/tools/claude
   ```

4. Restart Natamux so the daemon gets the new variable.

The desktop app uses the PATH of your login shell. If you installed the agent after you opened the app, quit the app and open it again. Use `NATAMUX_<AGENT>_ARGS` to add options to an agent's command line. See [Environment variables](/docs/reference/environment-variables/).

## The agent asks me to sign in

An agent that is not logged in shows its sign-in screen in the task's terminal and waits. In the first 30 seconds after the start, Natamux sees that screen: the task moves to **Needs input**, and the sidebar and the stage card show the agent's sign-in line and the terminal to open.

1. Open the terminal the message names, and sign in there as the agent asks.
2. The task goes back to **Running** when the agent starts work. If the agent shows an empty prompt, it lost the first prompt: send it again.

To skip this step for the next tasks, log in to the agent once in your own terminal.

## "The agent ended right after it started"

The agent exited with an error in the first 30 seconds, before it reported anything. Some agents do this when they are not logged in; others when a flag in `NATAMUX_<AGENT>_ARGS` is wrong or the agent is too old. The task fails with the agent's last line.

1. Open the terminal the message names and read the agent's output.
2. Fix the cause: log in, update the agent, or change `NATAMUX_<AGENT>_ARGS` (for a custom agent, its command in **Settings → Agents**).
3. Start the agent again with **Start agent**.

## The dashboard rejects my token

The dashboard shows "The daemon rejected that token. Paste the token it printed when it started."

- **Desktop app:** you are signed in automatically. If you see the token field anyway, quit and open the app again.
- **Daemon you started yourself without `NATAMUX_TOKEN`:** the daemon makes a new random token on every run and prints it once. Use the one from the latest start, or set `NATAMUX_TOKEN` to keep it.
- **CLI:** outside a task terminal, `natamux` finds the running desktop app by itself. "Natamux is not running": open the app. "NATAMUX_TOKEN is not set": Strict mode is on, `NATAMUX_URL` names another computer, or the app never ran here. Set `NATAMUX_TOKEN`, and `NATAMUX_URL` when the daemon is not on `http://127.0.0.1:4317`. The desktop app's token is in `daemon-token` in its [user data folder](/docs/guides/desktop-app/#where-things-are).

## The port is in use

- **Desktop app:** it uses port 4317 when free and any free port otherwise, so it starts anyway. The CLI reads the saved port. When you set `NATAMUX_TOKEN` yourself, it looks at 4317, so set `NATAMUX_URL` to the real address too. The log line "starting the daemon on port N" shows it.
- **Daemon you started yourself:** set another port with `NATAMUX_PORT`.
- Only one copy of the desktop app runs. Opening it twice focuses the first window.

## The daemon stopped

The desktop app shows "The Natamux daemon stopped" with the last lines of the log, or "Natamux could not start its daemon". Read those lines and the [log](#where-the-logs-are). If a repository was moved, remove its project and add the new folder with **Add project** in the sidebar.

## A task does not change state while the agent works

Natamux learns an agent's state from its hooks. If the task stays "ready" or never reaches "needs input":

1. Start the agent with **Start agent** in the task, not by hand. Natamux adds the hook settings only for sessions it starts.
2. Check that the `natamux` command exists in the task's terminal: `command -v natamux`. The desktop app puts it first on the PATH.
3. Set `NATAMUX_DEBUG=1` in the terminal to see why a hook did not arrive. `natamux hook` is silent otherwise and never blocks the agent.
4. A proxy on your machine can refuse calls to the daemon. Add `127.0.0.1` to `NO_PROXY`.

Agents without hooks are followed by their output and bell. They can report with `natamux ask` and `natamux done`. See [Agents and hooks](/docs/concepts/agents-and-hooks/).

## Automated tests does not start

**Automated tests** is not in the default pipeline; you add it from the catalog. It starts when the whole group before it is done. If that group is **Test spec and Implement**, Test spec waits for your approval. Open the task, read `test-spec.md` in the **Docs** tab, and click **Approve** on the **Ready for review: Test spec** banner. See [The review loop](/docs/concepts/review-loop/).

## The review keeps sending the task back

By default the Review agent may send the task back to Implement any number of times. To stop the loop, set **Agent send backs** in [project settings](/docs/guides/project-settings/#limit-the-send-backs), for example to `2`. The third time Natamux then refuses, and the task waits in **Needs input** with "Review sent the task back 2 times. Decide what to do." Read `review.md` in the **Docs** tab, then:

- fix the code yourself, or type to the agent in Terminal 1, and press **Mark as done** on Review;
- **Send back** with your own reason, which has no limit;
- or **Approve anyway** when the findings do not matter.

After any of these, Review may send the task back up to the limit again.

To change who reviews, pick another **Agent** for Review in [project settings](/docs/guides/project-settings/#choose-the-review-agent).

## Removing a workspace fails

Natamux refuses to remove a worktree that has files not committed: "T-0001 has N changes that are not committed. Commit or discard them first". Nothing is ended or deleted when this happens.

1. Open the **Changes** tab.
2. Commit the changes, or discard them in the terminal (`git restore .` and `git clean -fd` inside the worktree).
3. Remove the workspace again.

The branch is deleted only when git says it is fully merged (`git branch -d`). A branch that GitHub merged with a squash or a rebase also goes, when the task's pull request is merged and origin has every commit of the branch. Otherwise it stays, and you delete it with git when you are sure. Deleting a task with the force choice deletes its branch, merged or not.

## Creating a workspace says "unable to read tree"

The project's git repository lost objects, for example after a fetch that was cut short. Git still has the commit, but not its files, so it cannot check them out: "fatal: unable to read tree (…)" or "bad tree object".

Natamux checks the start of a new workspace first. When its files are missing, it downloads the remote branch again once (`git fetch --refetch`), and the step reads "Downloading missing git objects again…". For a big repository this can take some minutes.

When that is not possible (the network is closed, the branch has no remote branch, or git is older than 2.36), the error says why. Then repair the repository yourself:

```sh
git -C <project folder> fetch --refetch origin
git -C <project folder> fsck --connectivity-only
```

The second command lists refs that still point to lost commits. Delete each one with `git update-ref -d <ref>`, fetch again, then click **Create workspace** again. A failed create leaves no branch behind, so the next try starts from the branch you pick in **Branch from**.

## Push or pull request fails

- **Push** uses your own git login. For github.com it also asks `gh auth git-credential`, so `gh auth login` or `GH_TOKEN` is enough.
- **Create PR** needs the `gh` command, logged in. It refuses when the task already has a pull request.

## Where the logs are

| What | Where |
|---|---|
| Desktop app, daemon | `logs/daemon.log` in the user data folder. macOS: `~/Library/Application Support/Natamux`. Windows: `%LOCALAPPDATA%\Natamux` (`%APPDATA%\Natamux` on an older install). Linux: `~/.config/Natamux` |
| A task's history | The **Activity** section in the **Details** view of the task, or `natamux events T-0001` |
