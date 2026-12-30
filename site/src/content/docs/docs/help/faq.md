---
title: FAQ
description: Short answers to common questions about Natamux.
sidebar:
  order: 2
---

## Does Natamux send my code anywhere?

No. Natamux has no account, no server of its own and no telemetry. Your code leaves your machine when something you start makes it happen: the coding agents send prompts and code to their own companies, and git and `gh` talk to GitHub when you push or open a pull request. Natamux also runs your `gh` by itself to read pull request status. For a task with **Check on CI** ticked, each CI round force-pushes a snapshot of the last commit plus changes to tracked files (never untracked files) to `natamux-ci/<branch>` on `origin`. Offline mode turns these off. See [Security and privacy](/docs/help/security-and-privacy/).

## Which agents does it support?

Claude Code, Codex, Gemini CLI, GitHub Copilot CLI, Cursor, OpenCode, Qwen Code, Factory Droid, Amp, Kimi, Goose, Aider, Crush, Cline, Kiro and Muse Code. Natamux starts each one in the task's terminal. The first eight get hooks, so the dashboard shows when they work, ask or finish. The other eight are followed by their terminal. Other terminal agents can report with `natamux ask` and `natamux done`. See [Agents](/docs/agents/other-agents/).

## Does it run on Windows?

Yes, on Windows 10 (version 1809 or later) and Windows 11, x64. Download `Natamux-win-x64.exe`; task terminals run PowerShell. The installer is not signed yet, so SmartScreen asks first: click **More info**, then **Run anyway**. There are also builds for macOS (Apple silicon and Intel) and Linux. See [Install Natamux](/docs/getting-started/install/).

## Which agent reviews the work?

The **Review** stage uses the task's agent unless you choose another one in **Project settings → Stages → Review → Agent**. There is no global setting; each project keeps it in its `.natamux.json`. See [Choose the review agent](/docs/concepts/review-loop/#choose-the-review-agent).

## What does it cost?

Natamux is open source under the MIT license and free. The agents you run have their own prices and plans.

## Do I need to log in to Natamux?

No. You log in to your agents (and `gh`) as you do today. The dashboard uses a local token that the desktop app handles for you.

## Can two agents work on one task?

Yes. A task has one workspace, and its agent runs in Terminal 1. In the default pipeline, **Review** starts a second agent in Terminal 5 that can send the work back. If you add **Test spec** from the catalog, it starts another agent in Terminal 2 while Implement runs. Each of them can be another agent or model. See [The review loop](/docs/concepts/review-loop/).

To compare several approaches to the same job, use **fan out**: it copies a task up to five times, each copy with its own worktree, so you can keep the best try. See [Fan out](/docs/guides/fan-out/).

You can also open more terminals in a task for your own shells.

## How is this different from tmux, or from one agent alone?

tmux gives you panes. Natamux adds what sits around them: a git worktree and branch per task by default, the state of every agent on one dashboard, and a workflow that each task follows. One agent alone does one job at a time, in one checkout, and you are the process. With Natamux the process is a file: stages, approvals, reviews and checks. See [What is Natamux](/docs/).

## Can I share a workflow with my team?

Yes. The workflow is the `stages` list in `.natamux.json` at the root of the repository. Commit it, and everyone who opens the project runs the same stages. You can also move a workflow to another project with **Import…** and **Export** in **Project settings**. See [Build a workflow](/docs/guides/workflows/) and the [configuration reference](/docs/reference/configuration/).

## Does it work with monorepos and any language?

Yes. Natamux does not depend on a language. It works with git, and every check is a shell command you write: the `check` and `command` of a stage, and the condition of a branch path. A `.natamux-setup` script prepares each new worktree, for example with an install, and a `.natamux-cleanup` script stops what is left before the worktree is removed. Each task also gets a block of ten ports in `$PORT`, so dev servers do not collide. See [Workspaces](/docs/concepts/workspaces/) and [Stages](/docs/concepts/stages/).

## Which agent should I use for which stage?

There is no fixed answer. A common split is the agent you trust most for Implement, and a different one for Review, so the review has fresh eyes. Each stage sets its `agent` and `args` in `.natamux.json`. See [Mix agents in one task](/docs/guides/mix-agents/) and the [compatibility table](/docs/agents/).

## What does the note under the recordings mean?

