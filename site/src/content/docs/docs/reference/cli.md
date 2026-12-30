---
title: CLI reference
description: Every natamux command and option, with exit codes and environment variables.
sidebar:
  order: 1
---

The command is `natamux`. The short name `nmx` is the same program.

```text
natamux <command> [options]
nmx <command> [options]
```

Run `natamux help`, `natamux --help` or `natamux -h` to print the usage text.

Task ids look like `T-42`. Inside a Natamux terminal, the token, the daemon address and the task are already set. There the token is the task's own: it reaches only that task, so the gate commands (`stage approve`, `stage skip`, `stage pass`) and commands on another task get 403. Run them in the app, or in a terminal outside a task. Outside one, the command finds the running desktop app by its saved token and port. In Strict mode, or for another daemon, set `NATAMUX_TOKEN` (and `NATAMUX_URL` when the daemon is not on port 4317). See [Use the natamux command in your own shell](/docs/getting-started/install/#use-the-natamux-command-in-your-own-shell) and [Environment](#environment).

## Commands

| Command | What it does |
|---|---|
| `task create <title>` | Create a draft task |
| `task list` | List tasks, newest update first |
| `task search <text>` | Find a task by a line of its title, notes, summary or stage files |
| `task show [id]` | Show one task |
| `task edit <id>` | Change the title, notes, priority, labels or dependencies |
| `task link <id>` | Link the task to its issue or ticket |
| `task tell <id> <text>` | Queue a message for the agent of a subtask, typed at its next idle. `--all` in place of the id: every open subtask |
| `task cancel <id>` | Cancel a subtask |
| `task back <id> <text>` | For the agent of a parent: send a done subtask back to the stage `--to`, with what to change |
| `agent start <id>` | Start an agent in the task's terminal |
| `ask <question>` | For an agent: say the task waits for you |
| `ask --to parent <question>` | For the agent of a subtask: ask the parent task instead of you |
| `reply <question id> <answer>` | Answer a subtask's question, such as `T-0512/q3`. `--to-owner` in place of the answer: pass it on to you |
| `done` | For an agent: say the stage is done, so the daemon checks it |
| `stage <command> <id>` | `approve`, `back`, `skip`, `pass`, `fail` or `start` the task's stage |
| `stage workflow <id> on\|off` | Run a stage as a workflow the next time it starts (needs `--stage`) |
| `stage ci <id> on\|off` | Check a stage on CI before it passes (needs `--stage`) |
| `stage ci-approve <stage>` | Approve the exact tree a Strict CI push sends (needs `--task` and `--tree`) |
| `event <id> <type>` | Send an event to a task |
| `events <id>` | Show the event log of a task |
| `workspace create <id>` | Create a git worktree and a branch for a task |
| `workspace remove <id>` | Remove the worktree of a task (needs `--yes`) |
| `repo trust <repo>` | Show the commands a project runs, or approve them (`--approve`) |
| `repo verify-launch` | For a Strict launch script: check the worktree is still the approved one (needs `--task` and `--digest`) |
| `security` | Show whether Strict mode is on and what each of its keys blocks |
| `mobile` | Turn the phone page on or off, make a pairing code, list and revoke paired phones |
| `support-bundle` | Save a support bundle for a bug report, with no task text |
| `purge-data` | Remove task data, logs and the token from this machine; worktrees stay |
| `hooks claude-code` | Print Claude Code settings that report a task's progress |
| `hooks opencode\|qwen\|droid` | Print the hook file Natamux writes into a task's worktree (`.opencode/plugins/natamux.js`, `.qwen/settings.json`, `.factory/hooks.json`) |
| `hook <agent> [event]` | For an agent's hook: send the JSON on stdin to the daemon |
| `skill [topic]` | For an agent: print how Natamux works |
| `help` | Show the help |

## Options

