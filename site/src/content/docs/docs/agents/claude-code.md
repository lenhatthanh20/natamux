---
title: Claude Code
description: Run Claude Code in a Natamux task, and make a Claude Code session you started yourself report to the dashboard.
sidebar:
  order: 1
---

Claude Code is the default agent. Natamux starts it with hooks for that session only, so the dashboard knows when it works, asks or is done.

## Before you start

Install Claude Code and log in. Follow the [Claude Code documentation](https://code.claude.com/docs). Check that `claude` runs in your terminal.

If you are not logged in, the task waits and asks you to sign in in its terminal. See [The agent asks me to sign in](/docs/help/troubleshooting/#the-agent-asks-me-to-sign-in).

## What Natamux runs

| | |
|---|---|
| Program | `claude` |
| Command line | `claude --settings <file> --permission-mode auto [extra args] '<prompt>'` |
| Permission flag | `--permission-mode auto`, left out with `"agents": { "permissionMode": "ask" }` in [`.natamux.json`](/docs/reference/configuration/#agents) |
| Change the program | `NATAMUX_CLAUDE_COMMAND` |
| Add arguments | `NATAMUX_CLAUDE_ARGS` |

Set the variables in the environment of the daemon (or the desktop app) before it starts:

```sh
export NATAMUX_CLAUDE_COMMAND=/opt/tools/claude
export NATAMUX_CLAUDE_ARGS="--model sonnet"
```

Start the agent from the dashboard (**Start a task**, or **Start agent** on a stage), or from the command line:

```sh
natamux agent start T-42 --agent claude-code
```

`claude-code` is the default value of `--agent`.

## Auto mode

Natamux starts Claude Code in auto mode, so it does not stop to ask "Do you want to proceed?" for each command. Claude Code still checks each action and asks when one looks risky. If your account or version has no auto mode, Claude Code says so in the task's terminal.

To get the prompts back, set `"agents": { "permissionMode": "ask" }` in [`.natamux.json`](/docs/reference/configuration/#agents). Claude Code then uses your own `permissions.defaultMode`. To use auto mode in every Claude Code session, also outside Natamux, set `"permissions": { "defaultMode": "auto" }` in `~/.claude/settings.json`.

## How hooks are added

Nothing changes in your own `~/.claude` files.

- **In the task's worktree.** Each Natamux terminal writes `.claude/settings.local.json` with one hook for each event below, and adds it to the repository's `.git/info/exclude`, so git ignores it. The file also sets a status line that runs `natamux statusline`. Each hook runs `natamux hook claude-code`, which sends the event to the daemon. So `claude` started by hand in a task terminal reports too. Other keys in that file, such as the permissions Claude Code saves there, stay.
- **With `--settings`.** If that file has hooks of your own, Natamux leaves it alone. It then starts Claude Code with `--settings <data dir>/claude-code-settings.json` (`claude-code-settings-interrupt.json` for version 2.1.335 or later), which holds one `http` hook for each event. These post to the daemon on loopback.

The hooks read `NATAMUX_TOKEN`, `NATAMUX_TASK_ID` and `NATAMUX_TERMINAL` from the environment of the Claude Code process. Natamux terminals set them. The token is never written into a settings file.

GitHub Copilot CLI reads `.claude/settings.local.json` too. `natamux hook claude-code` does nothing unless Claude Code runs it (Claude Code sets `CLAUDECODE=1`), so a Copilot session never reports as Claude Code.

## Events and states

| Hook event | Meaning | Task state |
|---|---|---|
| `UserPromptSubmit` | A prompt was sent | running |
| `PreToolUse`, `PostToolUse`, `PostToolUseFailure` | The agent works | no change. A tool that ran, or failed, after a permission or an options dialog moves the task back to running. A tool of an agent that did not ask does not: while the main agent or a subagent waits for you, the task keeps needing input |
| `PermissionRequest` | Claude Code is about to ask for permission | needs input |
| `Notification` (`permission_prompt`, `elicitation_dialog`, `agent_needs_input`) | Claude Code waits for you | needs input |
| `Stop` | The agent finished its answer | idle. When background work is still running (a background shell, a monitor or a scheduled prompt), the agent only paused: the task stays running and says `Waiting for Bash: pnpm test`, until the work wakes the agent again. When a subagent in the background waits for a permission, the task keeps needing input. See [Waiting for background work](/docs/concepts/agents-and-hooks/#waiting-for-background-work) |
| `Interrupt` (Claude Code 2.1.335 or later) | You stopped the turn with Esc, also at a permission prompt | idle |
| `SubagentStop` | A subagent ended | no change. When it waited for a permission, that wait is over and the task is running |
| `StopFailure` | An API error ended the turn | failed. The session goes on: type to the agent, or click **Start agent**, and the stage goes on. Pick another agent there, and that one takes over. See [Why a turn failed](/docs/concepts/agents-and-hooks/#why-a-turn-failed) |

Other events are ignored. A stage is done only when the agent runs `natamux done` or you mark it done. See [Stages](/docs/concepts/stages/).

## A session you start yourself

In a Natamux task terminal, plain `claude` is enough: the worktree has the hooks (see [How hooks are added](#how-hooks-are-added)). Do not add `--settings "$(natamux hooks claude-code)"` there, or Claude Code sends each event twice.

Elsewhere, such as a folder that Natamux did not prepare, or a worktree whose `.claude/settings.local.json` has hooks of your own, give it the hooks:

```sh
export NATAMUX_TOKEN=<token the daemon printed>
export NATAMUX_TASK_ID=T-42   # optional inside the task's workspace
claude --settings "$(natamux hooks claude-code)"
```

`natamux hooks claude-code` prints the settings JSON. It needs no token and does not call the daemon. It runs `claude --version` first, to add the `Interrupt` hook only for a version that knows it. It points the hooks at `NATAMUX_URL`, or `http://127.0.0.1:4317` when that is not set.

The daemon finds the task from `NATAMUX_TASK_ID`. Without it, it uses the task whose workspace holds the session's working directory.

:::caution
If your machine uses an HTTP proxy, Claude Code may send the hooks through it, and the proxy can refuse the call. Set `NO_PROXY="localhost,127.0.0.1"` and `no_proxy` before you start `claude`.
:::

## The Natamux plugin

Every agent can read how Natamux works with [`natamux skill`](/docs/guides/command-line/#the-natamux-skill), and the stage prompts say so. The repository also has the same pages as a Claude Code plugin with one skill, `natamux-task`. With it, Claude Code finds the skill by itself, also when you ask about Natamux outside a task.

Install it in Claude Code:

```text
/plugin marketplace add lenhatthanh20/natamux
/plugin install natamux@natamux
```

The commands in the skill work in a session that Natamux started, which has `NATAMUX_TASK_ID`. The plugin has the version of the app.

## Skills

Natamux looks for skills in the worktree of the task and on your machine:

| Where | Folder | Shown as |
|---|---|---|
| Project | `.claude/skills/<name>/SKILL.md` | **Project** |
| You | `~/.claude/skills/<name>/SKILL.md` | **Only on this machine** |
| Plugin, on in the repository's `.claude/settings.json` or `.claude/settings.local.json` | `<install path>/skills/<name>/SKILL.md` | **Plugins** |
| Plugin, on in `~/.claude/settings.json` only | the same | **Only on this machine** |

- A plugin is on when `enabledPlugins` has `"<plugin>@<marketplace>": true`. Natamux finds its install path in `~/.claude/plugins/installed_plugins.json`.
- A plugin skill is called `/<plugin>:<skill>`. A plugin that is on but not installed on this machine gives no skills, and the picker says so.
- `{skill:<name>}` becomes `/<name>` when Claude Code has the skill in the worktree. Otherwise it becomes the path of a `SKILL.md` of that name, or `the <name> skill` when none exists.
- `.claude/settings.local.json` is usually not committed, so a new worktree does not have it. A plugin that only this file turns on is found in your main checkout, and `{skill:<plugin>:<skill>}` becomes the path of its `SKILL.md`.

Sources: [skills](https://code.claude.com/docs/en/skills) and [plugins reference](https://code.claude.com/docs/en/plugins-reference), checked 2026-10-11.

For the rules in general, see [Skills in a prompt](/docs/concepts/stages/#skills-in-a-prompt). Agents change quickly: check the vendor docs if a skill is not found.

## Usage

Supported. After a turn ends, Natamux reads the tokens from the session transcript and its sub-agent files. See [Usage](/docs/guides/dashboard/#usage).

## Tested

Real Claude Code sessions. The permission path (`PermissionRequest` and the permission `Notification`) was tested with made-up input only.

## Limits

- Before version 2.1.335, Claude Code runs no hook when you stop it with Esc. The task then stays running, and after 10 minutes with no hook the dashboard marks it quiet. The same holds when Natamux cannot tell the version: it asks a program named `claude`, not a shell alias or a wrapper with another name. All Claude Code programs share the hook file of the worktree, so the `claude` on your PATH, the one in `NATAMUX_CLAUDE_COMMAND` and those of your custom agents based on Claude Code must all be 2.1.335 or later. After an update of Claude Code, open a new terminal or start the agent again to get the `Interrupt` hook.
- After you stop a turn with Esc before Claude Code did anything, it can put your prompt back into its input box. So Natamux types nothing there, such as a notice of a subtask, until you send a prompt or empty the box with `Ctrl+C` or `Ctrl+U`. **Resume** then says that there is unsent text.
- At a plan limit, Claude Code shows a menu that can offer paid choices. Natamux types nothing into it: **Resume**, **Send back** and `natamux agent start --prompt` end that Claude Code and start it again on its session.
- Because `Stop` fires after every answer, a task shows "idle" at the end of each turn, even when the agent asked a question in plain text. Idle does not count as needing you, so check the terminal when you expect a reply.
- `--settings` adds to your own hooks. It does not replace them.
- In its default TUI, Claude Code may leave empty rows under its footer after a turn: when its live area gets shorter, the rows it freed stay empty. Natamux sizes the terminal right; this is how Claude Code draws. `/tui fullscreen` avoids it, and a wider pane makes the footer shorter.
- In its default TUI, Claude Code paints the newest part of its transcript again each time the pane changes width (maximise, restore, a moved divider). The rows it painted before are already in the scrollback, where a program cannot erase them, so the same text would show two or three times. Natamux takes the repeated rows out of the scrollback after such a repaint, so each block shows once. What stays:
  - Text that Claude Code wrapped for a narrow pane stays narrow after the pane gets wider. Claude Code wraps the lines itself.
  - The pane jumps to the newest row when the repeated rows are removed.
  - `/tui fullscreen` has no scrollback, so nothing repeats there.