The recordings on the homepage and in these docs show the real Natamux dashboard. The agents in them are stand-in scripts, so their terminal text is short and the runs are fast. The dashboard, the stages, the branches and the send backs are real. A real agent writes much more.

## Where are my tasks stored?

As Markdown files with a small header, in `<data folder>/tasks/T-0001.md`. A SQLite index is a cache that Natamux rebuilds from them.

| Setup | Data folder |
|---|---|
| Desktop app, macOS | `~/Library/Application Support/Natamux/data` |
| Desktop app, Windows | `%LOCALAPPDATA%\Natamux\data` (an older install keeps `%APPDATA%\Natamux\data`, see [Where things are](/docs/guides/desktop-app/#where-things-are)) |
| Desktop app, Linux | `~/.config/Natamux/data` |
| A daemon started in a repository | `.natamux/` in that folder, unless you set `NATAMUX_DATA_DIR` |

Worktrees are in `worktrees/` inside the data folder, unless you set `NATAMUX_WORKTREES_DIR`.

## Does it change my main checkout?

Not by default. Each task works in its own git worktree and branch. If you turn off **Create a worktree** in **Start a task**, that task works in the project folder itself, on the branch checked out there, and its agent changes your files there. Removing its workspace only detaches it; the folder, its changes and its branch stay. See [Workspaces](/docs/concepts/workspaces/#worktree-or-project-folder). Natamux pushes, merges or deletes a branch only when you click the button or run the command. The exception is the CI snapshot push of a task with **Check on CI** ticked.

## What are the `.codex`, `.cursor` and similar folders in my project?

They hold small hook files, through which an agent tells Natamux that it works, waits for you or is done. Natamux writes them when a terminal opens, into the folder of that terminal: the task's worktree, or your project folder when the task runs there. Only [installed agents](/docs/concepts/agents-and-hooks/#which-agents-get-a-hook-file) get one, and Claude Code always does. `.claude` and `.github` can also hold files of your own project.

`.natamux-task` holds the files of the task's stages, such as `spec.md`.

They are not committed or pushed. Natamux lists its files in `.git/info/exclude`, which stays on your computer. Only a forced add (`git add -f`) would commit them. You can delete the folders of agents you do not use, after a check that no file of your own is in them.

## What happens when I quit the app?

Quitting stops the daemon and every agent and terminal. The app asks first. Tasks, worktrees and changes stay, and the agents of running, idle, waiting and in-review tasks start again when you open the app. An agent that was in the middle of a turn waits for your click on **Resume**, see [A turn cut off by a restart](/docs/concepts/agents-and-hooks/#a-turn-cut-off-by-a-restart). The other terminals of a task come back when you open the task, and each agent in them goes on with its last conversation. See [A terminal after a daemon restart](/docs/guides/terminal/#a-terminal-after-a-daemon-restart). Closing the window quits too, after the same question. See [Desktop app](/docs/guides/desktop-app/).

## Does it update itself?

Yes, from version 0.1.2, for the macOS app, the AppImage and the `.deb`. The Windows installer and the `.tar.gz` update themselves from the version after 1.0.35; older copies open the release page, so install the new version by hand once. Timed checks are off by default: tick **Check for Updates Automatically**, or choose **Check for Updates…**. The app then asks GitHub through the system `curl`, downloads a new release and installs it when you restart. Offline mode turns the update check off, also the manual one. Version 0.1.1 and older cannot update, so install 0.1.2 by hand once. See [Updates](/docs/guides/desktop-app/#updates).

## How do I uninstall it?

1. Quit the app.
2. macOS: drag Natamux from Applications to the Trash. Windows: **Settings → Apps → Installed apps → Natamux → Uninstall** (Windows 10: **Apps & features**). Linux: remove the AppImage or tar.gz folder, or remove the `.deb` with your package manager.
3. Optional: delete the user data folder (`~/Library/Application Support/Natamux` on macOS, `%LOCALAPPDATA%\Natamux` on Windows (`%APPDATA%\Natamux` on an older install), `~/.config/Natamux` on Linux). This removes your tasks, the token and the logs.
4. Optional: remove worktrees you no longer need. In each repository, `git worktree list` shows them and `git worktree remove <path>` removes one.
5. Optional: remove the `PATH` line you added for the `natamux` command.
