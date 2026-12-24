---
title: Changelog
description: What changed in each Natamux release.
sidebar:
  order: 4
---

All releases are on [GitHub releases](https://github.com/lenhatthanh20/natamux/releases).

## v1.8.0 (2026-12-24)

- A task's agent can [delegate work to subtasks](/docs/guides/delegation/): `natamux task create --start --stages`, with `--model` for the model of the task's agent.
- The parent's agent gets a line when a subtask is done, fails, is cancelled or waits for you. It steers subtasks with `natamux task tell`, `natamux task cancel` and `natamux task back`.
- A subtask asks its parent with `natamux ask --to parent`. You can answer too, in the app and on the phone.
- `natamux done --summary` records what a stage did. **Create PR** uses it as the pull request text.
- Work that done subtasks merged on GitHub comes into the parent's branch before its next stage.
- `natamux skill` tells every agent how Natamux works.
- A failed task says why when the agent reports a cause, also for Codex. The **Activity** list shows the last line of a Claude Code or Codex turn that ended early.
- **Resume** goes on with a turn that a restart cut. One click plans a resume after a plan limit resets, for Claude Code and Codex.
- The agent you pick on a stopped stage is the one that starts.
- Natamux starts Codex with its update screen off. Update Codex yourself.
- **Changes** can show the whole branch, and files can be marked as viewed.
- Comment on spec and plan in **Docs**, and send the task back with all comments.
- A pull request with failed checks, a conflict or requested changes makes its task need you.
- Phone page: 300 terminal lines, a theme choice, newest tasks first, the pull request with its checks, the changed files, **Stop** for Codex, and unsent text that stays.
- Phone page: an alert when a task has waited for 3 minutes. It is off by default and was not tested on a real phone yet.
- The Mac stays awake while agents work. Turn it off in **Settings → General**.
- `Cmd`+click (`Ctrl`+click on Windows and Linux) opens a file path from the terminal. **Reveal in Finder** is in the right-click menus.
- On macOS, drag the thumbnail of a new screenshot onto a terminal.
- Run your own command when a task needs you.
- A project can have a cleanup script, `.natamux-cleanup`. The remove dialogs name the ignored files that go away.
- Natamux can remove the workspaces of merged tasks after some days. It is off by default.
- `natamux task search` finds old tasks by their text. The `natamux` command finds the running app from any terminal, except in Strict mode.
- Fix: Natamux typed into a working agent, an open dialog or unsent text. Now it waits, or says why it does not type.
- Fix: a stage could look at work with no agent behind it. Now it goes to **Needs input** and says why.
- Fix: shortcuts stopped after a view closed or a task ended. Now the focus moves on, and closing Settings gives it back.
- Fix: the settings shortcut did nothing in the text boxes of Settings. Now it closes Settings there too.
- Fix: the buttons and keys of the Welcome page did nothing with no tasks. Now they open their dialogs.
- Fix: **Add a project** did nothing before the first click after an app start. Now it works at once.
- Fix: a menu opened with the right button did not get the keys. Now it does.
- Fix: the last lines of a terminal could be lost after a restart. Now the whole old screen comes back.
- Fix: **Start agent** typed its command into a script that looks like an agent. Now it ends the script first.
- Fix: a task could leave **Needs input** while a Claude Code permission still waited, when another subagent finished a tool. Now it stays there.
- Fix: the open and the selected task were lost after a restart. Now they come back.
- Fix: a long title cut off the chip in the All tasks table that says what a task waits for. Now the chip stays whole.

## v1.7.3 (2026-12-21)

- Phone terminal: no gaps of page colour between background rows on browsers with a minimum font size or Android text autosizing.
- Windows: an agent started by hand in a terminal is found, so its question and reply box work.

## v1.7.2 (2026-12-20)

- The phone never changes the size of a terminal. It draws the terminal as the computer has it, scaled to the phone width, and scrolls sideways when it is wider. "Fit to phone" is gone.
- The phone terminal draws in Lilex, shows an agent's question and input area like the terminal, uses solid run backgrounds, and has ligatures off.

## v1.7.1 (2026-12-20)

- While the phone shows a terminal, the terminal fits the phone screen. The Mac takes the size back.
- Windows: OpenCode starts through its npm `.cmd` shim when there is one, and prompts with quotes or a trailing backslash reach it whole.

## v1.7.0 (2026-12-19)

- Start a new task from the phone page, with a tab bar and a New task sheet.
- The welcome screen is a checklist card.
- The Title box in the Start a task and Add task dialogs matches the Labels box.

## v1.6.0 (2026-12-19)

- Approve or send back a task that waits at a manual gate from the phone.
- The phone page shows a long agent question in one card and hides the agent's input area.
- Fix: the menu bar menu lines up the stage names and the ⌘ keys.

## v1.5.0 (2026-12-19)

- macOS menu bar item with a native menu.
- Sort the tasks in the sidebar.
- The phone terminal page has a new design.
- Fix: when the app cannot start its daemon, the task list says so and shows a Restart button.

## v1.4.3 (2026-12-18)

- Fix: the phone task list shows only tasks with a workspace, like the desktop sidebar.
- natamux.dev has a guide for the phone page.

## v1.4.2 (2026-12-18)

- Task labels show as a tag with a tag icon and regular-weight text, everywhere a label shows.

## v1.4.1 (2026-12-17)

- Start a task has a Labels field.
- Settings > Phone page: turn the phone page on or off, pair and revoke phones, copy the Tailscale command.
- Fix: Windows task shells find tools installed after the app started (registry PATH).
- Fix: Windows agent prompts with double quotes work in PowerShell 5.1.
- Fix: label entry blocks an invalid label with an error; Esc closes the label list first.
- Fix: Settings > Phone pairing uses a fresh device list; no pairing poll in Strict mode.
- Fix: the daemon gives code index memory back to macOS when the index is turned off.

## v1.4.0 (2026-12-17)

- Tasks can carry coloured labels: add, edit, colour and filter them.
- A phone web page to watch tasks and answer agents, over Tailscale (`natamux mobile`).
- Settings > Editor > Code index switch; the index is off by default.
- Stage branch condition `label`; `NATAMUX_APP_DIR` moves the app data folder.
- Fix: Windows task terminals find agent CLIs again.
- Fix: daemon listener and timers survive one failure; PR status counts all checks; files with a UTF-8 BOM are read.
- Fix: terminal find follows new output; Go to File keeps an early Enter; several speed fixes.

## v1.3.0 (2026-12-15)

- The right-click menu of a task row in the sidebar has **Cancel task**.
- The site moved to natamux.dev, and the site describes Natamux as an agent development environment (ADE). The docs pages were checked against the app.
- Fix: the side-by-side diff no longer shows a red square for a deleted-only change.
- Fix: buttons in a terminal pane header stay visible when the state text is long.

## v1.2.3 (2026-12-13)

- Fix: the app no longer quits on `>>` (revert a change), its **Undo**, **Refresh** or **Commit all** in the Changes tab.

## v1.2.2 (2026-12-13)

- Diff view, side by side: a gutter between the two sides has a `>>` button on every change that reverts it, and `F7` at the last change goes on into the next file.
- The editor marks every other place of the word at the cursor, and **Settings → Editor → Font** has **Font size** and **Line height**.
- Rows in the Files tree, the Changes list and the Docs list are tighter, folders have an icon, and text in popup menus is one size smaller.
- Fix: a terminal that runs Claude Code no longer shows the same output two or three times after its pane is resized.
- Fix: the History tab shows the commit text again in a repository with many branches.
- Fix: a tooltip no longer comes up over the menu or dialog its button opened, and long text no longer runs under other parts in the Flow view, the diff header, the Changes list, the task table and the Agents grid.

## v1.2.1 (2026-12-13)

- Fix: a file that was open before its extension was set in **Settings → Editor → Languages** gets its colours and Go to Definition at once. See [Custom file extensions](/docs/guides/desktop-app/#custom-file-extensions).
- Fix: the code index covers files with a custom extension from the start, not after the first Go to Definition.

## v1.2.0 (2026-12-12)

- **Find in Files** (`Mod+Shift+F`) and **Replace in Files** (`Mod+Shift+H`), and a smarter `Mod+P`. See [Files of the worktree](/docs/guides/dashboard/#files-of-the-worktree) and [Shortcuts](/docs/reference/shortcuts/#find-in-files).
- **Go to Definition** (`F12`, `Mod+click`), usages of a declaration in a popup (**Show Usages**, `Shift+F12`) and **Go to Symbol in Workspace** (`Mod+T`), from a code index Natamux builds in the background. See [Shortcuts](/docs/reference/shortcuts/#editor).
- New **Settings → Editor** page: extra file extensions per language, **Clean on save** and **Show root folder**. Nine new languages: PHP, HTML, Java, C#, Ruby, Scala, Haskell, OCaml and Julia. See [Custom file extensions](/docs/guides/desktop-app/#custom-file-extensions).
- **Rename…** a project from its menu, and the sidebar scrolls to a task you open from a notification. See [Sidebar](/docs/guides/dashboard/#sidebar).
- Right-click menus have a new look. Natamux is much faster with big repositories and many tasks, and allows up to 512 terminals.
- Fix: each task has its own commit and comment box in the Changes tab, **Remove workspace** no longer loses a file written at the last moment, and settings files with a byte order mark are read.

## v1.1.6 (2026-12-09)

- The editor header shows the folders, the name and the code symbol at the cursor, with icon buttons for **Wrap long lines**, **Find** and **Go to symbol**. See [Files of the worktree](/docs/guides/dashboard/#files-of-the-worktree).
- The Docs list and the bar of the shown file look like the Files tab and the editor header, and `Mod+S` saves a doc you edit. See [The Docs tab](/docs/concepts/stages/#the-docs-tab).
- Creating a workspace in a repository that lost git objects ("unable to read tree") downloads the branch again once and tries again, and a failed create leaves no branch behind. See [Troubleshooting](/docs/help/troubleshooting/#creating-a-workspace-says-unable-to-read-tree).

## v1.1.5 (2026-12-09)

- Change the order of projects in the sidebar: drag a project onto another one, or use **Move up** and **Move down** in its menu. See [Sidebar](/docs/guides/dashboard/#sidebar).
- The project Settings page shows changes to `.natamux.json` made on disk, and **Overwrite** keeps the changes on disk to stages you did not edit. See [When the file changes](/docs/guides/project-settings/#when-the-file-changes).
- The **Docs** tab lists every stage file: images show as pictures, HTML files have **Open in browser**, and other text files can be edited. See [The Docs tab](/docs/concepts/stages/#the-docs-tab).
- The **Delete task** button works at once, and the current task card no longer draws a band outside its border. The editor header shows only the folder of the file.
- **New terminal** skips the numbers that stages of the task use, and the next stage's pane shows in about a second after a stage ends.

## v1.1.4 (2026-12-06)

- A shell no longer stays at an old size after its terminal shows its history again.

## v1.1.3 (2026-12-05)

- Editor: **Replace** and **Replace all**, **Match whole word**, open a file by name with `Mod+P`, git change marks, a status bar, a tab menu and new line commands. See [Files of the worktree](/docs/guides/dashboard/#files-of-the-worktree) and [Shortcuts](/docs/reference/shortcuts/#editor).
- Diff view: **Open in editor** (`F4`), clickable **N unchanged lines** rows, word marks for changes of unequal size, and change marks on the scrollbar. See [Read a diff](/docs/guides/changes-and-history/#read-a-diff).
- A terminal that was hidden keeps its full history, and a terminal that comes back on screen no longer resizes the shell.

## v1.1.2 (2026-12-01)

- Faster with large files, long lists and busy terminals: the **Files** tree draws only the rows you see, typing in a large file redoes only the changed lines, diffs of large files update on a background thread, and what you type shows at once next to a flood of output.
- **Progress** on the task rail shows the icon of the task's agent, with the state dot; clearer icons and group lines for the other views. See [In the desktop app](/docs/guides/dashboard/#in-the-desktop-app).

## v1.1.1 (2026-11-26)

- Personal mode trusts a project once, in the dialog or with `natamux repo trust --approve`; later changes and every task folder stay trusted. Strict mode still asks per worktree. See [Repo trust](/docs/help/security-and-privacy/#repo-trust).
- A question asked while an agent's background work runs moves the task to **Needs input**. A turn that background work started marks the task unread. New settings **Notify when a background result arrives** and **Flag background work older than**. See [Waiting for background work](/docs/concepts/agents-and-hooks/#waiting-for-background-work).
- The settings file of the machine takes `"strict": true` and `"updates": false`. See [Settings file of the machine](/docs/help/security-review/#settings-file-of-the-machine).
- A new Windows install keeps its data in `%LOCALAPPDATA%`. The install scripts take `NATAMUX_VERSION`. See [Install a chosen version](/docs/getting-started/install/#install-a-chosen-version).

## v1.1.0 (2026-11-24)

- Strict mode: turn it on in **Settings > Security** for work with strict security rules. Agents start in their ask mode, agent config is approved per worktree, and CI gets only what you allow. See [Security and privacy](/docs/help/security-and-privacy/#strict-mode) and [Strict mode settings](/docs/reference/configuration/#strict-mode-securityjson).
- **Check on CI** sends only the last commit plus changes to tracked files. Untracked files are never sent; the card names them. See [Stages](/docs/concepts/stages/).
- An agent reaches only its own task and its subtasks. In the `ask` permission mode, an agent argument that turns off approvals stops the start.
- When a task's agent config differs from what you approved, **Start agent** shows **Review config**. Projects with an agent config file ask for one new approval.
- Deleting a task removes all its files, logs mask secrets, and data files are readable only by you. New commands: `natamux security`, `natamux support-bundle` and `natamux purge-data`. See [CLI](/docs/reference/cli/).
- A [code signing policy](/docs/help/code-signing/) page. Windows programs show their version in the file properties.

## v1.0.36 (2026-11-22)

- The Windows installer and the Linux `.tar.gz` (in a folder you can write) update themselves: **Restart Now** installs the new version and opens it. See [Desktop app](/docs/guides/desktop-app/#updates).
- On Windows or with the `.tar.gz`, v1.0.35 and older open the release page, so install v1.0.36 by hand once.

## v1.0.35 (2026-11-22)

- Fix: on Windows and Linux, the menu items did nothing after a task or Agents was opened while Settings was open. See [Desktop app](/docs/guides/desktop-app/#menu).
- Fix: on Windows and Linux, the title bar no longer shows All tasks or Agents next to the menus.

## v1.0.33 (2026-11-22)

- Windows and Linux have a menu bar at the left end of the title bar, with the same menus as on macOS. See [Desktop app](/docs/guides/desktop-app/#menu).
- **Generate** no longer needs Claude Code: the task's agent, or else the first installed agent that can answer once, writes the commit message. See [Changes and history](/docs/guides/changes-and-history/).
- Buttons that wait for an answer show a spinner until it comes.
- Fix: Natamux was not listed in Windows **Settings → Apps → Installed apps**. Users of v1.0.31 and older run the install command again. See [Troubleshooting](/docs/help/troubleshooting/#natamux-is-not-in-installed-apps-on-windows).

## v1.0.32 (2026-11-22)

- Natamux has its own icon on Windows (window, taskbar, installer, shortcuts, and an entry in Settings → Apps) and on Linux (window, and the dock matches it to the menu entry).
- Fix: on some 64-bit Windows 11 PCs, the install command said that Natamux needs 64-bit Windows.
- Fix: when Smart App Control blocks the installer, the install command now says so. See [Troubleshooting](/docs/help/troubleshooting/#smart-app-control-blocks-natamux).

## v1.0.31 (2026-11-22)

- Offline mode: `NATAMUX_OFFLINE=1`, or `"offline": true` in `settings.json`, turns off every network call that Natamux makes by itself: no update check, no `gh`, no `git` network command. See [Offline mode](/docs/help/security-review/#offline-mode).
- A new page, [For a security review](/docs/help/security-review/), lists every connection Natamux makes and how the dependencies are controlled.
- Each release has one SBOM file per platform, `Natamux-<platform>.cdx.json`. `SHA256SUMS.txt` lists them, so the release signature covers them.
- Natamux depends on 107 fewer third-party crates. The code of the UI library for the system credential store and for a GitHub token is no longer built into the app.
- Fix: the app did not start on a Windows with no Microsoft Visual C++ runtime ("VCRUNTIME140.dll was not found"). The runtime is now built into the app. See [Troubleshooting](/docs/help/troubleshooting/#windows-says-vcruntime140dll-was-not-found).
- Fix: the pipeline editor said that a release stage "Opens the pull request by itself". The label is now "Opens the pull request when you click", and the approval box of a release stage is on and locked.

## v1.0.30 (2026-11-20)

- The **Progress** icon on the rail also shows the terminals again when **Changes**, **History**, **Docs** or a file covers them. It has a dot in the colour of the task's state. See [Dashboard](/docs/guides/dashboard/).
- A project with **Blur names** on shows its names, titles and labels as blurred letters, and not as soft bars.

## v1.0.29 (2026-11-20)

- **History** shows the git graph over the terminals at full width; the side panel has no History view any more. See [Changes and History](/docs/guides/changes-and-history/).
- A right-click on the text of the editor tab or of a diff opens **Cut**, **Copy**, **Paste** and **Select All**.
- In rendered Markdown, `Mod+C` copies the selected text, and a right-click opens **Copy** and **Select All**.
- The row menu of the **Files** tab and of the **Changes** list has **Copy Path** and **Copy Relative Path**.
- Fix: rolling back files took seconds in a large worktree, even for one file. The Undo snapshot now reads only the picked files. See [Roll back changes](/docs/guides/changes-and-history/#roll-back-changes).
- Fix: in **Changes**, the buttons of the comment box, the commit box and the **Push** row did not line up, and a label was cut in a narrow panel.

## v1.0.28 (2026-11-19)

- Natamux is now under the MIT license, with its own views and new icons in place of the GPL crates of Zed.
- A project with an agent config file, such as `.claude/settings.json` or `.mcp.json`, asks for one new approval after the update. See [Repo trust](/docs/help/security-and-privacy/#repo-trust).
- A subtask stays in the project of its parent, and the agent token cannot send daemon-only events; imported issue text is marked as data; a task has at most 32 terminals.
- The web dashboard is gone; the native app is the only UI.
- The app is faster, uses less memory, and its programs are about 20% smaller.
- Fix: the Comment and **Revert this change** buttons of a diff no longer flicker. See [Revert one change](/docs/guides/changes-and-history/#revert-one-change).
- Fix: input method text and wrapped links in the terminal, CRLF line ends on save, a crash on a comment toggle, lines lost on revert, `^` in find, and colours of files such as `tsconfig.json`.

## v1.0.27 (2026-11-18)

- Natamux starts 16 coding agents, was 5: OpenCode, Qwen Code and Factory Droid with hooks, and Amp, Kimi, Goose, Aider, Crush, Cline, Kiro and Muse Code by their terminal, with the first prompt pasted. See [Agents](/docs/agents/).
- A new task shows **Preparing workspace** as soon as it opens. See [Quick start](/docs/getting-started/quick-start/).
- The **Delete task** button works at once, while the app still reads uncommitted changes; a delete confirmed before that read ends fails on a dirty worktree. See [Sidebar](/docs/guides/dashboard/#sidebar).
- Fix: the **Changes** badge shows **1k+** from 1000 files, and no longer wraps.

## v1.0.26 (2026-11-12)

- **Start a task** and the task **Edit** form have a **Model** field; Natamux starts the task's agent with `--model '<model>'`. See [Models](/docs/reference/http-api/#models).
- A new task's branch is `<project>/<id>-<slug>`, was `natamux/<id>-<slug>`, and `git.branchName` can use `{project}`. Existing branches keep their names. See [Branch name](/docs/concepts/workspaces/#branch-name).
- Context is always the first stage, and the stage after it runs in Terminal 1 with the task's agent; a `.natamux.json` that breaks this is refused with the reason. See [Rules for the pipeline](/docs/reference/configuration/#rules-for-the-pipeline).
- The default **Review** stage keeps every round in `review.md` as a **Revision N**, and only the newest one counts. See [The review agent](/docs/concepts/review-loop/#the-review-agent).

## v1.0.25 (2026-11-11)

- A Markdown file in the editor tab has **Source | Rendered** in its header; **Rendered** shows it formatted, with your unsaved edits. See [Files of the worktree](/docs/guides/dashboard/#files-of-the-worktree).
- The board and the command palette draw only the rows on screen, and the app and the daemon use less memory.
- The daemon shows the task list at start without waiting for your login shell's PATH, and handles hooks from many agents at once faster.
- A terminal keeps about 5,200 lines of history at 80 columns, was about 7,800; the limit is still about 10 MB. See [Find in the terminal](/docs/guides/terminal/#find-in-the-terminal).
- The default **Review** stage prompt reads the reports of earlier stages, not a `test-spec.md` the default workflow never writes. See [The review agent](/docs/concepts/review-loop/#the-review-agent).

## v1.0.24 (2026-11-10)

- Right-click the file editor or the Changes diff and choose **Annotate with Git Blame** to show each line's date and author. An annotated line's menu shows its commit, **Copy Commit Hash**, and **Close Annotations**. See [Changes and History](/docs/guides/changes-and-history/).
- When an agent shows a known sign-in screen just after launch, the task moves to **Needs input** and names the terminal to open. See [Agent sign-in](/docs/help/troubleshooting/#the-agent-asks-me-to-sign-in).
- Fix: an agent could exit with an error just after launch without a clear task failure. An error exit in the first 30 seconds, before the agent reports anything, now fails the task and shows its last line and terminal.
- Fix: Cursor and Copilot stages could keep showing needs input after a permission was answered. Tool completion now clears a permission or bell wait, including after a restart. Explicit questions still wait for an answer.
- Fix: bundled SQLite could expose memory when a database and its WAL file had different page sizes. Update SQLite to 3.54.1.
- The new **Use cases** guide has practical workflows for simple projects, solo work, teams and larger organizations, with links from the homepage. See [Use cases](/docs/guides/use-cases/).

## v1.0.23 (2026-11-08)

- In the Changes diff, a revert arrow puts the last commit's lines of a change back into the file, with Undo.
- The editor and the diff get a find bar, Go to line, Go to symbol, whitespace toggles and more editor keys; **Clean on save** is in Settings → General → Editor.
- The stage sheet puts the prompt first, with settings in folding groups and arrows to the stage before or after.
- The homepage offers a one-line install command; all files are on the new Download page.
- Fix: undo in the editor tab no longer brings back old text after the file was read again from disk.

## v1.0.22 (2026-11-07)

- After a restart, a terminal shows its old screen at once while its shell or agent starts.
- With **Create a worktree** off, a task works in the project folder itself; removing it keeps the folder, its changes and its branch.
- A stage that opens a terminal again under the same name shows the new shell, not "The terminal ended."

## v1.0.21 (2026-11-07)

- **Settings** opens as a popup over the dashboard; the dashboard and its terminals stay as they were under it.
- **Start a task** is a compact sheet that fits a 1024 x 768 window without scrolling.
- **Delete task** opens its confirm at once and shows the uncommitted files when it has read them.

## v1.0.20 (2026-11-06)

- After an update, the desktop app shows the notes of the new version once in a **What's new** dialog.
- A turn that ends on a question, also one followed by a list of options, keeps the task in **Needs input** until you answer. See [Agents and hooks](/docs/concepts/agents-and-hooks/).
- A turn that ends with a report notifies **Finished its turn**; the task is **Idle** and the Dock counts it until you open the task. See [Notifications in the desktop app](/docs/guides/dashboard/#notifications-in-the-desktop-app).
- `natamux ask` keeps the task waiting for your answer, also when the agent goes on with other tools or the ask first needed a permission.
- A maximized task opens on the terminal you looked at last.
- **Idle** shows as a speech bubble.
- Fix: a task went **Idle** right after the agent ran `natamux ask`. It now waits for your answer.
- Fix: a permission you denied left the task in **Needs input** after the turn ended. It now goes **Idle**.
- Fix: the cursor filled almost the whole height of a text box. Text boxes now use a shorter line.

## v1.0.19 (2026-11-06)

- A new project gets a short default pipeline: Context → Spec → Implement → Review → Release. See [The default pipeline](/docs/concepts/stages/#the-default-pipeline).
- A path of an If branch can hold side-by-side stages. See [Paths with a condition](/docs/concepts/stages/#paths-with-a-condition).
- **Start a task** has a new card layout and a **Create a worktree** switch. Turn it off to make the task without a worktree.
- **Settings** and **Project settings** have a new layout with inset cards; agents, stages and branches open in their own sheet. Custom stage marks are brighter, the **JSON** tab has a Copy button, and file icons show in their own colours.
- Quitting the desktop app asks first. See [Quit and close](/docs/guides/desktop-app/#quit-and-close).
- Maximize is a mode of the task: one terminal at a time, full size, until Restore.
- Files and folders dropped onto a terminal type their paths.
- A terminal header names its stage, and a notification names the waiting terminal. **Notify me** is on for a new install, and **Always notify** also notifies while the window is in front. An agent that ends its turn without a question shows **Idle**.
- Stage args and prompts can use `{id}`.
- **Delete task** removes the task at once and deletes it in the background.
- Fix: Settings scrollbars, the Project settings flowchart, the **JSON** tab scrollbar and the Start a task **Title** box.

## v1.0.18 (2026-11-03)

- The homepage and documentation share navigation, theme controls and a footer. The documentation overview follows the Signal flow layout with numbered guides. Its compact sidebar groups related pages, and a page contents menu replaces the vertical rail.
- The homepage and documentation use a new layout with clearer task, workflow and getting-started sections.
- Fix: opening a task card in the desktop sidebar slightly changed its title size and header position. The title, state icon and age now stay steady.

## v1.0.17 (2026-11-03)

- Fix: the desktop app's bottom status bar was thinner than its title bar. Both bars now have the same height.
- The desktop **Progress** flow uses smaller stage names, slightly larger node icons, and a lowercase `side by side` label.

## v1.0.16 (2026-11-02)

- **Start a task** can use **Task flow → One agent**. The task has Context and Agent only, and the agent opens without a prompt. See [One agent for a task](/docs/concepts/stages/#one-agent-for-a-task).
- Task titles now use regular weight across the desktop app and web dashboard, including tasks that need attention.

## v1.0.15 (2026-11-02)

- Fix: the first Context node in **Progress** sat close to the summary strip. It now has more space above it.
- Fix: a stage in an **If** branch opened its details below the whole branch. Its details now open directly below the stage node.
- Fix: the line through a skipped Progress node's name ran past the words. It now covers only the words.
- Fix: hovering a Progress node showed a tooltip that covered the stages around it. A node has no tooltip now; click it to see its state, time, cost and agent.
- Fix: a Progress node's name sat too far from its tile. It now sits closer to the tile.
- Fix: a stage run by Codex in the auto mode could not report done, because the Codex sandbox blocked the network. Codex can now reach the daemon from its sandbox.

## v1.0.14 (2026-11-01)

- In the desktop app, the docked details panel starts at 280 px, so the panel plus the rail of view icons matches the sidebar. A width you already set stays. See [In the desktop app](/docs/guides/dashboard/#in-the-desktop-app).
- Fix: the name under a Progress node stayed one long line. It now wraps under the tile.

## v1.0.13 (2026-10-31)

- Add a custom agent in **Settings → Agents**: a built-in agent with your own command, or any other agent CLI. It shows in every agent picker. See [Custom agents](/docs/guides/desktop-app/#custom-agents).
- The desktop app sidebar shows each task as a card with its state, agents, stage, branch and diff, and the question of a task that waits for you. Click to open or fold a card; right click opens the menu.
- The **Progress** view shows the stages as a node flow, with an **If** box per branch. The "..." menu on stage nodes is gone; its actions stay on the node. See [Progress](/docs/concepts/stages/#progress).
- The terminal right-click menu no longer shows New Terminal, New Center Terminal and Close Terminal Tab, which did nothing.

## v1.0.12 (2026-10-31)

- Install or update the desktop app with one command: `curl -fsSL https://natamux.github.io/install.sh | sh` on macOS, Debian and Ubuntu, or `irm https://natamux.github.io/install.ps1 | iex` on Windows. The script checks the checksum, and the signature when minisign is installed. See [Install with one command](/docs/getting-started/install/#install-with-one-command).
- The homepage download button goes to the install command instead of downloading a file.
- The macOS app is signed with a Natamux certificate, so Full Disk Access stays after an update. The first update to v1.0.12 needs the grant once more. See [Full Disk Access on macOS](/docs/guides/desktop-app/#full-disk-access-on-macos).
- Programs in a Natamux terminal get a macOS prompt for privacy permissions instead of being denied.

## v1.0.11 (2026-10-30)

- In the desktop app, the sidebar hides the task id by default, so the title gets the whole row. **Settings > Appearance > Task ids in the sidebar** shows it again. See [Task ids in the sidebar](/docs/guides/desktop-app/#task-ids-in-the-sidebar).
- In the desktop app, the docked details panel has its own width again, from 280 to 560 px, 320 by default. Dragging its edge resizes only the panel. See [In the desktop app](/docs/guides/dashboard/#in-the-desktop-app).

## v1.0.10 (2026-10-30)

- Name the branch of a task: the **Branch** field in **Start a task**, the project pattern `git.branchName` with `{id}` and `{slug}`, `--branch` in the CLI and `branch` in the API. See [Branch name](/docs/concepts/workspaces/#branch-name).
- Natamux follows the branch the task really uses. When an agent switches the worktree to another branch, the pull request lookup, the CI check, push and the branch delete use it.
- In the desktop app, each row of the sidebar shows the task id before the title.
- In the desktop app, the sidebar and the docked details share one width, so dragging either edge resizes both. See [In the desktop app](/docs/guides/dashboard/#in-the-desktop-app).
- Fix: in the desktop app, the line between the terminals and the docked details panel was 2 px wide. Now it is 1 px.

## v1.0.9 (2026-10-30)

- In the desktop app, text boxes take the keys of a text field in a web page, such as moving by word, and `Page Up` and `Page Down` in boxes of many lines. Long lines wrap, also in **Notes** of **Start a task**. See [Text boxes](/docs/reference/shortcuts/#text-boxes).
- In the desktop app, the rows of **History** fit the side panel, and **Show in main** shows the graph over the terminals at full width with author, hash and age. See [History tab](/docs/guides/changes-and-history/#history-tab).
- Fix: in the desktop app, the side-by-side diff could not scroll to the end of a file when one side had many changed lines at the end. Now it does.
- Fix: in the desktop app details panel, the **Create issue** button stretched over the whole row. Now it is compact.

## v1.0.8 (2026-10-29)

- Fix: in the v1.0.7 desktop app, **Start** in **Start a task** closed the app at once when the project's commands needed no approval. Now the task starts.

## v1.0.7 (2026-10-29)

- A project's commands (a stage `check` or `command`, a path `when.command`, stage `args` and the setup script) run only after you approve them, and again after each change. The desktop app asks after you add a project and in **Start a task**, and the project settings show **Review commands** until you approve; without the app, use `natamux repo trust`. Projects added before were approved at the first start. See [Approve the project's commands](/docs/guides/project-settings/#approve-the-projects-commands).
- Each task's terminals get their own `NATAMUX_TOKEN`, which works only for that task. Agent commands such as `natamux done` work as before; a gate command such as `stage approve` typed in a task terminal is refused. The daemon also checks the `Host` and `Origin` of requests, and terminal links open only `http`, `https` and `mailto`. See [Security and privacy](/docs/help/security-and-privacy/).
- In the desktop app, each file you open gets its own tab above the editor. Tabs wrap, a dot marks an edit that is not saved, and `Mod+W` closes the shown file. See [Files of the worktree](/docs/guides/dashboard/#files-of-the-worktree).
- In the desktop app, the Projects dialog has **Browse…** buttons next to **Folder** and **Worktree folder**. See [Add a project](/docs/getting-started/quick-start/#add-a-project).
- On macOS, the Dock icon shows how many tasks need you once **Notify me** is on and notifications are allowed. See [Notifications and the Dock](/docs/guides/desktop-app/#notifications-and-the-dock).
- The desktop app starts, switches tasks and opens diffs faster. The Done and Cancelled columns show their 50 newest cards with **Show 50 more**, and a terminal that fell far behind comes back with its last 1,000 lines of history.
- Token usage counts the turn that runs `natamux done` or sends a stage back for that stage, and no longer loses the last model call of a turn or the usage of a terminal that ends.

## v1.0.6 (2026-10-28)

- The desktop app shows what the updater does in the status bar (**Downloading 1.0.6 · 42 MB**, **Restart to update**, **Update failed**) and in a new **Version** row under **Settings → General → Updates**. A timed check never opens a dialog: a ready update shows one message with **Restart Now** and **What's New**, and a failed timed check shows nothing. See [Updates](/docs/guides/desktop-app/#updates).
- In the desktop app, **Remove finished workspaces** and **Delete all done tasks** / **Delete all cancelled tasks** no longer skip a workspace with files that are not committed. The confirm names it and reads **Remove anyway** or **Delete anyway**: those files are lost. See [Sidebar](/docs/guides/dashboard/#sidebar).
- In the desktop app, with no task the main area shows **Welcome to Natamux** with three steps: choose a project, sign in to your agents, set up your workflow. See [Add a project](/docs/getting-started/quick-start/#add-a-project).
- In the desktop app, the **Agent** and **Kind** selects and the number fields on the **Stages** tab of a project's settings sit on the row of their label, so the page is shorter.

## v1.0.5 (2026-10-28)

- In the desktop app, a task whose worktree has files that are not committed can now be cleaned up. **Remove workspace** and **Delete task** list those files first and offer **Remove anyway** or **Delete anyway**, which discard them. The finished banner no longer disables **Remove workspace** for them. The web dashboard, the CLI and **Remove finished workspaces** still refuse. For scripts, add `force=true` to `DELETE /tasks/:id` or `DELETE /tasks/:id/workspace`. See [When a task is finished](/docs/guides/dashboard/#when-a-task-is-finished).
- Fix: in the v1.0.4 desktop app for Apple silicon on macOS 26, the green traffic light touched the first letter of the title bar. Now there is a gap.
- Fix: in the desktop app sidebar, the hover of the "N finished" row stopped before its **Remove finished workspaces** button. Now it covers the whole row.

## v1.0.4 (2026-10-27)

- In the **Changes** tab, comment on a line of a task's diff, or on a whole file, in the desktop app and the web dashboard. Comments are saved as drafts and stay on their code when the agent edits the file. **Send N comments** (`Mod+Alt+Enter`) sends every open comment to the agent in one prompt. Click **Resolve** when a comment is fixed. See [Comment for the agent](/docs/guides/changes-and-history/#comment-for-the-agent).
- An agent that ended its turn and waited 30 minutes, with no window that shows its terminal, pauses: Natamux ends its terminal and keeps its conversation. Show it again and the agent starts again on the same conversation. Change the minutes, or turn it off with `0`, with **Pause idle agents after (min)** on the **Stages** tab of a project's settings, or `agents.pauseIdleAfterMinutes` in `.natamux.json`. See [An idle agent pauses](/docs/guides/terminal/#an-idle-agent-pauses).
- In the desktop app, the status bar shows the agent nearest its plan limit, such as **Claude 84% · 5h**, and its menu lists each agent's windows. A toast says when a window passes 80%, and **Start a task** shows the share next to each agent. Only Claude Code and Codex tell their limits. See [Plan limits](/docs/guides/dashboard/#plan-limits).
- The desktop app has nine more theme families: Ayu, Catppuccin, Dracula, GitHub, Gruvbox, Nord, Rosé Pine, Solarized and Tokyo Night. Pick them under **Light theme** and **Dark theme** in **Settings → Appearance**. See [Settings](/docs/guides/dashboard/#settings).
- Deleting a task now also deletes its branch, also when the branch has commits that are not merged. A task whose worktree has changes that are not committed is still not deleted. For a task that used **Check on CI**, its `natamux-ci/` branch on GitHub goes too; before, only a done or cancelled task lost it. Only the branch of the pull request stays on GitHub, with the pull request.
- Fix: since v1.0.0 the desktop app showed no macOS notifications, played no sound and showed no count on the Dock icon. Now they work again, and a click on a notification opens the task. See [Notifications and the Dock](/docs/guides/desktop-app/#notifications-and-the-dock).
- Fix: in a narrow desktop app window, a click on a task in the sidebar drawer only closed the drawer. Now it opens the task.

## v1.0.3 (2026-10-26)

- An agent may now send a task back from one stage any number of times; before, it stopped after 2. To set a limit, type a number in **Agent send backs** on the **Stages** tab of a project's settings, or set `agents.maxSendBacks` in `.natamux.json`. Past the limit the task waits for you, as before. The limit counts CI failures too. See [Limit the send backs](/docs/guides/project-settings/#limit-the-send-backs).
- In the desktop app, a project with **Blur names** on shows its names, titles and labels as soft blurred bars, as the web dashboard blurs them, and not as dots. Tooltips still show dots.
- Fix: with a send-back limit, after a person sent a task back or approved it, the next agent send back from that stage could be refused at once. Now the limit counts only the agent send backs since the last action of a person on that stage.

## v1.0.2 (2026-10-26)

- In **Start a task** in the desktop app, **Branch from** has a folded **Remote branches** group with the branches of `origin` that have no local branch, also ones you never fetched. Pick `origin/<branch>` to start the task from it: Natamux fetches only that branch and makes no local branch for it. See [Base branch](/docs/concepts/workspaces/#base-branch).
- In the desktop app, the header of a project's Settings page reads "Projects / <name>". **Stages**, **Issues** and **JSON** are tabs under the header that stay on screen while the page scrolls, and the path of `.natamux.json` is in the bottom bar.
- Fix: in the **Progress** view, a long line under **Show evidence** ran past the right edge of the stage card. Now it wraps inside the card.
- Fix: when a stage that ends its terminal ran again in the same terminal within 20 minutes, the terminal could show "The terminal ended." while the new agent was working. Now it shows the new terminal.
- Fix: with git-lfs installed by Homebrew, making a task's worktree could fail with `git-lfs: command not found`. Natamux's own `git` and `gh` commands now use the `PATH` of your login shell.

## v1.0.1 (2026-10-26)

- In the desktop app, an open task has no tabs. Its terminals fill the main area. **Progress**, **Changes**, **History**, **Docs**, **Files** and **Details** are icons on a rail at the right edge of the window, and the rail stays when the details panel is closed. Click the picked view again to close the panel. See [In the desktop app](/docs/guides/dashboard/#in-the-desktop-app).
- In the desktop app, **Changes** lists the files and the commit box in the panel and shows the picked file's diff over the terminals. **Docs** lists the stage files in the panel and shows the picked one over the terminals. A file from **Files** opens over the terminals too. **Terminals**, or `Esc`, shows the terminals again, and `Mod+W` closes the open file.
- In the desktop app, to add a terminal, click the split button in a terminal's header. On a finished task, **Back to wrap-up** in a terminal's header goes back to the wrap-up.
- In **Start a task** in the desktop app, the selects (**Context from**, **Skill**, **Project**, **Branch from** and **Agent**) sit on the row of their label and are as wide as their text. A long name is cut short.
- In the desktop app, `Enter` starts a new line in **Notes**, in the notes of the edit form, in the send-back reason, in the commit message and in the **Ask agent** comment.
- Fix: in the sidebar, the buttons of a project's header followed its task count, and the rows under a task were not indented. Now the buttons sit on the right and the rows are indented again.
- Fix: after a task was finished, **Reopen agent** could show the ended Terminal 1. Now it shows the new terminal of the agent.

## v1.0.0 (2026-10-26)

- Natamux is now a native app: the desktop app, the daemon and the `natamux` and `nmx` commands are Rust programs. The app draws its own window; the daemon still serves the dashboard to your browser. See [Desktop app](/docs/guides/desktop-app/).
- The app uses the same data folder as the version before, so it opens with your tasks, worktrees, settings and daemon token.
- The daemon starts on port 4317, or on another free port when 4317 is taken. The `natamux` command in a task terminal finds it.
- The app checks the signature of a release with the same release key as before, and installs nothing that fails the check. See [Updates](/docs/guides/desktop-app/#updates).
- The Docs tab uses the app's text sizes for markdown and for its file list.
- The Docker image `natamux-daemon` runs the Rust daemon. See [Self-host with Docker](/docs/guides/self-host-docker/).
- On Debian and Ubuntu the package is still `natamux`, so `apt install` replaces the old version. The app is `/opt/Natamux/natamux-app`; the `natamux-desktop` command is gone. If the AppImage does not start, start it with `--appimage-extract-and-run`. See [The AppImage does not start](/docs/help/troubleshooting/#the-appimage-does-not-start).
- Each task shows how many tokens its agents used and an estimated cost in USD: a **Usage** section in the task's **Details** tab, a line such as `$0.42 est. · 610K tokens` under each stage card, and a **Cost** column in the task table. The cost is an estimate at API list prices. Cursor does not report usage. See [Usage](/docs/guides/dashboard/#usage).
- Output in one terminal draws only that terminal. The sidebar, the task list, the details panel and the other panes draw again only when their own data changes.
- A window without focus stops the age clock of the sidebar and the 60-second checks of the open task. When the window has focus again, it reads once what it skipped. Changes the daemon sends are still read in the background.
- The open task reads its git state, its events, its stage files and its settings at most once a second. Many changes in a row make one read, and the screen draws again only when the result differs.
- The sidebar lays out only the rows on screen. The time labels of the sidebar, the task list and the details panel draw again only when one of them changes.
- In the daemon, a shell that prints a lot no longer holds up the other shells.
- Fix: a click on the sidebar or details toggle in the status bar could do nothing. Now every click shows or hides the panel.
- Fix: while Claude Code worked in Terminal 1, the sidebar row and the pane header showed a plain `zsh` terminal until the agent's turn ended. Now they show the agent while it prints.
- Fix: when the agent of a stage with **End the agent and close its terminal** ended the stage itself (`natamux done` or `natamux stage back`), its terminal closed before the agent saw the answer. Now the terminal closes when the agent ends its turn, at most 60 seconds later. See [End a stage's terminal](/docs/concepts/stages/#end-a-stages-terminal).
- Fix: in the dashboard, a terminal you ended with `exit` could leave the screen at once. Now it keeps its last screen and **Open a new terminal**.

## v0.1.43 (2026-10-21)

- The stage settings in **Project settings → Stages** have a **Run in a terminal of its own** checkbox (`ownShell`). Checked, the stage runs in Terminal 5 with a new session. Unchecked, it runs in Terminal 1 with the task's agent. Unchecking also clears the stage's **Agent** and **Arguments** when it can no longer have them. See [The Stages tab](/docs/guides/project-settings/#the-stages-tab) and [Stages in their own terminal](/docs/concepts/stages/#stages-in-their-own-terminal).
- Fix: a stage that started in Terminal 5 kept it after `ownShell` was turned off. Now an `ownShell` change moves the stage to the terminal the settings give at its next start. A lane of a group keeps its terminal. See [Choose a model](/docs/concepts/stages/#choose-a-model).

## v0.1.42 (2026-10-21)

- A new task answers at once. Natamux makes the worktree and starts the first agent in the background, and the task shows **Preparing workspace** with the current step. A toast says when the workspace is ready or failed. A failure keeps the task, so **Create workspace** can try again. See [Start a task](/docs/getting-started/quick-start/#start-a-task).
- The status bar shows background jobs, with a menu of each job, its task and how long it has run. `GET /jobs` and `jobs.changed` give the same list. See [Background jobs](/docs/guides/dashboard/#background-jobs).
- When Spec or Plan runs in its own terminal, an empty Terminal 1 names the terminal that works now, such as **Terminal 5 is working**. See [Terminals and agents](/docs/concepts/stages/#terminals-and-agents).
- Fix: a settings change could move a running stage to another terminal, so `natamux done`, turn ends and send backs reached the wrong stage. Now a stage keeps the terminal it started in until it starts again. See [Choose a model](/docs/concepts/stages/#choose-a-model).

## v0.1.41 (2026-10-20)

- In **Project settings → Stages**, a stage that starts its own agent shows that agent's icon and its model (or the agent's name) under its name in the flow chart. See [The Stages tab](/docs/guides/project-settings/#the-stages-tab).

## v0.1.40 (2026-10-20)

- **Reopen agent** in the wrap-up of a done or cancelled task starts the agent of Terminal 1 again on its last conversation. The task keeps its state. See [When a task is finished](/docs/guides/dashboard/#when-a-task-is-finished).
- The Done and Cancelled columns of the board have a trash button that deletes every task in the column. Natamux asks first and skips a task with changes that are not committed. See [Task views](/docs/guides/dashboard/#task-views).
- The Overview card of the Progress view is one row of short figures, with the full meaning in a tooltip.
- On macOS 26, the desktop app's menu items have icons, so their titles line up with the system items. See [Menu](/docs/guides/desktop-app/#menu).
- Fix: Copilot CLI printed a warning at start and skipped Claude Code's hook file in the worktree. Now Copilot shows no warning and reports each event once. See [Copilot](/docs/agents/copilot/#how-hooks-are-added).

## v0.1.39 (2026-10-20)

- **Rollback…** in the Changes tab puts files that are not committed back as they are in the last commit. It is also on a file or folder row, and `Mod+Alt+Z` rolls back the file in the diff. The toast has **Undo**. See [Roll back changes](/docs/guides/changes-and-history/#roll-back-changes).
- The panes of a task are called terminals: **Terminal 1**, **New terminal**, and the sidebar tag T1. See [Terminals](/docs/guides/terminal/#terminals).
- Fix: when the file list of the Changes tab was narrow, **Commit all** covered the diff. Now it moves to its own line.

## v0.1.38 (2026-10-19)

- A subtask is part of its parent's work: it starts from the parent's branch, its pull request goes into that branch, and the parent's next stage waits for its open subtasks, then pulls their work. See [Subtasks](/docs/concepts/tasks/#subtasks).
- Add a subtask with **Add subtask…** in the row menu, or with `natamux task create <title> --parent <id>`. See [task](/docs/reference/cli/#task).
- A new **Settings** dialog gathers the app-wide settings. Open it with **Settings…** in the Account menu or the desktop app menu, or `Mod+,`. See [Settings](/docs/guides/dashboard/#settings).
- The desktop app shows a spinner while it opens, instead of a blank window.

## v0.1.37 (2026-10-19)

- Click a notification to open its task. The desktop app icon shows how many tasks need you, and **File → Keep Computer Awake While Agents Run** keeps the computer awake while an agent runs. See [Notifications](/docs/guides/dashboard/#notifications) and [Menu](/docs/guides/desktop-app/#menu).
- In the command palette, `Tab` cycles the scope through **Needs you** and each project. See [Command palette](/docs/guides/dashboard/#command-palette).
- After a restart, opening a task brings back every agent of the task, also one that crashed or that you started by hand. An agent you quit stays quit. See [A shell after a daemon restart](/docs/guides/terminal/#a-terminal-after-a-daemon-restart).
- A terminal hidden for 20 minutes is closed in the dashboard to save memory. Its shell keeps running.
- Fix: an agent's `git add` or `git commit` could fail on `index.lock` while the dashboard was open. The dashboard now reads git status without the lock.
- Fix: typed Vietnamese was garbled when the daemon had no locale. Task shells now get `LANG=C.UTF-8`. See [Task terminals](/docs/reference/environment-variables/#task-terminals).
- Fix: menus in dialogs, double clicks in the task table, **Start agent** on finished tasks, subtask projects, fan out try numbers, **Save as template** with a long title, the **Find** count and the dashboard fonts.

## v0.1.36 (2026-10-18)

- The desktop app no longer shows **Sign out**, because it signs in by itself. In a browser, Sign out says it removes the daemon token from this browser. See [Account menu](/docs/guides/dashboard/#account-menu).

## v0.1.35 (2026-10-18)

- Select lines in a diff and click **Ask agent** or press `Mod+Shift+A`: the agent gets the file, the line range and the code with your comment. See [Ask about selected lines](/docs/guides/changes-and-history/#ask-about-selected-lines).
- The new **Files** view of the details panel lists the files of the task's worktree. Drag one onto a terminal to paste its path, or open it in an editor tab to change and save it. See [Files of the worktree](/docs/guides/dashboard/#files-of-the-worktree).

## v0.1.34 (2026-10-17)

- The notice of a task that needs input, failed or waits for review, with its actions, is now in the current stage card of **Progress**, not in the workspace header. Click the state in the header to open the details at that stage. See [Control a stage by hand](/docs/concepts/stages/#control-a-stage-by-hand).
- **Account → Report an issue** opens a new GitHub issue in your browser. See [Account menu](/docs/guides/dashboard/#account-menu).

## v0.1.33 (2026-10-17)

- `natamux done` from a stage that does not run now is refused, so a Review agent that sent a task back no longer passes Implement. A send back also closes the shell of a stage with **End the agent and close its shell when the stage is done**. See [What `natamux done` does](/docs/concepts/stages/#what-natamux-done-does).
- Wait states survive a daemon restart, two done reports run the checks once, and removing a workspace keeps the latest stage files.
- Copilot asks for input only when it shows a prompt. A Cursor or Copilot hook file with a hook of your own is kept. See [Agents and hooks](/docs/concepts/agents-and-hooks/).
- The task notice is in the workspace header, so the shells no longer blink when the task changes state. A hidden cursor stays hidden when a terminal opens again, and quitting waits for every shell to end.
- A hand edit of a task file is no longer lost to a change right after it, and PR and issue links take only `http` and `https` URLs.
- Time limits on `gh` and update requests, one pull request lookup per project, and a stricter token check.
- A new homepage and a regrouped guide.

## v0.1.32 (2026-10-16)

- **Progress** folds each path a task did not take into one row marked **Not taken**. Click it to see its stages. The branch says which path it took and why. See [Paths with a condition](/docs/concepts/stages/#paths-with-a-condition).
- The **Progress** overview shows the times sent back only when there are any, and the current stage scrolls to the middle.
- New guide pages: [Build a workflow](/docs/guides/workflows/) and [Mix agents in one task](/docs/guides/mix-agents/).

## v0.1.31 (2026-10-16)

- A stage in Shell 1 no longer closes it with **End the agent and close its shell when the stage is done**. Shell 1 keeps the task's agent and its session; the stage settings say so. See [End a stage's shell](/docs/concepts/stages/#end-a-stages-terminal).
- The button that opens a new pull request says **Create PR** at every width. See [Push and open a pull request](/docs/guides/changes-and-history/#push-and-open-a-pull-request).
- A task title may have up to 400 characters. See [Task fields](/docs/concepts/tasks/#task-fields).
- Fix: a refused field gave only "The daemon answered with status 400." The message now names the field and the reason.
- Fix: a shell that a stage closed while another task was shown came back as an empty plain shell. It now stays closed.
- Fix: a new shell, a closed shell, or a banner or panel that changed a terminal's size showed the shell redrawing. The pane is now hidden while its size changes, and fades in after the shell has redrawn.

## v0.1.30 (2026-10-16)

- The line at the end of every stage prompt now reads "When you are done, run `natamux done`, unless the steps above say not to." A prompt of your own can say when the agent must not run it, for example after it sends the task back. See [Configuration](/docs/reference/configuration/).

## v0.1.29 (2026-10-16)

- A pipeline can split into 2 to 4 paths by a condition: a file has some text, or a command succeeds. The task runs only the stages of the path it takes. See [Paths with a condition](/docs/concepts/stages/#paths-with-a-condition).
- **Blur names** on a sidebar project blurs its names, and the names of its tasks, while you share your screen. See [Sidebar](/docs/guides/dashboard/#sidebar).
- Timed update checks are off by default. Tick **Check for Updates Automatically** to check every 6 hours. See [Updates](/docs/guides/desktop-app/#updates).

## v0.1.28 (2026-10-15)

- A task's shells come back after a restart, with the same names. An agent goes on with its last conversation. See [A shell after a daemon restart](/docs/guides/terminal/#a-terminal-after-a-daemon-restart).
- Fix: a shell that a stage closed came back as a new plain shell. Its pane now leaves the **Terminal** tab.
- Fix: after an API error, a Claude Code stage stayed failed when you typed to the agent or clicked **Start agent**. Now the stage runs again. See [Events and states](/docs/agents/claude-code/#events-and-states).

## v0.1.27 (2026-10-15)

- Fix: when an agent ended its turn and still ran, **Resume** left it at its prompt. Resume now asks it to go on with the stage. See [Type to the agent](/docs/guides/terminal/#type-to-the-agent).

## v0.1.26 (2026-10-15)

- A context, agent or testing stage can end its agent and close its shell when it is done (`"endShell": true`). A next stage in that shell starts a new agent session. See [End a stage's shell](/docs/concepts/stages/#end-a-stages-terminal).
- Fix: a testing stage whose command was running when the daemon stopped stayed running. The daemon now runs the command again when it starts.
- Codex and Gemini run inline, so their output goes into the terminal history. See [Codex](/docs/agents/codex/#what-natamux-runs) and [Gemini CLI](/docs/agents/gemini/#what-natamux-runs).
- The waiting state is now called **Needs input**, so its chip fits the Table view. See [Status icons](/docs/guides/status-icons/).

## v0.1.25 (2026-10-15)

- Task shells get an agent token. An agent cannot approve, skip or pass a stage, or change project settings, and what it does is recorded as the agent's. See [Agents run with your rights](/docs/help/security-and-privacy/#agents-run-with-your-rights).
- Fix: on Windows, control bytes in a prompt, such as from an imported issue, could run a command in PowerShell. Natamux removes them from every prompt.
- The **Stages** tab shows every check command, and an import lists the commands in the file before it applies them. See [Import and export](/docs/guides/project-settings/#import-and-export).
- A finished task says what is left, shows a wrap-up on the **Terminal** tab, and removes its workspace in one dialog. See [When a task is finished](/docs/guides/dashboard/#when-a-task-is-finished).
- Switching tasks no longer makes the terminals jump, and **Check for Updates…** shows a popup while it works. See [Updates](/docs/guides/desktop-app/#updates).

## v0.1.24 (2026-10-14)

- The desktop app installs an update only when `SHA256SUMS.txt` of the release is signed with the Natamux release key. A missing or wrong signature stops the update. v0.1.23 and earlier do not check it. See [Updates](/docs/help/security-and-privacy/#updates).
- Every task state has a status icon of its own, everywhere. A running task blinks once every 2 seconds instead of spinning. See [Status icons](/docs/guides/status-icons/).
- Fix: Copilot CLI 1.0.97 refused to start, because Natamux added `--no-alt-screen`, which it no longer has. See [What Natamux runs](/docs/agents/copilot/#what-natamux-runs).

## v0.1.23 (2026-10-14)

- When you add a project, **Worktree folder** sets where the worktrees of its tasks go. See [Repositories](/docs/guides/dashboard/#repositories).
- A stage with its own agent or arguments now runs in a shell of its own, from Shell 6. Natamux never closes an agent while the task runs, so Shell 1 keeps the task's agent and its session. See [Choose a model](/docs/concepts/stages/#choose-a-model).
- Natamux starts Copilot CLI with `--no-alt-screen`, so its output goes into the terminal history and the light line at the right edge is gone. See [What Natamux runs](/docs/agents/copilot/#what-natamux-runs).

## v0.1.22 (2026-10-14)

- In the desktop app, **Browse…** in the Projects panel picks the project folder in a folder dialog. See [Repositories](/docs/guides/dashboard/#repositories).
- An agent or testing stage of your own can pick its **Agent** and **Arguments**, in Shell 1 too. There it closes another agent while it works, and the next stage in Shell 1 gets the task's agent back with a new session. See [Choose a model](/docs/concepts/stages/#choose-a-model).

## v0.1.21 (2026-10-14)

- Each project in the sidebar is a card in its own color, from the project id. A gear next to **+** opens its **Settings**. See [Sidebar](/docs/guides/dashboard/#sidebar).
- **Project settings** can export the settings as `<project>.natamux.json` and import a `.json` file. Import does not save until you click **Save**. See [Import and export](/docs/guides/project-settings/#import-and-export).

## v0.1.20 (2026-10-14)

- A pull request that the agent or you open another way, such as with `gh pr create`, is now linked to the task. A closed one is not. See [Pull requests](/docs/guides/github/#pull-requests).
- A new task starts from the default branch (`origin/HEAD`, then `main`, then `master`), not from the branch of your main checkout. Any base branch is fetched first, and the branch pickers start on the default branch. See [Base branch](/docs/concepts/workspaces/#base-branch).
- Fix: a stage could say that a skill was not found while **Insert skill** offered it, when only your main checkout had the skill, such as a plugin turned on in `.claude/settings.local.json`. Now Natamux also looks in your main checkout. See [Skills](/docs/agents/claude-code/#skills).
- Natamux has a new icon: an N made of three lanes, with a cursor.

## v0.1.19 (2026-10-14)

- Mark a stage **Skip** in **Progress** before the task gets there, and the task skips it when it reaches it. See [Skip a stage](/docs/concepts/stages/#skip-a-stage).
- Fix: when **Check on CI** found a failed run, the fix prompt could stay in the agent's input without being sent. Now it is sent at once, and the card says **Sent back by CI N×**. See [Check a stage on CI](/docs/concepts/stages/#check-a-stage-on-ci).
- Natamux no longer opens a GitHub issue for each task by itself; click **Create issue** in **Progress**. Choose another way in the new **Issues** tab of **Project settings**. Projects that set `tracker.createIssue` keep their choice. See [The Issues tab](/docs/guides/project-settings/#the-issues-tab).
- The desktop window opens at once, agent hooks and the task list answer faster, and the dashboard gets changes as they happen. Pull requests are checked only while a dashboard is open.
- Fix: every terminal pane showed a thin white line on the left of the scrollbar. It is gone.
- New guide pages: [The review loop](/docs/concepts/review-loop/), [Project settings](/docs/guides/project-settings/) and [Use the command line](/docs/guides/command-line/).

## v0.1.18 (2026-10-14)

- Natamux is available again for macOS on Intel and for Linux (AppImage, `.deb` and `.tar.gz`), and now for Windows 10 and 11 on x64. See [Install Natamux](/docs/getting-started/install/).
- Intel Mac and Linux installs of v0.1.2 update themselves again. On Windows the app tells you about a new version and opens its release page; run the new installer. See [Updates](/docs/guides/desktop-app/#updates).
- On Windows, task terminals run PowerShell, and closing the window quits the app, as on Linux.
- Start a task's title with an id, such as `ABC-12: Fix the login bug`, to make task `ABC-12`. See [Tasks](/docs/concepts/tasks/).
- The card with the figures at the top of the **Progress** tab no longer has a bar of stages, which redrew every second while a stage ran.

## v0.1.17 (2026-10-13)

- The app no longer waits for your login shell before it starts. The dashboard shows your tasks at once; changes, branches, terminals and agents start when the shell's `PATH` is read.
- A terminal hidden for 10 s gives back its GPU memory. The daemon starts far fewer programs: it shares one process list and keeps git answers for 5 s. **Refresh** still reads at once, and `Shift+R` now works in History too.
- The dashboard polls less and redraws less, also with many tasks. The Agents view loads its terminal code ahead.
- **Start a task** can take its context from any agent skill (**Context from** → **An agent skill**).
- After a restart, the agent of a stage in review starts again too.
- Terminal panes without the focus are no longer dimmed. The focused pane keeps its outline.

## v0.1.16 (2026-10-13)

- Spinners, stage rings, stripes and breathing icons move 8 times a second, all at once, not on every frame. With the window in front and tasks running, the app uses much less CPU.

## v0.1.15 (2026-10-13)

- A stage that was sent back shows only **Sent back N×** in its card. The long reason no longer fills the details panel; the agent still gets it in its prompt.

## v0.1.14 (2026-10-13)

- The app no longer keeps the CPU busy while agents work. In a window without focus, every spinner, ring and stripe stands still, and the text in the title bar turns grey. With the focus, the moving stripes and dashes cost much less to draw.
- The **Needs you** strip at the top of the sidebar is gone; a task that waits on you is already a card with its question. The **N need you** pill still lists every task that waits. A folded row shows its subtasks that need you, failed or are blocked. See [Sidebar](/docs/guides/dashboard/#sidebar).
- The second line of a task row shows its agent's icon. Each project has a header band with its name and the number of workspaces.
- **Generate** in the commit box (`Mod+Shift+G`) asks the task's agent for a commit message. **Commit…** drafts one too when the box is empty. See [Commit](/docs/guides/changes-and-history/#commit).
- Natamux marks each task's worktree as trusted for the agent it starts, so the agent does not ask. Cursor CLI and Copilot CLI get a file written outside the worktree. See [Folder trust](/docs/concepts/agents-and-hooks/#folder-trust).
- When Natamux starts again, the agents of running and waiting tasks start again on their own. See [A shell after a daemon restart](/docs/guides/terminal/#a-terminal-after-a-daemon-restart).
- A failed CI check shows one short line per failed run in the stage card. When CI fails on a testing stage, the task goes back to the code stage before it, such as Implement, at most twice. See [Check a stage on CI](/docs/concepts/stages/#check-a-stage-on-ci).

## v0.1.13 (2026-10-13)

- The sidebar gives each task the room it needs. A task that waits on you, failed or is blocked is a tinted card with the agent's question or the reason; **Answer** opens the terminal of the agent that asked. A task that works has two lines: id, step and stage, subtasks, what the agent does, the pull request and the agent. A finished task is one line. Each state has its own icon shape. See [Sidebar](/docs/guides/dashboard/#sidebar).
- Only the open task shows its shells and subtasks. Click a task, or press `Right` on it, to open it. The chevron and the comet are gone, and rows no longer open by themselves.

## v0.1.12 (2026-10-13)

- The default pipeline is Context, Spec, Plan, Test spec and Implement side by side, **Automated tests**, **Review** and Release. **Review** is an agent stage in its own shell: it writes `review.md` and sends the task back to Implement with the problems, at most twice, then waits for you. The review by a person is **Manual review** in the catalog, and **Manual QA** is now **Manual testing**. See [Review by an agent](/docs/concepts/stages/#review-by-an-agent).
- **Check on CI**: a checkbox on Implement and Automated tests pushes the work to `natamux-ci/<branch>`, waits for your CI and gives a failure back to the agent. See [Check a stage on CI](/docs/concepts/stages/#check-a-stage-on-ci).
- A stage beside Shell 1 or in its own shell can use another agent and arguments, such as a cheaper model. The Spec stage writes a **Code map**. See [Choose a model](/docs/concepts/stages/#choose-a-model).
- A new workspace starts from the branch of your main checkout as its remote has it now. See [Base branch](/docs/concepts/workspaces/#base-branch).
- The sidebar shows one row per shell under each task, a comet for the progress of the task, and a task icon that spins while any of its agents works. The diff size is no longer on the second line. See [Sidebar](/docs/guides/dashboard/#sidebar).
- An agent you start yourself in a shell shows in the pane header with its own name and, when its hooks reach Natamux, its own state. Natamux runs at most 30 shells in all. See [Shells](/docs/guides/terminal/#terminals).
- Fix: a shell where you started Cursor with `agent` showed nothing in its header or in the sidebar. Now it shows Cursor and its state.

## v0.1.11 (2026-10-13)

- Open subtasks sit under their parent task in the sidebar. A line such as "2 open subtasks · 2 parallel stages" shows or hides the task's agent shells and subtasks; click it or press `Right` and `Left`. Click a shell to open the task's terminal on it. The line opens by itself while something under it works, waits or failed, and Natamux remembers what you fold. The line under a workspace title shows the agent, the task id (hover it for the branch), the stage and its step, the pull request, how many subtasks are done, and the size of the diff. A blue dot marks a change you have not seen yet. See [Sidebar](/docs/guides/dashboard/#sidebar).
- A task that waits for you says so once in **Needs you** and once in the banner of its workspace. The workspace row, the workspace header and the terminal pane no longer repeat it, and terminal panes have no amber bar or tint. With more than one agent pane, the waiting one says **Needs your input** in its header. The state is called **Needs your input** everywhere. When the agent ends its turn without `natamux done`, the banner says **The agent ended its turn. Reply in the terminal, or resume it.** See [Needs you](/docs/guides/dashboard/#needs-you).
- Fix: when you opened a task with two shells side by side, the keyboard went to Shell 2 first and then jumped to Shell 1. Now Shell 1 gets the keyboard at once. A shell you pick with **Answer in terminal** or **Jump to a workspace** gets it with no stop in Shell 1.

## v0.1.10 (2026-10-12)

- When a task is done or cancelled, each pane keeps its last screen, dimmed, with no cursor, and takes no keys. You can still scroll, select, copy and find in it. A bar at the bottom says **Task done.** or **Task cancelled.**, and **Open a new shell** opens a plain shell in the workspace without the agent. After a daemon restart, the pane shows **The shell ended.** with the same link. See [Shells](/docs/guides/terminal/#terminals).
- When you switch to another task's workspace, the keyboard goes to its first agent shell, so you can type to the agent at once. See [Open the terminal](/docs/guides/terminal/#open-the-terminal).
- The sidebar and the details panel start at the same width, 320 px. A width you set by dragging stays.
- Fix: after you quit and opened the app again, **Resume** on a task that waits for you moved it to running, but no agent ran in its terminal. Now **Resume** starts the agent again. Claude Code goes on with the same conversation; other agents start again with the stage prompt. See [Type to the agent](/docs/guides/terminal/#type-to-the-agent).
- Fix: in the desktop app, the first click on a terminal from another app only brought the window to the front, and a second click was needed to type. Now one click does both.

## v0.1.9 (2026-10-12)

- The terminal looks like a native terminal: **JetBrains Mono** at 13px with rows as tall as the font and bold at 700, bundled Nerd Font icons, the **Night** palette, dimmed panes without the focus, an outline cursor and a dimmer selection when a terminal has no focus, and `Alt` + wheel to scroll 5 times faster. See [Font and drawing](/docs/guides/terminal/#font-and-drawing).
- The diff in **Changes** and the file editor use JetBrains Mono, the font of the terminal, so code looks the same in a diff and in a shell.
- The text of the dashboard is in **Inter** at 13px, the UI font of JetBrains IDEs. Small labels such as ids and branches stay in Geist Mono.
- Faster terminals: up to 8 hidden terminals stay open, so going back to a terminal or a task shows it at once. A shell that prints a lot no longer slows down the page or the other shells, and `Ctrl+C` shows the prompt quickly. A dropped connection shows **Reconnecting.** and resumes the same shell, with the output you missed. After a daemon restart the pane shows **The shell ended.** with **Start a new shell**. See [Shells](/docs/guides/terminal/#terminals).
- Fix: an agent typed into a new shell, such as `codex`, showed the agent of the task ("Claude Code") in the pane header. Shell panes and the **Agents** grid now show the agent that runs in each shell, and no agent for another program. Codex has its own icon.

## v0.1.8 (2026-10-11)

- Run a hard stage as a Claude Code workflow: more accurate, but many more tokens. In **Project settings**, an agent stage has **Tasks can run it as a workflow** (`"workflow": true`), on by default for **Plan** and **Implement**. On a task, the stage card in **Progress** has **Run with a workflow**, off by default. Only Claude Code runs workflows. The CLI has `natamux stage workflow <task> on|off --stage <id>`, and the API has `PUT /tasks/:id/workflow`. See [Run a stage as a workflow](/docs/concepts/stages/#run-a-stage-as-a-workflow).
- The **Start a task** dialog has two groups. **Context** holds **Title**, **Context from**, **Notes** or **Reference**, and **Attachments**, under a line that says what the agent reads for the source you pick. **Workspace and agent** holds **Project**, **Branch from** and **Agent**. **Notes** is taller and suggests what to write, and **Reference** has a hint under it. See [Start a task](/docs/getting-started/quick-start/#start-a-task).

## v0.1.7 (2026-10-11)

- **Project settings** has a **Stages** tab, so you change the pipeline without JSON. **Add stage** picks from a catalog of 27 common steps, such as Research, Security review or Manual QA, or makes a **Custom stage**. Turn a stage off with its switch (`"enabled": false` in the file), drag it or use `Alt+ArrowUp` and `Alt+ArrowDown`, and run it alongside the stage above. A flow chart shows the pipeline while you edit. See [Change the pipeline](/docs/concepts/stages/#change-the-pipeline) and [Project settings](/docs/guides/dashboard/#project-settings).
- Each stage has **Wait for my approval**, with its default shown, and a **Prompt** you can change. **Insert skill** puts `{skill:<name>}` in the prompt. Natamux fills it for the agent of the task: `/name` for Claude Code and Copilot CLI, `$name` for Codex, and the path of the `SKILL.md` for the others. See [Skills in a prompt](/docs/concepts/stages/#skills-in-a-prompt).
- The `skill` context source works with every agent. It used to send `/<skill> <ref>`, which only Claude Code understands.
- The **JSON** tab stays for the whole file. **Save** changes only `stages`, keeps the other fields, and leaves `stages` out when it equals the default. If the file changed on disk, **Reload** or **Overwrite**. The API has `GET /repos/:id/skills` and a version on the settings routes. See [HTTP API](/docs/reference/http-api/).
- The default `implement` stage in the configuration reference no longer shows `requireCommit` and `requireClean`. The built-in pipeline never had them. See [Stage catalog](/docs/reference/configuration/#stage-catalog).
- Fix: the bottom row of the terminal, such as the status line of Claude Code, was hidden under the edge of the pane, because the terminal took more rows and columns than the pane could show. The terminal now fits its pane.

## v0.1.6 (2026-10-11)

- **Delete task** in the menu of a task row, of a workspace row and of the details panel. It deletes the task, its notes and its history, and the worktree when there is one. It asks first, and deletes nothing when the worktree has changes that are not committed. **Remove workspace** still keeps the task. See [Sidebar](/docs/guides/dashboard/#sidebar).
- The dashboard opens faster: the Markdown view, the file editor and the terminal load their code only when you open them. A terminal hidden for 10 seconds gives back its GPU memory. Changed-file counts of many workspaces load faster. See [Font and drawing](/docs/guides/terminal/#font-and-drawing).
- Fix: when a stage ended and the next one started (for example **Testing** after you approved **Review**), Cursor showed the next prompt but did not send it, and you had to press Enter. Natamux now presses Enter a moment after the paste, so Cursor sends the prompt on its own. Review comments and failed-check messages are sent the same way.

## v0.1.5 (2026-10-11)

- Attach files to a new task: in the **Start a task** dialog, click **Add files**, drop files or paste a screenshot, or use `natamux task create --attach <path>`. Up to 20 files, 20 MB each and 50 MB together. They are copied to `.natamux-task/attachments/` and listed in `context.md`. See [Attachments](/docs/concepts/stages/#attachments).
- Fix: Codex tasks failed at start, because Codex CLI 0.159 no longer accepts `--full-auto`. Natamux now passes `--sandbox workspace-write --ask-for-approval never`. See [Codex](/docs/agents/codex/).
- Fix: the **Push** button counted the commits ahead of the base branch, so it still showed **Push ↑N** after a push. It now counts the commits that `origin/<branch>` does not have, shows **Publish branch** when origin has no such branch, and says to pull or rebase first when origin has commits the branch lacks.
- Fix: when a task started stages side by side (for example **Implement** and **Test spec**), the shell of the second stage showed only after you left the task and came back. It now shows as soon as the stage starts, and the shell you type in keeps the keyboard.
- The **Agents** grid keeps its panes in place. A task event no longer moves its pane to the front.
- The terminal scrollbar is thin, like the rest of the app, and shows search matches.
- Fix: opening the shell of a done or cancelled task started a shell that kept running after you left. It now ends a minute after no pane shows it, unless a program runs in it. See [Terminal](/docs/guides/terminal/).
- Fix: typing Vietnamese with an input method such as GoTiengViet, EVKey or OpenKey lost or mixed up letters in Claude Code. The input method erases a letter and types the accented one; Natamux now sends the two to the shell a moment apart, so Claude Code reads them apart.

## v0.1.4 (2026-10-11)

- The **Progress** view moved from a workspace tab into the details panel, next to the terminal. Key `4` now shows **Docs**. The details panel is open by default beside a workspace. See [Progress](/docs/concepts/stages/#progress).
- The **Docs** tab shows Markdown as formatted text. Switch to **Source** for the raw text. See [The Docs tab](/docs/concepts/stages/#the-docs-tab).
- Each terminal shows the state of its own stage, not the state of the whole task.
- **Remove finished workspaces** in the menu of a project, and on its "N finished" row. See [Sidebar](/docs/guides/dashboard/#sidebar).
- Any project can be removed. The app opens with no project: use **File → Add Project…** (no restart). The live socket tells open dashboards when the project list changes.
- A task whose agent waits for background work stays running and says what it waits for. It is not quiet. See [Waiting for background work](/docs/concepts/agents-and-hooks/#waiting-for-background-work).
- The **Needs you** section has an amber frame and a bell, with two-line rows. A task whose workspace was removed leaves it.
- Fix: after a resize or a reconnect, words of an agent broke apart at the right edge of the terminal. A terminal now shows the screen of the shell, drawn for its size. The pane you type in or click sets the size of the shell. See [Terminal](/docs/guides/terminal/).
- Terminals draw with the GPU, wait for the end of each screen update (no flicker with Claude Code), give emoji two columns and keep about 10 MB of history each, like Ghostty. **Terminal font…** in the Account menu; the desktop app uses your Ghostty font by default. See [Font and drawing](/docs/guides/terminal/#font-and-drawing).
- A task in review shows a banner with **Approve** and **Send back** in its workspace. With changed files and nothing committed, the header offers **Commit…**, and the commit and push toasts offer the next step.
- **Needs you** rows say what the agent asks or why it failed. Empty board columns fold. The table row menu has the task actions. **Start a task** has its own button next to **Add task**.
- `natamux task create --repo <id>` names the project. See [CLI](/docs/reference/cli/).
- Fix: on Windows, a task title with a typographic quote (’) could end the PowerShell launch line early.
- Fix: **No agent, a plain shell** started Claude Code anyway with the default stages.

## v0.1.3 (2026-10-11)

- **Remove project** in the menu of a repository's group in the sidebar. See [Repositories](/docs/guides/dashboard/#repositories).
- Agents start in auto mode, so they do not stop to ask before each command. Set `"agents": { "permissionMode": "ask" }` in `.natamux.json` to get the prompts back. See [Auto mode](/docs/agents/claude-code/#auto-mode).
- The Implement and Testing stages leave the changes uncommitted. You commit them in the **Changes** tab. See [Checks](/docs/concepts/stages/#checks).
- **New workspace** is now **Start a task**, a repository is a "project", and the dialog shows the **Notes** field at once.
- The task details panel starts closed. The terminal header shows the agent's icon and name.
- Fix: a terminal showed only its last 1,000 lines after you switched tasks or reloaded the dashboard. A shell now keeps all its output, and each pane keeps 10,000 lines of scrollback. See [Terminal](/docs/guides/terminal/).
- Removing a workspace works when its worktree folder is already gone.
- Fix: "command not found" when an agent starts. Task shells are login shells, and the app adds the Homebrew folders when it cannot read the login shell PATH.
- Fix: agent hooks failed behind a company proxy. Task terminals add `127.0.0.1`, `localhost` and `::1` to `NO_PROXY`.
- Only macOS on Apple silicon is built. The Intel Mac and Linux builds are paused; the last release with them is v0.1.2.

## v0.1.2 (2026-10-10)

- The desktop app updates itself. It checks GitHub for a new release, downloads it in the background, checks it against `SHA256SUMS.txt` and installs it on restart. See [Updates](/docs/guides/desktop-app/#updates).
- **Check for Updates…** and **Check for Updates Automatically** in the app menu (macOS) or the **Help** menu (Linux).

## v0.1.1 (2026-10-10)

- The macOS app is now `Natamux.app` (it was `natamux.app`).
- Download files no longer carry the version in their name, such as `Natamux-mac-arm64.dmg`. Links to the latest release always get the newest build.
- `natamux task show` without an id shows the task of the terminal you run it in.
- `natamux agent start` on a task with no workspace makes the workspace first (`--base` picks the branch). The dashboard and the CLI start the agent you picked, not the task's default one.
- The sign-in page says where the token comes from: `NATAMUX_TOKEN` of the daemon.

## v0.1.0 (2026-10-10)

The first release. Run many coding agents in parallel, each task in its own git worktree and terminal, with every task's state on one dashboard.

### What is in it

- **Tasks and a dashboard.** A table and a board of every task, with a "Needs you" strip. Keyboard first (`⌘K` or `Ctrl+K`).
- **A worktree per task.** Each task gets its own branch and folder.
- **Five agents.** Claude Code, Codex, Gemini CLI, GitHub Copilot CLI and Cursor. Natamux adds hooks for each session.
- **Stages.** Context, Spec, Plan, Test spec and Implement side by side, Review, Testing, Release. Change them per project in `.natamux.json`. Each stage checks its result before it moves on.
- **Changes and history.** A file tree, side by side or inline diffs, commit and push, open a pull request, and a branch graph.
- **The `natamux` command**, short name `nmx`, for you and for agents.
- **Browser or desktop app.** No account and no telemetry.

### Downloads

| System | File |
|---|---|
| macOS, Apple silicon | `Natamux-0.1.0-mac-arm64.dmg` |
| macOS, Intel | `Natamux-0.1.0-mac-x64.dmg` |
| Linux, any distribution | `Natamux-0.1.0-linux-x86_64.AppImage` |
| Debian, Ubuntu | `Natamux-0.1.0-linux-amd64.deb` |
| Linux, no install | `Natamux-0.1.0-linux-x64.tar.gz` |

`SHA256SUMS.txt` lists the checksum of every file.

### Before you open it

The release is not signed with an Apple certificate.

- **macOS:** drag Natamux to Applications and open it once. macOS blocks it. Open **System Settings → Privacy & Security** and click **Open Anyway**. If there is no such button, run:

  ```sh
  xattr -dr com.apple.quarantine /Applications/Natamux.app
  ```

- **Ubuntu 24.04 and later, AppImage:** the system can block Chromium's sandbox. Install the `.deb`, or start the AppImage with `--no-sandbox`.

You need at least one agent installed and logged in, and `git`. See [Install](/docs/getting-started/install/).

### Known limits

- No Windows build.
- No automatic updates. Watch the repository's releases for new versions.
