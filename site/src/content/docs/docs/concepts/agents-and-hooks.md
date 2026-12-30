---
title: Agents and hooks
description: How Natamux starts an agent in a task terminal and learns what the agent is doing.
sidebar:
  order: 5
---

Natamux does not replace your coding agent. It starts the agent in a terminal that it owns, and it listens to **hooks**, small callbacks that the agent runs when something happens. Hooks tell Natamux when the agent works, waits for you, finishes a turn, or fails.

## How Natamux starts an agent

When a stage needs an agent, Natamux:

1. Writes the full command, with the first prompt and the hook settings, into a small script in its data folder. The file is named `agent-launch-T-0001.sh`.
2. Types a short line into the task terminal that runs the script. The settings path and the prompt do not fill your screen.
3. Records an `agent.launched` event and sets the `agent` field of the task.

On Windows, Natamux types the command itself, because PowerShell can refuse scripts.

The agent starts in its interactive mode, in the worktree of the task. It stays open, so later stages send their prompts to the same agent. Stages that run side by side start another agent in another terminal.

The default program for each agent:

| Agent | Id | Program | Command variable | Extra arguments variable |
|---|---|---|---|---|
| [Claude Code](/docs/agents/claude-code/) | `claude-code` | `claude` | `NATAMUX_CLAUDE_COMMAND` | `NATAMUX_CLAUDE_ARGS` |
| [Codex](/docs/agents/codex/) | `codex` | `codex` | `NATAMUX_CODEX_COMMAND` | `NATAMUX_CODEX_ARGS` |
| [Gemini CLI](/docs/agents/gemini/) | `gemini` | `gemini` | `NATAMUX_GEMINI_COMMAND` | `NATAMUX_GEMINI_ARGS` |
| [Copilot CLI](/docs/agents/copilot/) | `copilot` | `copilot` | `NATAMUX_COPILOT_COMMAND` | `NATAMUX_COPILOT_ARGS` |
| [Cursor CLI](/docs/agents/cursor/) | `cursor` | `cursor-agent` | `NATAMUX_CURSOR_COMMAND` | `NATAMUX_CURSOR_ARGS` |
| [OpenCode](/docs/agents/opencode/) | `opencode` | `opencode` | `NATAMUX_OPENCODE_COMMAND` | `NATAMUX_OPENCODE_ARGS` |
| [Qwen Code](/docs/agents/qwen/) | `qwen` | `qwen` | `NATAMUX_QWEN_COMMAND` | `NATAMUX_QWEN_ARGS` |
| [Factory Droid](/docs/agents/droid/) | `droid` | `droid` | `NATAMUX_DROID_COMMAND` | `NATAMUX_DROID_ARGS` |
| [More terminal agents](/docs/agents/more-agents/) | `amp`, `kimi`, `goose`, `aider`, `crush`, `cline`, `kiro`, `muse` | `amp`, `kimi`, `goose`, `aider`, `crush`, `cline`, `kiro-cli`, `muse` | `NATAMUX_<ID>_COMMAND` | `NATAMUX_<ID>_ARGS` |

Set these variables when you start the daemon. See [Environment variables](/docs/reference/environment-variables/). For any other agent, see [Other agents](/docs/agents/other-agents/).

