---
title: Tasks
description: What a task is in Natamux, the states it moves through, and where Natamux stores it.
sidebar:
  order: 1
---

A task is one unit of work for one agent. It has a title, notes, a state, and a place in a pipeline of [stages](/docs/concepts/stages/). Most tasks also have a [workspace](/docs/concepts/workspaces/): by default a git worktree and branch of their own, or the project folder itself when **Create a worktree** is off.

Task ids look like `T-0001`. The number grows by one for each new task.

To choose the id yourself, start the title with it: `ABC-12: Fix the login bug` or `ABC-12 Fix the login bug` makes task `ABC-12` with the title `Fix the login bug`. The id is letters, a dash and a number, and is saved in upper case. It must not be used by another task.

## Task fields

| Field | Meaning |
|---|---|
| `title` | Short name, 1 to 400 characters. |
| `description` | Notes, in Markdown. They become the first prompt and the task context. |
| `state` | Where the task is now. See [States](#states). |
| `priority` | `low`, `normal` (default), `high` or `urgent`. |
| `labels` | Short tags. Up to 10, each up to 24 characters. |
| `agent` | The agent that works on the task, such as `claude-code`. Empty until one is chosen. |
| `branch`, `workspace` | The git branch and folder of the task: its worktree, or the project folder. Empty until a workspace exists. |
| `pr`, `prStatus` | The pull request of the task, and its state: open, draft, merged or closed, the checks, a conflict with the base branch, the review decision and the newest commit. |
| `dependsOn` | Ids of tasks that must be done first. |
| `parentId` | The task this one is a part of. |
| `repo` | The repository the task belongs to. Empty means the repository with the id `default`. |
| `stage`, `stages`, `lanes` | The current stage, the stages of the task, and the state of each stage that runs side by side. |
| `context`, `issue` | Where the task context comes from, and the issue or ticket that tracks the task. |
| `createdAt`, `updatedAt` | Timestamps. |

## States

A task is always in one of ten states. When the task has stages, the state describes the current stage. A task that moves from Spec to Plan goes back to `ready` or `review` at the start of the new stage.

| State | Meaning | How a task gets there |
|---|---|---|
| `draft` | Created, not started. | You create a task. |
| `ready` | The stage is waiting to start. | You mark a draft ready. A stage starts and waits for its agent, a workspace, or the tasks it depends on. You unblock or retry a task. |
| `running` | An agent or command works on the stage. | The stage starts. You type a prompt to the agent. A task that waited for you gets going again. |
| `idle` | The agent ended its turn and asked nothing. It does not need you. | The agent ends its turn without running `natamux done`. |
| `needs-input` | The agent waits for you. | The agent asks a question or a permission. The checks of the stage failed on the last try. A terminal bell rings from an agent without hooks. |
| `review` | The stage waits for your approval. | A stage with a manual gate passed its checks. A review or manual stage starts. |
| `blocked` | You paused the task. | You block a `ready` or `running` task. |
| `failed` | The stage failed. | The agent reports a failure. The agent program is not found. A stage command exits with an error. |
| `done` | The task is finished. | The last stage finishes, or the pull request is merged. |
| `cancelled` | You stopped the task. In a group of stages that run side by side, each stage that is not done is cancelled too. | You cancel it from any state except `done` and `cancelled`. |

`done` and `cancelled` are final: a finished task does not move again by itself. Only the agent of a parent task can [send its done subtask back](/docs/guides/delegation/#steer-a-subtask) to a stage. When a task ends, Natamux keeps the last screen of each terminal, then closes them, except one where a program such as a dev server still runs. Its workspace stays until you remove it, see [When a task is finished](/docs/guides/dashboard/#when-a-task-is-finished).

Each state has its own icon in the dashboard. See [Status icons](/docs/guides/status-icons/).

### How states change

```text
draft ──► ready ──► running ──► review ──► done
            ▲  │      │  ▲        │
            │  │      │  │        └──► (next stage, or running again
            │  │      ▼  │             when you send it back)
            │  │   idle, needs-input
            │  │
            │  └──► blocked ──► ready
            │
          failed ◄── running          (retry: failed ──► ready)

Any state that is not final ──► cancelled
```

Common moves:

- `draft` to `ready` to `running`: you start a stage, or the first prompt reaches the agent.
- `running` to `idle`: the agent ended its turn without a question. Type in its terminal to go on.
- `running` or `idle` to `needs-input`: the agent needs you.
- `idle` or `needs-input` to `running`: you answer or type a new prompt, or the agent continues by itself.
- `running` to `review`: the agent runs `natamux done`, the checks pass, and the gate is manual.
- `review` to the next stage: you approve.
- `review` to `running`: you send the task back to an earlier stage.
- `failed` to `ready`: you retry.
- `blocked` to `ready`: you unblock.

With an automatic gate, a stage that passes its checks goes straight to the next stage. See [Stages](/docs/concepts/stages/).

:::note
Natamux ignores an event that does not fit the current state. For example, a hook that reports a finished turn does nothing for a task that is `blocked`.
:::

## Priorities

Every task has a priority: `low`, `normal`, `high` or `urgent`. The default is `normal`. Set it when you create a task or change it later.

```bash
natamux task create "Fix login redirect" --priority high
natamux task edit T-0001 --priority urgent
```

## Labels

Labels are short tags. Repeat `--label` for more than one.

- Natamux trims a label, turns it to lower case and joins inner spaces into one. `  Bug Fix ` becomes `bug fix`.
- It drops empty and repeated labels and keeps the order you gave.
- A label has at most 24 characters. A task has at most 10 labels. Over a limit, the request fails with a validation error (400) and nothing is saved.
- Labels that are already stored are not changed. They show in the normal form.

You can also add labels in the **Add task** dialog (the **Labels** field) and change them on a task with **Labels…** in its right-click menu. See [Labels in the dashboard](/docs/guides/dashboard/#labels).

Each label has a colour. The colour comes from, in this order:

1. The colour you picked for that label.
2. A fixed colour for `implement` (gold) and `review` (silver).
3. One of 13 colours chosen from the name. The same name always gets the same colour.

Fan-out labels (`tries-…`) are always grey.

```bash
natamux task create "Fix login redirect" --label bug --label auth
natamux task edit T-0001 --label bug
```

`task edit --label` replaces the whole list. Search on the dashboard also matches labels. [Fan-out](/docs/guides/fan-out/) adds a label such as `tries-t-0001` to the original task and its copies.

## Dependencies

A task can depend on other tasks. It waits until every task it depends on is `done`.

```bash
natamux task create "Add profile page" --depends-on T-0004 --depends-on T-0005
natamux task edit T-0006 --depends-on T-0004
```

How waiting works:

- The stage of a waiting task stays `ready`. Its agent does not start.
- When the last task it depends on is done, Natamux starts the stage.
- Starting an agent by hand for a waiting task fails with a message such as `T-0006 waits for T-0004 to be done`.
- A task that started an agent stage when its dependency was done does not wait for it again. When you reopen or cancel that dependency later, the task goes on. A dependency that you add later holds the next stage.
- A cancelled task is never done, so a task that depends on it and did not start yet keeps waiting. The app says so, such as **Waits for T-0004 (was cancelled)**. Change **Waits for tasks** in the task's edit form, or cancel that task too.
- A dependency on a task that does not exist is rejected. A task that no longer exists is not waited for.
- A dependency that would make a loop is rejected. A task cannot wait for itself.

## Subtasks

A subtask is a task with a `parentId`. It shows the chip `part of T-0001`. Subtasks go one level deep: a subtask cannot have subtasks.

A subtask is a normal task, with its own state, workspace and stages. It is also part of the work of its parent.

Add a subtask in one of these ways:

- In the task details on the dashboard.
- **Add subtask…** in the row menu of a task. A subtask has no such item.
- `natamux task create "Part A" --parent T-0001`. An agent can use this to split its work. Without `--repo`, the subtask is in the project of the parent. Add `--start` to make its workspace and start its agent at once (the parent's agent, unless `--agent` names another), and `--stages context,implement,agent-review` to run only those stages of the project, in its order.

A task has at most 5 open subtasks, or as many as [`agents.maxOpenSubtasks`](/docs/reference/configuration/#agents) says. One more is refused until one is done or cancelled.

For the whole flow, with notices to the parent, questions and summaries, see [Delegate work to subtasks](/docs/guides/delegation/).

A new subtask is a draft. You start it yourself, unless it was made with `--start`. Then:

- Its `context.md` ends with a `## Parent task` section: the id, title and notes of the parent, how the agent asks it, and the folder of the parent's stage files, so the agent can read the spec and the plan.
- Its workspace starts from the branch of the parent, when that branch exists. A base you choose wins.
- Its pull request goes into the branch of the parent, not the default branch. Natamux pushes the parent's branch first. When the pull request is merged, the subtask is done.
- A subtask cannot depend on its parent. Natamux refuses it.

The parent waits for its open subtasks, as it does for [dependencies](#dependencies). An open subtask is one that is not `done` and not `cancelled`.

- The next stage of the parent starts when the last open subtask is done or cancelled, or is deleted.
- A stage that is already running keeps running. A stage that resumes after a restart does not wait.
- A stage shell with `endShell: true` stays open while a subtask made from that terminal is open. It closes when the last one ends.
- Before the agent starts, if a subtask is done, Natamux fetches the parent's branch from `origin` and merges it into the worktree of the parent. This brings in the merged work, also when the branch has local commits.
- If the merge is not possible, Natamux undoes it and the stage starts anyway. The activity list and the prompt of the agent say what is missing and how to bring it in.
- A subtask that depends on another subtask of the same parent gets the work of that one in the same way.

## The Needs you list

A task needs you when it waits for a person:

| Reason | Which tasks |
|---|---|
| Asks | State `needs-input`. An `idle` task does not need you. |
| Review | State `review`. |
| Failed | State `failed`. |
| Blocked | State `blocked`. |
| Quiet | State `running`, with no sign of life for 10 minutes. The agent may be stuck, interrupted or closed. A task whose agent waits for background work is never quiet. |
| Pull request | An open pull request whose checks fail, that conflicts with its base branch, or on which a reviewer asked for changes. Only while no agent is at work on the task: state `idle`, `review` or `done`, `ready` at the Release stage, or `ready` in a task with no agent. |

The dashboard counts these tasks in the title bar ("2 need you"). Click the count to list them. The command palette has a **Needs you** scope with the same list. See [Needs you](/docs/guides/dashboard/#needs-you).

## Where Natamux stores tasks

Natamux keeps its files in the data folder. The default is `.natamux/` in the folder where the daemon starts. Set `NATAMUX_DATA_DIR` to change it. See [Environment variables](/docs/reference/environment-variables/).

| Path | What it holds |
|---|---|
| `tasks/T-0001.md` | The task. Markdown with YAML front matter. This is the source of truth. |
| `tasks/T-0001.events.jsonl` | The event history of the task, one JSON line per event. |
| `tasks/T-0001/` | A copy of the stage files, saved when a stage ends. |
| `index.sqlite` | A cache of the task files and events. Natamux rebuilds it from the files. |

The front matter holds the fields. The body of the file is the description:

```markdown
---
id: T-0001
title: Fix login redirect
state: running
priority: high
labels:
  - bug
agent: claude-code
branch: natamux/t-0001-fix-login-redirect
workspace: /path/to/.natamux/worktrees/T-0001
stage: implement
---

Users land on the home page after login. Send them back to the page they came from.
```

The example is shortened. A real file also holds the stage fields, timestamps and other fields from the table above.

### Search old tasks

To find a task by what its notes, summary or stage files say, run [`natamux task search`](/docs/reference/cli/#task) in your own shell:

```bash
natamux task search "daemon restart"
```

The stage files stay in `tasks/` after the workspace is removed, so the search also finds old specs and reviews. They are plain text: any search tool works on the `tasks` folder too, such as `grep -ril "daemon restart" tasks/` in the data folder. [Where the data folder is](/docs/help/faq/#where-are-my-tasks-stored).

### Event history

Natamux records everything that happens to a task as an event: who sent it, the type, the time, and extra data. The event log is how Natamux knows the state, and how the progress view shows what happened and why.

Each event has a source: `agent`, `human`, `git`, `ci` or `system`. Examples of types are `task.readied`, `agent.asked`, `stage.checked`, `stage.approved`, `git.committed` and `pr.opened`.

```bash
natamux events T-0001
natamux events T-0001 --json
```

Some events only record a fact and change no state, such as `git.committed` and `workspace.created`. `workspace.branch-changed` is one of them: it records that the task now uses another branch, with `{ from, to }`. `agent.policy-blocked` records an agent start that failed because a word would turn off its approvals, with `{ word, source, reason }`. `task.summarized` records the summary of `natamux done --summary`, with `{ summary, stage, cut }`. `workspace.cleaned` records that the [cleanup script](/docs/concepts/workspaces/#cleanup-script) of a workspace ended well, with the end of its output in `message`.

You can send an event yourself. This is useful for tools that Natamux does not know.

```bash
natamux event T-0001 task.blocked --payload '{"reason":"waiting for design"}'
```

See the [CLI reference](/docs/reference/cli/) for all commands.
