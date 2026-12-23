---
title: Use the command line
description: Create tasks, move stages and let agents report from any terminal with natamux, short name nmx.
sidebar:
  order: 6
---

`natamux` (short name `nmx`) is the command line of Natamux. You use it to create and move tasks from a script or your own shell. Agents use it in their task terminals to say they are done or need you. Every option is in the [CLI reference](/docs/reference/cli/).

## Where it works

- **In a task terminal** of the desktop app or the dashboard, the command is ready. Natamux sets `NATAMUX_TOKEN`, `NATAMUX_URL`, `NATAMUX_TASK_ID` and `NATAMUX_TERMINAL`, so you can type `natamux done` with no options.
- **In your own shell**, add the app's folder (where `natamux-app` is) to your `PATH`. The command finds the running app by itself, except in Strict mode. See [Use the natamux command in your own shell](/docs/getting-started/install/#use-the-natamux-command-in-your-own-shell).

## Plan work from your shell

```sh
# A task in the backlog, with a priority and labels
nmx task create "Fix the login redirect" --priority high --label bug --label auth

# A task whose context is a GitHub issue
nmx task create "Add CSV export" --context github-issue:42

# A task with your own id, and a screenshot for the agent
nmx task create "ABC-12: Fix the date picker" --attach picker.png

# A task that waits for two others
nmx task create "Add the profile page" --depends-on T-0004 --depends-on T-0005

nmx task list --state needs-input

# An old task, by a line of its notes, spec or review
nmx task search "daemon restart"
```

Start a task with an agent, in its own worktree:

```sh
nmx agent start T-0007 --agent codex
nmx agent start T-0008 --base develop
```

## Move a task through its stages

```sh
nmx stage approve T-0007                                   # approve the stage that waits
nmx stage back T-0007 --to spec --reason "Add the error case"
nmx stage skip T-0007
nmx stage start T-0007
```

When two stages run side by side, add `--stage <id>`, for example `--stage test-spec`. Turn on the choices of a task before its stage starts:

```sh
nmx stage workflow T-0007 on --stage implement   # Claude Code splits the work into sub-agents
nmx stage ci T-0007 on --stage implement         # wait for CI before the stage passes
```

See [Stages](/docs/concepts/stages/).

## What agents run

Natamux's stage prompts already tell agents what to run. The commands are useful for any agent, also one Natamux does not know:

| Command | When | Effect |
|---|---|---|
| `natamux done --summary '<text>'` | The stage's work is finished | The daemon runs the checks of the stage, then moves on or waits for your approval. The summary is optional and cut at 600 characters. It shows in the task details, on the phone page and in the parent's `context.md`. **Create PR** uses it as the pull request body |
| `natamux ask 'Keep the old columns?'` | The agent needs a decision | The task goes to **Needs input** and the question shows in the sidebar |
| `natamux stage back $NATAMUX_TASK_ID --reason "..."` | A review found problems | The task goes back to the last agent stage, with the reason in its prompt. See [The review loop](/docs/concepts/review-loop/) |
| `natamux task create "..." --parent $NATAMUX_TASK_ID --start` | The work has independent parts | A [subtask](/docs/guides/delegation/) with its own agent. An agent can make subtasks only: it names work for later in its summary |
| `natamux skill` | The agent needs to know how Natamux works | Prints a page for agents |

## The Natamux skill

`natamux skill` prints how to work on a task and how the app works, written for agents. Each stage prompt ends with a line that names the command, so every agent can read it: Claude Code, Codex, Gemini CLI or one of your own. You install nothing. The first page is short and lists topics such as `natamux skill config`, so an agent reads only what it needs.

- An agent you start by hand gets no stage prompt. Tell it to run `natamux skill`, or put that line in the `AGENTS.md` or `CLAUDE.md` of your repository.
- Claude Code can also have the skill as a [plugin](/docs/agents/claude-code/#the-natamux-plugin).

## Scripts and JSON

Add `--json` to get JSON, for example to feed another tool:

```sh
nmx task list --json
nmx events T-0007 --json
```

Exit code 0 means success, 1 a failed request, and 2 a wrong command line or no token. For anything the CLI does not cover, use the [HTTP API](/docs/reference/http-api/).

## Start a task on a schedule

Natamux has no scheduler of its own. Use the one of your system: the command finds the running app. On macOS, save this as `~/Library/LaunchAgents/dev.example.dependency-check.plist`. It starts a task each Monday at 09:00:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>dev.example.dependency-check</string>
  <key>ProgramArguments</key>
  <array>
    <string>/Applications/Natamux.app/Contents/MacOS/natamux</string>
    <string>task</string>
    <string>create</string>
    <string>Weekly dependency check</string>
    <string>--repo</string>
    <string>my-app</string>
    <string>--agent</string>
    <string>codex</string>
    <string>--start</string>
  </array>
  <key>StartCalendarInterval</key>
  <dict>
    <key>Weekday</key>
    <integer>1</integer>
    <key>Hour</key>
    <integer>9</integer>
    <key>Minute</key>
    <integer>0</integer>
  </dict>
  <key>StandardErrorPath</key>
  <string>/tmp/natamux-dependency-check.log</string>
</dict>
</plist>
```

Load it once, and run it now to test it:

```sh
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/dev.example.dependency-check.plist
launchctl kickstart gui/$(id -u)/dev.example.dependency-check
```

- Give the full path of `natamux`: launchd does not read your shell's `PATH`.
- `--repo` takes the project id. When you leave it out and have several projects, the error lists the ids.
- The app must be open. Otherwise the command writes "Natamux is not running" to the log and exits with code 1, and no task is made.
- In Strict mode the job needs `NATAMUX_TOKEN` in its environment.

## Related

- [CLI reference](/docs/reference/cli/): every command and option
- [Tasks](/docs/concepts/tasks/): fields, states and dependencies
- [Other agents](/docs/agents/other-agents/): report from an agent with no hooks
