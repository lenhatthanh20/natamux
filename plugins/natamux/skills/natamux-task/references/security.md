# Security and data

## What an agent may do

- An agent runs with the rights of the user. Natamux does not sandbox it. The worktree keeps tasks apart, it is not a wall.
- `NATAMUX_TOKEN` in a task terminal is the token of that task. It reaches the task and its direct subtasks only. It cannot approve, skip or pass a stage, change project or security settings, approve project commands, turn on the phone page, or read or search other tasks.
- Do not look for the token of the daemon and do not read files in the app folder to get around a 403. Do not clear `NATAMUX_TASK_ID` or `NATAMUX_TOKEN` either: the command would then act as the user.

## Project trust

- Commands in `.natamux.json`, setup and cleanup scripts and agent config (hooks, MCP servers) run only after a person approved the project, in the app or in a terminal outside a task: `natamux repo trust my-app` lists them with a hash, and the same command with `--approve` and the hash approves them.
- Personal mode: asked once per project. Later changes run without a new question.
- Strict mode: each change is asked again, per worktree.

## Strict mode

**Settings > Security > Strict mode**. `natamux security` prints the mode and what each rule blocks. It works in a task too.

- Agents start in their ask mode, never in auto mode.
- An agent needs a grant for some actions, such as `subtask.start`, `subtask.tell`, `subtask.cancel`, `subtask.back` and `pr.create.own`. Without it: ask the user.
- CI checks send only the last commit by default.
- The phone page is off.

## Offline mode

`NATAMUX_OFFLINE=1` for the app, or `"offline": true` in `settings.json` of the app folder, then a restart: no update check, no `gh`, no git call to a remote.

## Where data is

- No account, no telemetry. The daemon listens on `127.0.0.1` only.
- App folder: `~/Library/Application Support/Natamux` (macOS), `%LOCALAPPDATA%\Natamux` (Windows), `~/.config/Natamux` (Linux). In it: `data/tasks`, `data/worktrees`, `logs/daemon.log`.
- Coding agents send prompts and code to their own companies.
- For a bug report, the user runs `natamux support-bundle` outside a task. It holds no task text.