To run one of these agents with another command for some stages only, for example Claude Code against another model, add a [custom agent](/docs/agents/other-agents/#custom-agents-a-built-in-agent-with-your-own-command) in **Settings → Agents**.

By default each agent starts with a flag that makes it ask for permission less often, for example `--permission-mode auto` for Claude Code. See [`agents`](/docs/reference/configuration/#agents) for the flag of each agent and how to turn it off.

The agent that starts is, in this order: the one you choose when you start it, the `agent` of the task, or `claude-code`.

## How Natamux knows what the agent does

Every agent has its own hook names. Natamux turns them into seven common signals:

| Signal | Meaning | Effect on the task |
|---|---|---|
| `prompt` | A prompt was sent to the agent. | A `draft` or `ready` task becomes `running`. A task in `idle`, `needs-input` or `review` becomes `running` again. |
| `activity` | The agent ran a tool. | A task in `idle` becomes `running`. A task in `needs-input` because of a permission or an options dialog becomes `running`: you answered it. With Claude Code, a tool of a subagent does not count as your answer when the main agent or another subagent asked. One that waits for your answer (`natamux ask`, a question) keeps waiting. Otherwise the dashboard shows that the agent is alive. |
| `asking` | The agent waits for you: a permission or a question. | A `running` or `idle` task becomes `needs-input`. |
| `turn-ended` | The agent finished its turn. | A `running` task becomes `idle`, unless the agent ran `natamux done` first. The desktop app notifies once ("Finished its turn") and counts the task on the Dock until you open it; `idle` is not red. A task that waits for your answer stays `needs-input`; one that waited on a permission becomes `idle`. |
| `turn-paused` | The agent finished its turn, but background work will wake it again. | The task stays `running`, and its summary says what the agent waits for, such as `Waiting for Bash: pnpm test`. It is not quiet. A task that waits for your answer stays `needs-input`; one that waited on a permission becomes `running`. |
| `turn-asked` | The agent finished its turn on a question: its last line, or the line before the list of options it ends with, ends in `?` (Claude Code and Codex). | A `running` or `idle` task becomes `needs-input`, and the question is shown. |
| `failed` | The agent stopped with an error. | A `running`, `idle` or `needs-input` task becomes `failed`, and says why. See [Why a turn failed](#why-a-turn-failed). |

A turn that ends without `natamux done` means the agent stopped early. The task is then `idle`, or `needs-input` when the turn ends on a question or after `natamux ask`; it waits until you answer. The stage is done only when the agent runs `natamux done`. Then the checks run. See [Stages](/docs/concepts/stages/).

### Waiting for background work

Some agents start work in the background, such as a test run in a background shell, a monitor or a scheduled prompt, and end their turn while it runs. That is not a question for you. The daemon logs `agent.waiting`, keeps the task `running` and shows `Waiting for …` with what the agent waits for, for example `Waiting for Bash: pnpm test and 1 more`. The task is not quiet and is not in **Needs you**. When the work wakes the agent, the usual hooks go on. Claude Code reports this today. See [Claude Code](/docs/agents/claude-code/#events-and-states).

Hooks also send a one-line summary of what the agent does now, such as `Edit src/a.ts`. The dashboard shows it.

### Why a turn failed

A failed task shows its reason on its card, on the [phone page](/docs/guides/phone/) and in the notice to a parent task. When the hook of an agent reports the failure, or the [session file of Codex](/docs/agents/codex/#a-turn-that-fails) does, the reason is the first of these:

- **A plan or rate limit**, with the time it resets when Natamux knows it.
- **The kind of error**, from Claude Code and Qwen Code. A known code shows in words: `authentication_failed` is **sign-in failed**, and `server_error` is **API server error or overload**. A code that Natamux does not know shows as the agent sent it.
- **The error message**, from OpenCode and Codex, or from Qwen Code when it does not know the kind. It is cut to one line of 200 characters, with known secrets removed.
- **Cursor reported an error**, from Cursor: its hook gives no cause. Read the terminal for more.

Without any of these, the card says **The agent failed.** Read the terminal for the cause. That is always so for Copilot.

### Resume after a plan limit

When a plan limit stopped the agent and Natamux knows the reset time, the stage card in the desktop app has a button such as **Resume after the reset, in 2h 10m**. Only Claude Code and Codex tell their reset time.

- One click plans one resume. The card then says when, with **Cancel**. Without a click, nothing starts by itself.
- A few minutes after the reset, Natamux ends the agent that waits in the terminal, starts it again on its session and asks it to go on.
- The plan stays when you restart Natamux. When Natamux is closed or the computer sleeps at the reset, the stage resumes soon after it is back.
- Several planned stages start one after the other, about a minute apart. They wait for a free slot when the project sets [`agents.maxRunningAgents`](/docs/reference/configuration/).
- When you use the terminal at that time, the resume waits: for an unsent text at most 10 minutes, then the text is lost. On macOS and Linux it also waits until another program you run there, such as an editor, ends.
- When you go on with the stage in another way first, the plan ends. When the agent hits the next limit, click again.

### How a hook finds its task

1. The `NATAMUX_TASK_ID` variable of the terminal, when it is set. Terminals that Natamux opens set it.
2. Otherwise, the task whose worktree holds the working directory of the agent.

`NATAMUX_TERMINAL` tells which stage of a group the agent works on.

## Hook setup for each agent

Natamux adds the hooks for one run of the agent. It does not change your own agent settings.

| Agent | How the hooks are added | Where | In git? |
|---|---|---|---|
| Claude Code | A hook file in the worktree. If that file is your own: `--settings <file>` on the command line, with hooks that post to the daemon over HTTP | `.claude/settings.local.json`, or `claude-code-settings.json` (`claude-code-settings-interrupt.json` from version 2.1.335 on) in the data folder | Kept out of git |
| Codex | `-c hooks.<Event>=...` for each hook event, and `--dangerously-bypass-hook-trust`. The same hooks are also in a project file, for a Codex you start by hand | The command line, and `.codex/config.toml` | Kept out of git |
| Gemini CLI | A settings file in the worktree. If that file is your own: the variable `GEMINI_CLI_SYSTEM_SETTINGS_PATH` points to a settings file | `.gemini/settings.json`, or `gemini-settings.json` in the data folder | Kept out of git |
| Copilot CLI | A hook file in the worktree | `.github/hooks/natamux.json` | Kept out of git |
| Cursor CLI | A hook file in the worktree | `.cursor/hooks.json` | Kept out of git |
| OpenCode | A plugin file in the worktree | `.opencode/plugins/natamux.js` | Kept out of git |
| Qwen Code | A hook file in the worktree | `.qwen/settings.json` | Kept out of git |
| Factory Droid | A hook file in the worktree | `.factory/hooks.json` | Kept out of git |

Notes:

- With `--settings`, Claude Code reads the token and the task id from its environment when it sends a hook.
- Every other hook runs `natamux hook <agent>` as a command. It reads the hook JSON from stdin and sends it to the daemon. It prints nothing, and it never makes the agent fail. If the daemon is down, it exits quietly. Outside a Natamux terminal it does nothing.
- Codex asks you to trust every hook it has not seen, and Natamux hooks change with the daemon. `--dangerously-bypass-hook-trust` skips that question for runs that Natamux starts.
- Natamux writes the hook file in the worktree and adds its path to the ignore list of your repository (`.git/info/exclude`). So git leaves the file out of your commits, unless you force it with `git add -f`.
- If the worktree already has a hook file at that path with any hook of your own, Natamux leaves it alone. The agent then runs without Natamux hooks. The terminal still works. Natamux updates the file only when every hook in it runs `natamux hook`. A file that git tracks is never changed.
- Copilot CLI also runs the hooks in `.claude/settings.local.json`. `natamux hook claude-code` does nothing unless Claude Code runs it (Claude Code sets `CLAUDECODE=1`), so a Copilot session never reports as Claude Code.

`natamux hooks claude-code` prints the Claude Code settings, for use in a setup that Natamux did not prepare. Do not add them in a task terminal: the worktree already has the hooks, and Claude Code would send each event twice.

### Which agents get a hook file

Each time a terminal opens, Natamux writes the hook files of the agents that are installed, so an agent you start by hand reports too. An agent counts as installed when one of these programs is found, on the `PATH` of the terminal or by its full path:

- Its default program. For Cursor, `agent` counts too.
- The program in its command variable, such as `NATAMUX_GEMINI_COMMAND`.
- The command of a [custom agent](/docs/agents/other-agents/) that is based on it.

Claude Code always gets its file. An agent that Natamux starts always gets its file at the start. An agent that you install later gets its file in the next new terminal when its folder is already on the `PATH`. When the installer adds a new folder to the `PATH`, restart Natamux first.

Another agent that is only a shell alias or function gets no hook file when you start it by hand. The same holds for a custom agent whose command starts with a variable, such as `X=1 my-qwen`, unless another program of the list is found. Natamux then follows it by its terminal only.

Natamux does not delete a hook file that is already there. You can delete the ones of agents you do not use.

## Folder trust

Most agents ask whether you trust a folder the first time they start in it. Each task has a new worktree, so Natamux marks it as trusted before it starts the agent.

| Agent | What Natamux does |
|---|---|
| Claude Code | Nothing. It does not ask in a Natamux worktree. |
| Codex | Passes `-c 'projects={"<worktree>"={trust_level="trusted"}}'` for this run. `~/.codex/config.toml` does not change. |
| Gemini CLI | Sets `GEMINI_CLI_TRUST_WORKSPACE=true` for this run. It matters only when you turned on folder trust. |
| Copilot CLI | Adds the worktree to `trustedFolders` in `~/.copilot/config.json` (or `$COPILOT_HOME`), unless the worktree or a parent is there. A missing or broken file is left alone. |
| Cursor CLI | Writes `~/.cursor/projects/<folder>/.workspace-trusted` (or under `$CURSOR_DATA_DIR`), the file it writes when you trust the folder. One that exists is left alone. |
| Muse Code | Passes `--trust-workspace` for this run. |
| Qwen Code | Nothing: folder trust is off by default. Its approval of project hooks is a separate question, skipped by `--approval-mode yolo`. |
| The others | Nothing. No trust question is documented. |

If a file cannot be written, the agent starts and asks as before. Natamux sets trust only in an approved repo. When it removes the worktree, it removes the Cursor and Copilot trust entries again.

## Launch failures

Natamux reads the terminal for 30 seconds after it types the launch line. If the shell prints that it cannot find the agent program (`command not found`, `not found`, `unknown command` or `is not recognized`), the task moves to `failed` with a message such as:

> The agent did not start: "zsh: command not found: claude". Install claude, or set NATAMUX_CLAUDE_COMMAND to its command, then start the agent again.

Fix the problem, then start the agent again.

If the agent program crashes later, its stage moves to `failed` with a reason such as `agent exited with code 1`. The activity list also shows the last lines of its terminal, and for a plan limit the time it resets.

An agent that you end yourself, with `/exit` or `Ctrl+C`, does not fail the stage. But a stage with no agent does not go on by itself, so it goes to `needs-input` within about two minutes. The same happens in these cases, and the task says which one it is:

- The agent never came up.
- The agent got its prompt, but its hooks told of no turn and its screen does not change. It may wait at a screen of its own, such as an update question. Only for Claude Code, Codex, Gemini CLI and OpenCode.
- The agent did not come back after a restart of Natamux, or Natamux cannot start it again.

Natamux does not end or restart anything here. Look at the terminal, then resume the stage.

### When the terminal is not free

Natamux types to an agent that runs: the prompt of a stage, failed checks, a message, the text of **Resume**. It never types into text you did not send, or into a dialog of the agent, as the `Enter` after it would send your text or pick an answer.

- **Resume** and **Send back** do nothing then, and say why. Send or clear your text (`Ctrl+U`), or answer the dialog, then click again.
- A prompt that Natamux types by itself, such as the one of the next stage, waits. After a minute the task goes to **Needs input** and says why. Free the terminal, then click **Resume**: the agent gets that prompt.

### A turn cut off by a restart

Quitting or updating Natamux stops the agents. When you open it again, an agent goes on with its conversation, but not with the turn it was in. Its stage goes to `needs-input`, and the task says that the turn was cut.

Click **Resume**. Natamux then tells the agent to check whether its last action completed, and to go on. When the agent waited for background work, such as a test run, the message says that this work is gone. If the agent still loads, the message waits up to 30 seconds. You can also type to the agent yourself: when you press `Enter` in its terminal after the click, Natamux does not send its message.

When two stages run at the same time, both can be cut. Click **Resume** on the card of each stage in the **Progress** view.

Natamux sends nothing without your click: for an agent that does not report `Esc`, a turn that you stopped just before the restart looks the same as one that was cut.

## The last line of a turn

When Claude Code or Codex ends its turn without `natamux done` and without a question, the **Activity** list of the task shows the last line it wrote: "Agent finished its turn: The staging config is missing, so step 3 is left." So you know why the task is idle before you open its terminal. In a parallel step, each agent has its own line.

Natamux keeps this one line, up to 200 characters, in the event log of the task. It masks the password of a URL and tokens it knows, as in its own logs. While the names of a project are blurred, the list leaves the line out. It is not in notifications.

## Agents without hooks

You can use any command line agent in a task terminal. Without hooks, Natamux has less to go on. Two fallbacks help:

- **The terminal bell.** Many tools ring the bell when they wait for you. A `running` task whose agent has no hooks that report waiting becomes `needs-input` when the bell rings. This applies to Copilot CLI, Cursor CLI, Qwen Code, Factory Droid, the eight terminal agents (Amp, Kimi, Goose, Aider, Crush, Cline, Kiro, Muse Code) and unknown agents. Natamux ignores a bell in the first 15 seconds after the launch, because some agents ring it at start. Agents with hooks that report a wait (Claude Code, Codex, Gemini CLI, OpenCode) do not use the bell. Qwen Code runs its project hooks only after you approve them, so the bell still counts for it.
- **Commands the agent can run.** Tell the agent to run these in its terminal:

| Command | Effect |
|---|---|
| `natamux ask "question"` | The task becomes `needs-input`. |
| `natamux done` | The stage is done, and the checks run. |

```bash
natamux ask "Which database should I use?"
natamux done
```

Both read the task from `NATAMUX_TASK_ID`. Use `--task` and `--stage` if you run them outside a task terminal or inside a group.

Natamux also treats terminal output as a sign of life, so a running task is not marked quiet while the agent prints.

## Related

- [Tasks](/docs/concepts/tasks/): the states that hooks move
- [Stages](/docs/concepts/stages/): `natamux done` and the checks
- [Mix agents in one task](/docs/guides/mix-agents/): an agent per stage
- [Agents](/docs/agents/claude-code/): one page for each agent
