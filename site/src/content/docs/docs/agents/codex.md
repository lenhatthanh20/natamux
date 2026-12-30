---
title: Codex
description: Run the OpenAI Codex CLI in a Natamux task.
sidebar:
  order: 2
---

Natamux starts Codex with hooks on its command line.

## Before you start

Install Codex and log in. Follow the [Codex project page](https://github.com/openai/codex). Check that `codex` runs in your terminal.

If you are not logged in, the task waits and asks you to sign in in its terminal. See [The agent asks me to sign in](/docs/help/troubleshooting/#the-agent-asks-me-to-sign-in).

## What Natamux runs

| | |
|---|---|
| Program | `codex` |
| Command line | `codex --dangerously-bypass-hook-trust --sandbox workspace-write --ask-for-approval never -c sandbox_workspace_write.network_access=true -c 'projects={…}' -c 'hooks.<Event>=[…]' -c check_for_update_on_startup=false --no-alt-screen [extra args] '<prompt>'` |
| Full screen | Off: `--no-alt-screen` runs Codex inline, so its output goes into the terminal history. `NATAMUX_CODEX_ARGS` cannot turn it back on: the flag wins over `tui.alternate_screen` |
| Permission flag | `--sandbox workspace-write --ask-for-approval never -c sandbox_workspace_write.network_access=true`, left out with `"agents": { "permissionMode": "ask" }` in [`.natamux.json`](/docs/reference/configuration/#agents) |
| Network | On in the sandbox. Without it, the `natamux` commands Codex runs cannot reach the daemon on `127.0.0.1`, and a stage cannot report done. To turn it off, add `-c sandbox_workspace_write.network_access=false` to `NATAMUX_CODEX_ARGS` |
| Update screen | Off: it would hold a stage at its start. Update Codex yourself. To get the screen back, add `-c check_for_update_on_startup=true` to `NATAMUX_CODEX_ARGS` |
| Change the program | `NATAMUX_CODEX_COMMAND` |
| Add arguments | `NATAMUX_CODEX_ARGS` |

Set the variables in the environment of the daemon (or the desktop app) before it starts. Start the agent from the dashboard, or:

```sh
natamux agent start T-42 --agent codex
```

## How hooks are added

Natamux passes one `-c hooks.<Event>=…` override for each event. Each hook runs `natamux hook codex`. Your own Codex settings do not change.

Natamux also writes the same hooks to `.codex/config.toml` in the task's worktree and adds it to the repository's `.git/info/exclude`, so a Codex that you start by hand in a task terminal reports too. A new terminal gets the file only when `codex` is [installed](/docs/concepts/agents-and-hooks/#which-agents-get-a-hook-file). Codex reads this file only in a folder it trusts. A Codex that Natamux starts gets the hooks from the command line, so each hook runs once. If a file of your own with that name exists, Natamux leaves it alone.

The `-c 'projects={…}'` override trusts the task's worktree for this run, so Codex does not ask. See [Folder trust](/docs/concepts/agents-and-hooks/#folder-trust).

:::caution
Codex runs a hook only after you trust it. The hooks change with the daemon's address, so Natamux passes `--dangerously-bypass-hook-trust`. This flag also skips the review of the session's other hooks, including those of a project you already trust. To avoid the flag, start Codex by hand in the task's terminal. Its hooks then come from its own settings, and Natamux sees only the terminal.
:::

## Events and states

| Hook event | Meaning | Task state |
|---|---|---|
| `UserPromptSubmit` | A prompt was sent | running |
| `PreToolUse`, `PostToolUse` | The agent works | no change |
| `PermissionRequest` | Codex asks for permission | needs input |
| `Stop`, `Interrupt` | The turn ended, or you pressed Esc | idle |
| None: the session file | The turn failed, such as at your usage limit | failed, after about 3 minutes |

The [phone page](/docs/guides/phone/#stop-the-agent) can stop a turn of Codex: it presses Esc once, and `Interrupt` shows that the turn ended.

### A turn that fails

Codex has no failure hook. It only writes the error to its session file. When a running stage sends no hook for about 3 minutes, Natamux reads the end of that file once. If the turn failed there, the stage becomes `failed`, with the reason and, for a limit, the time your plan resets. A stage that Codex already reported with `natamux done` does not fail: its checks go on. See [Why a turn failed](/docs/concepts/agents-and-hooks/#why-a-turn-failed).

To go on, type to Codex in its terminal, or click **Start agent**. After a plan limit you can also plan to [resume after the reset](/docs/concepts/agents-and-hooks/#resume-after-a-plan-limit).

## Skills

| Where | Folder | Shown as |
|---|---|---|
| Project | `.agents/skills/<name>/SKILL.md` | **Project** |
| You | `~/.agents/skills/<name>/SKILL.md` | **Only on this machine** |

- Natamux does not read Codex plugins: their install path is not documented.
- `{skill:<name>}` becomes `$<name>` when Codex has the skill. Otherwise it becomes the path of a `SKILL.md` of that name, or `the <name> skill` when none exists.

Source: [Codex skills](https://learn.chatgpt.com/docs/build-skills), checked 2026-10-11.

For the rules in general, see [Skills in a prompt](/docs/concepts/stages/#skills-in-a-prompt). Agents change quickly: check the vendor docs if a skill is not found.

## Usage

Supported. After a turn ends, Natamux reads the `token_count` lines of the session file. See [Usage](/docs/guides/dashboard/#usage).

## Tested

The hooks follow Codex's source code and are tested with made-up input, not with a real session. The error of a failed turn follows the session files of real turns that hit a limit (Codex 0.177.4).

## Limits

- The session file is an internal format of Codex. When a new version changes it, a failed turn stays `running`, and the dashboard marks it quiet after 10 minutes. The same happens when a turn fails after Natamux read the file, or when the daemon restarted during the turn.
- If `codex` is not found, the task fails in the first 30 seconds with a message that names `NATAMUX_CODEX_COMMAND`.
