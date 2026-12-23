# The Natamux app

Use this to tell the user where something is. `Mod` is ⌘ on macOS and Ctrl elsewhere.

## Tasks

- A task has a title, notes, labels, a priority, a state and a place in the stages. **Start a task** (`c`) makes it with a workspace and an agent. **Add a task** (`n`) makes a draft.
- A title that starts with an id, such as `ABC-12: Fix login`, gives the task that id.
- States: draft, ready, running, idle, needs-input, review, blocked, failed, done, cancelled. "Needs you" is needs-input, review, failed, blocked, a running task with no sign of life for 10 minutes, and an open pull request with a failed check, a conflict or requested changes while no agent is at work on the task.
- `idle`: the agent ended its turn without `natamux done` and without a question, or the user stopped the turn with Esc (Codex, and Claude Code 2.1.335 or later; an older one stays running). For Claude Code and Codex, the activity in **Details** shows the last line it wrote.
- A task with `--depends-on` waits until those tasks are done, then starts by itself.
- **Save as template** in the menu of a task keeps it as a template for **Add a task**.
- To find an old task by its text, the user runs `natamux task search "<text>"` in their own shell. It looks in titles, notes, summaries and stage files. It answers 403 in a task terminal: do not search the task files of other tasks another way.
- Files can be attached (20 files, 20 MB each). Agents find them in `.natamux-task/attachments/`.
- **Run more tries...** in the menu of the task copies it 1 to 5 times and, when the user keeps the tick, starts Claude Code in each. **Keep this try** cancels the others. Only a person can do this.

## Workspaces

- Default: a git worktree and a branch per task. With **Create a worktree** off, the task works in the project folder, one open task at a time.
- A new branch starts from the default branch as the remote has it, or from the base the user picks. A subtask starts from the branch of its parent.
- Each task has a block of 10 ports. `PORT` is the first one.
- Removing a workspace deletes the worktree with its ignored files, such as an edited `.env`. The dialog of the app names up to five of them; the CLI does not. Subfolders of `.natamux-task/` go too: Natamux copies only the files directly in it. It is refused while files are uncommitted. The branch goes only when it is merged.
- **Settings > Security > Remove workspaces of merged tasks** (off by default) does it for done tasks with a merged pull request after 7, 14 or 30 days without a change. The task stays. A workspace with uncommitted files, commits only its branch holds, ignored files that are no build output, a subfolder in `.natamux-task/`, a submodule or an open terminal is kept.

## Screens

| Where | What |
|---|---|
| Sidebar | Projects with their tasks. A tinted card needs the user. The gear next to a project opens its settings, **+** starts a task in it |
| **All tasks** | Table, board or progress view, with filters by state and label |
| **Agents** | Up to 6 agent terminals of different tasks in one grid |
| **Progress** (rail at the right) | The stages with **Approve**, **Send back**, **Skip**, **Run with a workflow**, **Check on CI** |
| **Changes** (`2`) | The diff (**Uncommitted**, or **Whole branch** against its base), files marked as viewed (`Shift+V`), comments for the agent, commit, **Push**, **Create PR** |
| **History** (`3`) | The commits of the branch |
| **Docs** (`4`) | The stage files, such as `spec.md`. The user can edit them before approving, or comment on their lines and send the task back with the comments |
| **Files** | The worktree, with an editor |
| **Details** | Notes, pull request, subtasks and their questions, usage and cost, activity |

- `Mod+K` command palette, `Mod+J` jump to a workspace, `Mod+P` open a file, `Mod+Shift+F` find in files, `Mod+,` settings, `?` all shortcuts.
- **Reveal in Finder** (Windows: **Reveal in File Explorer**, Linux: **Open Containing Folder**), in the right-click menu of a task, a file or a tab, selects it in the file manager. It does not open the file.
- Go to declaration and usages across files needs **Settings > Editor > Code index**. It is off by default.

## Terminals

- Terminal 1 is for the task's agent. The app shows up to 6 terminals per task. The split button in the header of a terminal adds one.
- The daemon owns the terminals. Quitting the app ends them. After a restart, agents with hooks go on with their last conversation. A turn that was cut does not go on by itself: the task needs input until the user clicks **Resume**. **Restart to Update** ends them too: while a task is running it lists the tasks and asks first.
- `Cmd+click` (`Ctrl+click` on Windows and Linux) on `path:line` in the output opens the file in the app's editor. The path must start at the root of the workspace and stand on one row, so print paths that way for the user.
- An agent that is idle for 30 minutes and not on screen is paused. It starts again on the same conversation when it is shown or gets a prompt.

## Agents

- With hooks: `claude-code`, `codex`, `gemini`, `copilot`, `cursor`, `opencode`, `qwen`, `droid`. Without hooks: `amp`, `kimi`, `goose`, `aider`, `crush`, `cline`, `kiro`, `muse`. An agent without hooks must report with `natamux ask "<question>"` and `natamux done`.
- The model: the agent's own settings, `NATAMUX_CLAUDE_ARGS` (one variable per agent) for the daemon, or `args` of a stage.
- **Settings > Agents** adds a custom agent: a built-in one with another command, or any other CLI.

## App settings (`Mod+,`)

- **General**: notifications (on by default: a task that needs the user or is done while the app is not in front; a done subtask is silent while its parent's agent is live), **Run a command when a task needs you** (the user's own shell command; one JSON line on stdin with `task`, `state`, `stage`, `reason`; also with notifications off; 10 s limit; off in Strict mode), menu bar item (macOS), **Keep the Mac awake** (macOS, on by default: no idle sleep while an agent works, or while the phone page is on and a task needs the user; a closed lid on battery still sleeps), updates (timed checks are off by default).
- **Appearance**: theme, UI size, terminal font, task ids in the sidebar.
- **Editor**, **Agents**, **Security** (Strict mode, **Remove workspaces of merged tasks**), **Phone**, **Projects**.

## Command line outside a task

`natamux` (short: `nmx`) also works in the user's own shell and in a scheduled job: it finds the running app by itself. In Strict mode, or for another daemon, the user sets `NATAMUX_TOKEN` (and `NATAMUX_URL` when the daemon is not on port 4317). How: https://natamux.dev/docs/getting-started/install/