| Option | Used by | Meaning |
|---|---|---|
| `--title <text>` | `task edit` | New title |
| `--description <text>` | `task create`, `task edit` | Notes |
| `--priority <name>` | `task create`, `task edit` | `low`, `normal`, `high` or `urgent` |
| `--label <name>` | `task create`, `task edit` | A label, normalised to lower case. Up to 10 labels of up to 24 characters. Repeat for more. `task edit` keeps labels the task already has, even over these limits |
| `--agent <name>` | `task create`, `agent start` | The agent that works on the task, or the agent to start (default for `agent start`: the agent the task has, else `claude-code`; for `task create --start` with `--parent`: the parent's agent) |
| `--model <name>` | `task create` | The model of the task's agent, such as `opus`, passed to it as `--model`. A stage with another agent, or whose `args` name a model, keeps its own, and the command names those stages. See [Models](/docs/reference/http-api/#models) |
| `--depends-on <id>` | `task create`, `task edit` | A task that must finish first. Repeat for more |
| `--parent <id>` | `task create` | Make the task a subtask of this task. A subtask cannot have subtasks, and a task has at most 5 open subtasks ([`agents.maxOpenSubtasks`](/docs/reference/configuration/#agents)). Without `--repo`, it is in the project of the parent |
| `--parent <id>` | `task list` | Only the subtasks of this task, with their stage, summary and the ids of their unanswered questions |
| `--start` | `task create` | Make the task's workspace and start its agent at once. A subtask starts from the parent's branch. Without `--parent`, `--agent` is required. If the start fails, the task stays and the error says how to start it |
| `--stages <ids>` | `task create` | Only these steps of the project, in project order, such as `implement,agent-review` in the default pipeline. A group or branch id takes the whole group or branch. The id of a stage inside a group or branch takes only that stage |
| `--all` | `task tell` | Every open subtask of the task of this terminal, or of `--parent` |
| `--key <text>` | `task create --parent` | A name of your own for the subtask, 1 to 100 characters. While that subtask is open, the same call again gives it back and makes no second one. Another title with that key is refused |
| `--context <source>` | `task create` | Where the context comes from: `manual`, `github-issue`, `skill` or `mcp`, as `source` or `source:ref`, such as `github-issue:42` |
| `--repo <id>` | `task create` | The project of the task. Default: the project of the `NATAMUX_TASK_ID` task, or the only project |
| `--attach <path>` | `task create` | A file for the agents to read, such as a document or a screenshot. Repeat for more. At most 20 files, 20 MB each and 50 MB together |
| `--prompt <text>` | `agent start` | First prompt. Default: the task title and notes. When the task has an agent already, that agent gets it (see [agent start](#agent-start)) |
| `--task <id>` | `ask`, `done` | The task. Default: `NATAMUX_TASK_ID` |
| `--task <id>` | `repo trust`, `repo verify-launch`, `stage ci-approve` | The task whose worktree is read (`repo trust`: optional; the other two: required) |
| `--stage <id>` | `stage`, `done`, `ask` | The stage, when two run side by side. For `stage workflow` and `stage ci`: the stage to change |
| `--tree <id>` | `stage ci-approve` | The tree id shown in the approval |
| `--to <id>` | `stage back` | The stage to go back to. Default: the last agent stage |
| `--to <id>` | `task back` | The agent stage to go back to. Required |
| `--to parent` | `ask` | Ask the parent task, not you. `parent` is the only value |
| `--escalate` | `ask --to parent` | Also ask you at once: the subtask goes to needs input |
| `--to-owner` | `reply` | In place of an answer: only you can decide, so the question comes to you now |
| `--summary <text>` | `done` | What the stage did, found and left. Cut at 600 characters, with a note. Shown in the task details, `task show`, the phone page, the parent's notice line and the parent's `context.md`. **Create PR** uses it as the pull request body |
| `--reason <text>` | `stage back`, `stage fail` | Why, for the agent and the log |
| `--issue <key>` | `task link` | The issue or ticket, such as `#42` or `ABC-123` |
| `--url <address>` | `task link` | Its address |
| `--provider <name>` | `task link` | `github`, `jira` and so on. Default: `github` when the address contains `github.com`, else `tracker` |
| `--state <state>` | `task list` | Only tasks in this state: `draft`, `ready`, `running`, `idle`, `needs-input`, `review`, `blocked`, `failed`, `done`, `cancelled` |
| `--limit <n>` | `task search` | How many lines to print, 1 to 100. Default: 20 |
| `--source <name>` | `event` | `agent`, `human`, `git`, `ci` or `system`. Default: `human`. In a task terminal the daemon records `agent`, whatever you pass |
| `--payload <json>` | `event` | A JSON object sent with the event |
| `--base <branch>` | `workspace create`, `agent start` | Start the new workspace from this local branch. Default: the default branch of the repository, such as `main`. Natamux fetches the base first (see [Base branch](/docs/concepts/workspaces/#base-branch)) |
| `--branch <name>` | `workspace create`, `agent start` | Name the branch of the new workspace. A local branch of that name is checked out, `--base` is ignored. A branch only on `origin` becomes a local branch that tracks it. See [Branch name](/docs/concepts/workspaces/#branch-name) |
| `--yes` | `workspace remove`, `purge-data` | Confirm the removal. `workspace remove` deletes the worktree folder; `purge-data` deletes the data |
| `--delete-branch` | `workspace remove` | Also delete the branch, when it is merged |
| `--approve <hash>` | `repo trust` | Approve the commands with this hash, as the list printed it |
| `--digest <hash>` | `repo verify-launch` | The digest the launch was approved with |
| `--out <file>` | `support-bundle` | Where to save the bundle. Default: `natamux-support-bundle.json` |
| `--json` | most commands | Print JSON instead of text |
| `-h`, `--help` | all | Show the help |

## task

```sh
natamux task create "Fix the login bug" --priority high --label bug
natamux task create "Add export" --depends-on T-41 --context github-issue:42
natamux task create "Update the docs" --repo my-app
natamux task create "Part A" --parent T-42
natamux task create "Part B" --parent T-42 --start --stages context,implement,agent-review
natamux task create "ABC-12: Fix the login bug"
natamux task list --state running
natamux task list --parent T-42
natamux task search "daemon restart"
natamux task show T-42
natamux task edit T-42 --title "Fix the login redirect" --label auth
natamux task link T-42 --issue ABC-123 --url https://example.com/browse/ABC-123
natamux task tell T-43 'The API field is now userId.'
natamux task tell --all 'Rebase on the parent branch.'
natamux task cancel T-43
natamux task back T-43 'Add tests for the empty list.' --to implement
```

- `task create` needs a title. All words after `create` form the title.
- Put text that has backticks or `$` in single quotes: in double quotes, the shell runs text in backticks as a command before `natamux` sees it. Write an apostrophe as `'\''` (in PowerShell as `''`). `cmd.exe` knows only double quotes.
- `--stages` errors name the stages of the project, with the stages of a group or branch in brackets:

  ```text
  Unknown stage "x". Stages of this project: context, spec, build (test-spec, implement), review, release.
  Stage "x" is off in this project. Stages of this project: context, spec, build (test-spec, implement), review, release.
  Stages must keep the project order: context, spec, build (test-spec, implement), review, release.
  ```

- `task create --model` prints one more line when a stage does not get the model, for example `The model opus is not used in these stages: implement. A stage's own model or agent wins, and some agents take no --model.` With `--json`, that line goes to standard error.
- `task create --parent` run from the parent's terminal prints one more line: `Notices for <subtask> come to this terminal. Run natamux done only after your subtasks are done or cancelled.` With `--start`, it also says to end the turn after the last start.
- `task create --start` in a task's terminal first checks the security mode. In Strict mode without the `subtask.start` grant it makes nothing.
- `task create --start` of a task that depends on one that is not done exits with 0 and prints, for example, `T-0513 waits for T-0512 to be done. It starts by itself then.`
- `task create --start` and `agent start` of a workspace whose setup script still runs print, for example, `codex starts in the terminal of T-0513 when the setup script is done.`
- `task cancel` of a subtask that other open tasks depend on also prints, for example, `T-0514 waits for T-0513 and will not start: cancel it and create it again without T-0513.` For a task that started already: `T-0514 already started and goes on with the commits it has of T-0513.` An agent hears only of subtasks of the same parent. With `--json`, that line is the `next` field.
- `task tell` and `task cancel` are for an open subtask, from the agent of its parent or from you. A message has at most 4000 characters. The answer `Queued for T-43. Typed at the next idle of its agent.` says that the message is stored, not that the agent read it. In Strict mode, an agent needs the grants `subtask.tell` and `subtask.cancel`. See [Steer a subtask](/docs/guides/delegation/#steer-a-subtask).
- `task back` is for a done subtask, from the agent of its parent only: you get 403. It answers, for example, `Sent T-43 back to implement. A notice comes when it is done again.` The text has at most 4000 characters. It is refused when the pull request of the subtask is merged, its workspace is removed, a task it depends on is not done, the parent has no place for one more open subtask, or `agents.maxSendBacks` is reached. In Strict mode, the agent needs the grant `subtask.back`.
- With `--key`, a subtask that was already started is not started again: the command prints its state.
- Without `--repo`, `task create` uses the project of the task in `NATAMUX_TASK_ID`. Outside a task terminal it uses the only project. With more than one project, it fails and lists the project ids.
- `task edit` needs at least one of `--title`, `--description`, `--priority`, `--label` or `--depends-on`.
- `task show` without an id shows the task of this terminal (`NATAMUX_TASK_ID`). A subtask shows its **Parent**, and a parent ends with a **Subtasks** table: the same as `task list --parent`.
- `task search` looks in the title, the notes, the summary and the stage files (such as `spec.md`) of every task, also done ones. The words must stand next to each other on one line; case does not count. It prints the first such line of each place, the task with the newest update first. It skips binary files, files over 1 MB and attachments, and does not read events or the talk with an agent.
- `task search` is for you. In a task terminal it gets 403: an agent does not read other tasks.
- `task link` needs `--issue` and `--url`.

## agent start

```sh
natamux agent start T-42
natamux agent start T-42 --agent codex --prompt "Add tests for the parser"
natamux agent start T-42 --base develop
```

The agent is one of `claude-code`, `codex`, `gemini`, `copilot`, `cursor`, `opencode`, `qwen`, `droid`, `amp`, `kimi`, `goose`, `aider`, `crush`, `cline`, `kiro` or `muse`. If the task has no workspace, `agent start` creates one first, from `--base` when you give it.

Without `--agent`, the task goes on with the agent it has. On a stage that failed, is idle or needs input, another `--agent` takes over: the agent before it ends, and the new one starts in the same worktree with the prompt of the stage. A `--prompt` waits for the first idle of the new agent, and then only one stage of a group changes its agent. See [Agents and hooks](/docs/concepts/agents-and-hooks/).

A task that has an agent already gets no second one. Its agent gets the `--prompt`, and never in the middle of a turn, in an open question or in text you did not send:

| The agent | What happens with your prompt |
|---|---|
| is idle, or its stage failed | It is typed at once |
| works, still starts, or you typed in its terminal in the last 3 seconds or left unsent text there | It is queued. The command prints `Queued for T-42. Typed at the next idle of its agent.`, and the agent reads `Message from the owner: …` |
| waits for your answer | It is refused. Answer first, or resume the stage |
| is [paused](/docs/guides/terminal/#an-idle-agent-pauses) | It goes on with its conversation, with your prompt |
| works, and is one that Natamux follows only by its terminal, such as Aider or Amp | It is refused, as Natamux cannot tell when that agent is idle. Type it in the terminal |

When the task had no workspace, or another `--agent` takes over a stage that stopped, the stage starts with its own prompt, and yours is typed after that turn: `Started codex in the terminal of T-42. Your prompt is typed at its next idle.` When a start waited for the setup script and its prompt is refused after that, the activity list says why and keeps the prompt.

A failed stage never gets an idle by itself, so a prompt for it is refused too while its terminal has unsent text. When it failed at a plan limit and Claude Code shows its menu, the agent starts again on its session with your prompt. The prompt that an agent gives to its subtask is always queued, like `task tell`, unless the subtask failed or its agent is paused. An agent cannot start one in a finished subtask: it sends a done one back with `natamux task back`, and makes a new subtask for a cancelled one.

## ask and done

Run these from an agent, inside a task's terminal.

```sh
natamux ask 'Keep the old CSV columns, or drop them?'
natamux done
natamux done --stage implement
natamux done --summary 'Added the retry flag. Docs left for the parent.'
```

- `ask` sends an `agent.asked` event with your question. The task moves to needs input.
- `done` reports that the stage is done. The daemon then runs the stage's checks.
- Without `--task`, the task comes from `NATAMUX_TASK_ID`. If neither is set, the command exits with code 2.

### Ask the parent task

The agent of a subtask can ask the agent of its parent task instead of you:

```sh
natamux ask --to parent 'Which API should the client use?'
natamux ask --to parent --escalate 'Delete the old table?'
natamux reply T-0512/q3 'Use the REST API.'
natamux reply T-0512/q3 --to-owner
```

- `ask --to parent` prints the question id, such as `T-0512/q3`, and tells the agent to end its turn. The subtask does not wait for you, so it stays out of **Needs me**. When the parent does not get the question at once, a second line says why, such as `Not typed into T-0500 yet: the agent is working.`
- The question comes to you (the subtask moves to needs input) when:
  - you pass `--escalate`;
  - the parent's agent passes it on with `reply --to-owner`;
  - the parent task is done or cancelled;
  - the parent has no agent, and none can come back in its terminal;
  - the parent's agent goes away later, for example after a crash, and is still gone a minute later;
  - no answer comes within `agents.askParentMinutes` (default 15, see [Configuration](/docs/reference/configuration/#agents)).
- `reply` answers from the parent's agent or from you, and prints `Answered T-0512/q3. Sent; typed at its next idle.` The first answer wins: a later `reply` sends nothing and says who answered. When you answer, the parent's agent is told. Typing the answer in the subtask's terminal also counts, once the question came to you.
- `reply --to-owner` prints `T-0512/q3 went to the owner.` The parent gets no notice that the subtask waits for you, as it passed the question on itself. Your answer goes to the subtask. After an answer, the command sends nothing and says who answered.
- A task without a parent cannot ask one: use `natamux ask`.
- For the lines the parent and the subtask get, see [Delegate work to subtasks](/docs/guides/delegation/#ask-the-parent).

## stage

```sh
natamux stage approve T-42
natamux stage back T-42 --to spec --reason "The spec misses the error case"
natamux stage fail T-42 --reason "Tests do not pass"
```

`back` goes to the stage named with `--to`. It cannot be used with `--stage`. See [Stages](/docs/concepts/stages/).

`skip` skips the current stage. Marking a stage that the task has not reached yet, so it is skipped when the task gets there (**Skip** and **Will be skipped** in the dashboard), is not a command. Use the dashboard or `PUT /tasks/:id/skip` in the [HTTP API](/docs/reference/http-api/#main-endpoints). The API action `reopen` has no command either. `back` is the command that sends a task to an earlier stage.

```sh
natamux stage workflow T-42 on --stage implement
natamux stage workflow T-42 off --stage implement
```

`workflow` chooses whether a stage runs as a workflow the next time it starts. The project settings must offer it on the stage, and the agent of the task must be Claude Code. Turning it off always works. See [Run a stage as a workflow](/docs/concepts/stages/#run-a-stage-as-a-workflow).

```sh
natamux stage ci T-42 on --stage implement
```

`ci` chooses whether a stage waits for CI before it passes: Natamux pushes the work to `natamux-ci/<branch>` and waits for its runs. The project settings must offer it on the stage. See [Check a stage on CI](/docs/concepts/stages/#check-a-stage-on-ci).

```sh
natamux stage ci-approve implement --task T-42 --tree 4b825dc6
```

`ci-approve` approves a CI push under Strict `ciPush: approved-snapshot`. Give the tree id from the `stage.ci-approval-needed` event; if the work changed, the daemon refuses the old id, and it refuses once the task is done or cancelled. Only a person can approve: the agent token of a task gets 403.

## event and events

```sh
natamux event T-42 agent.asked --source agent --payload '{"question":"Which database?"}'
natamux events T-42
```

Event types you can send:

`task.readied`, `task.blocked`, `task.unblocked`, `task.retried`, `task.cancelled`, `agent.started`, `agent.asked`, `agent.resumed`, `agent.finished`, `agent.failed`, `review.approved`, `review.changes-requested`, `state.overridden`, `pr.merged`, `stage.started`, `stage.reported`, `stage.check-failed`, `stage.checked`, `stage.approved`, `stage.passed`, `stage.failed`, `stage.reopened`, `stage.skipped`, `agent.waiting`, `agent.stopped`.

With the agent token in a task terminal, `stage.started`, `stage.checked`, `stage.reopened` and `pr.merged` are refused: only the daemon sends them. The daemon records the other event types itself. An event that does not fit the task's state is logged as not accepted, and the task does not change.

## workspace

```sh
natamux workspace create T-42 --base main
natamux workspace remove T-42 --yes --delete-branch
```

`workspace remove` deletes the worktree folder, so it needs `--yes`. The daemon refuses with a conflict error, such as `T-42 has 3 changes that are not committed. Commit or discard them first`, when the worktree has changes that are not committed. The command has no option to discard them: commit or discard the changes, or use `DELETE /tasks/:id/workspace?force=true` (see the [HTTP API](/docs/reference/http-api/#main-endpoints)). `--delete-branch` deletes the branch only when it is merged. A project's [cleanup script](/docs/concepts/workspaces/#cleanup-script) runs first. The first time it fails, the command prints its last lines and the workspace stays; run the command again to remove it anyway. A task that works in the project folder (main checkout) is only detached: its terminals end, and the folder, its changes and its branch stay.

## repo trust

```sh
natamux repo trust my-app
natamux repo trust my-app --approve 3f1c…
```

A project's commands (stage checks, command stages, path conditions, stage `args`, the setup script and the cleanup script) run only after you approve them. See [Approve the project's commands](/docs/guides/project-settings/#approve-the-projects-commands).

- Without `--approve`, it prints each command with where it comes from, the setup and cleanup scripts, and the hash. A project you never approved gets the line `my-app is not trusted yet: Natamux asks once per project.` In Personal mode the approval also covers later changes of the project; Strict mode asks again.
- With `--approve <hash>`, it approves them. The daemon refuses a hash that is no longer current: the commands changed since you read them, so read them again.
- `--task <id>` reads that task's worktree instead of the project folder.
- It needs the daemon's own token. The token of a task terminal gets 403.

`repo verify-launch --task T-42 --digest <hash>` is for the launch script of a Strict task, right before the agent starts. It exits 0 when the worktree still has the approved digest and 1 when anything changed. It prints nothing on success.

## security

```sh
natamux security
natamux security --json
```

Prints the security mode (Personal or Strict), the warning when `security.json` changed outside Natamux, each Strict key with its value and what it blocks, and how task shells are isolated in this daemon run (`GET /security`). It only reads: change the settings in the app, Settings > Security. Any token may run it, also the token of a task terminal. See [Strict mode](/docs/reference/configuration/#strict-mode-securityjson).

## mobile

```sh
natamux mobile
natamux mobile on [--port 4318] [--host mac.tail1234.ts.net]...
natamux mobile off
natamux mobile pair
natamux mobile devices
natamux mobile revoke <id>
```

Controls the phone page the daemon serves on `127.0.0.1` (off by default). `natamux mobile` alone shows on or off, the port, the allowed host names and the number of paired phones. `on` starts the listener at once, `off` stops it. `pair` prints a one-use code and when it ends (5 minutes). `devices` lists the paired phones, `revoke` removes one. Add `--json` to any of them. In Strict mode `on` is refused. It needs the daemon's own token, so run it in a terminal outside a task: the token of a task terminal gets 403. **Settings → Phone** in the desktop app does the same with no terminal. See the [phone guide](/docs/guides/phone/).

## support-bundle

```sh
natamux support-bundle
natamux support-bundle --out ~/Desktop/natamux.json
```

Saves the support bundle (`GET /support-bundle`) to `natamux-support-bundle.json`, or the `--out` file, readable only by you. It holds the versions, OS, uptime, the security state, the number of tasks in each state and the last 200 daemon log lines with secrets masked and typed input left out (only for the app's own daemon, not one you start by hand). It holds no task text, events or environment. Read it before you send it. The token of a task terminal gets 403.

## purge-data

```sh
natamux purge-data
natamux purge-data --yes
```

Removes Natamux's task data from this machine: the task files, events, screens and attachments, the index, the logs, the launch scripts, the sandbox folders, and the app's token and port files. Worktrees and settings stay. Without `--yes` it lists what it would remove. It refuses while a worktree in the data folder has uncommitted or untracked files (and lists them), while the app's daemon runs, in a task's terminal, and when the data folder is not an absolute path or holds no `index.sqlite`. It needs no token. Running it again changes nothing. See the [data inventory](https://github.com/lenhatthanh20/natamux/blob/main/docs/data-inventory.md).

## skill

```sh
natamux skill
natamux skill config
```

Prints a page about Natamux for the agent that runs it. Without a topic: how to work on a task, and the list of topics. The topics are `subtasks`, `stages`, `config`, `app`, `github`, `phone`, `security` and `troubleshooting`. The pages come with the app, so they fit its version. The command needs no token and does not call the daemon. Every stage prompt names it, so any agent can use it with nothing to install. See [The Natamux skill](/docs/guides/command-line/#the-natamux-skill).

## hooks and hook

```sh
claude --settings "$(natamux hooks claude-code)"
natamux hook codex
natamux hook copilot agentStop
```

- `hooks opencode`, `hooks qwen` and `hooks droid` print the hook file that Natamux writes into a task's worktree when the agent is [installed](/docs/concepts/agents-and-hooks/#which-agents-get-a-hook-file), to use in a folder of your own. They need no token and do not call the daemon.
- `hooks claude-code` prints settings JSON. It needs no token and does not call the daemon. Use it only outside a task terminal, or when the worktree's `.claude/settings.local.json` is your own: a task terminal already has the hooks, and both would send each event twice.
- `hook <agent> [event]` is for an agent's own hook. It reads JSON on stdin and posts it to the daemon. It prints nothing (`{}` for `cursor` and `gemini`), always exits 0, and does nothing without `NATAMUX_TOKEN`. Even a usage mistake exits 0, because agents treat exit code 2 as "block this action". See [Other agents](/docs/agents/other-agents/).

## JSON output

Add `--json` to print JSON. Tasks come as task objects, `task list` as an array (with `--parent`, each task also has `openQuestions`, and `questionsWithUser` with the ones that the parent passed on to you), `task search` as `{ hits, more }`, `events` as an array of stored events, `event` and `ask` as `{ task, accepted }`, `workspace remove` as `{ task, branchDeleted }`. `task create --parent` and `reply` add a `next` field when there is a next step for the agent.

```sh
natamux task list --json
```

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Done |
| 1 | The request failed, or Natamux is not running. The error is on stderr |
| 2 | The command line is wrong, a task id is missing, or there is no token to use |

## Environment

| Variable | Meaning |
|---|---|
| `NATAMUX_TOKEN` | The daemon's token. Default: the saved token of the desktop app. The command first checks that the daemon at the address owns that token, then sends it. The default is not used in Strict mode, when `NATAMUX_TASK_ID` is set, or when `NATAMUX_URL` is not a loopback address: the command then exits with code 2. `hook` and `statusline` never use it and do nothing without the variable. `hooks`, `purge-data`, `skill` and `help` need no token. In a task terminal it is the task's own token |
| `NATAMUX_URL` | The daemon's address. Default: the port the desktop app saved when `NATAMUX_TOKEN` is not set, else `http://127.0.0.1:4317`. It must start with `http://`, else the command stops |
| `NATAMUX_TASK_ID` | The task of this terminal. Used by `ask`, `done`, `task show`, `task create` (for its project) and hooks. Natamux terminals set it |
| `NATAMUX_TERMINAL` | The terminal of the task. Tells the daemon which stage `done` is about. Natamux terminals set it |
| `NATAMUX_STAGE_TICKET` | Set by the script of a command stage, so its `stage pass` gets through once. `stage pass` and `stage fail` send it in the `X-Natamux-Stage-Ticket` header |
| `NATAMUX_DEBUG` | `natamux hook` only. Any value prints problems to stderr |

See [Environment variables](/docs/reference/environment-variables/) for the daemon's variables.
