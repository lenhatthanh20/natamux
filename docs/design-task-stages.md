# Design: task stages, task context and issue links

Status: built in the stage pull requests (#60 to #63). The notes at the end say where the code differs from this text.

This is design history. The default pipeline is now `Context → Spec → Implement → Review → Release`, so a new project starts simple; Review is an agent stage that can send the task back to Implement. From v0.1.12 until then it was `Context → Spec → Plan → [Test spec ‖ Implement] → Automated tests → Review → Release`. The user docs are current: [Stages](https://natamux.dev/docs/concepts/stages/) and [The review loop](https://natamux.dev/docs/concepts/review-loop/).

## 1. Goal

A task moves through the steps of real work, not only "the agent runs, then I review":

```
                        ┌─ Test spec ─┐
Context → Spec → Plan → ┤             ├→ Review → Testing → Release → (done)
                        └─ Implement ─┘
```

- This is the default for every project. A project can change the list: drop, reorder, add, or run stages side by side (section 6).
- Test spec and Implement run at the same time. Review starts when both are finished (section 3.6).
- Each stage makes something you can read: `context.md`, `spec.md`, `plan.md`, `test-spec.md`, a diff, test results, a pull request.
- Some stages wait for your approval (a gate). Others move on by themselves.
- Context can come from several places: typed by hand, a GitHub issue, or an agent that uses a skill or an MCP server (Jira, Linear, Notion, …).
- A task made in the app can open a GitHub issue for itself. The pull request links to the issue.

This builds the v1 feature "Approval gates" in `plan-features.md` 5.2, and extends "Import tasks from GitHub issues".

## 2. Two axes: stage and state

A task has two fields that answer two questions:

| Field | Question | Values |
|---|---|---|
| `stage` | Where in the work is it? | The stage ids of its project, by default `context`, `spec`, `plan`, `test-spec`, `implement`, `review`, `testing`, `release` |
| `state` | What is happening in this stage now? | The existing states: `draft`, `ready`, `running`, `needs-input`, `review`, `blocked`, `failed`, `done`, `cancelled` |

The state list does not change. Each state now means "in the current stage":

| State | Meaning now | Shown as |
|---|---|---|
| `draft` | The stage cannot start yet; something is missing (for example no context source) | Not started |
| `ready` | The stage can start | Ready |
| `running` | An agent or a command works on the stage | Running |
| `needs-input` | The agent asks a question | Needs input |
| `review` | The stage output waits for your approval | Waiting for approval |
| `blocked`, `failed` | As before | Blocked, Failed |
| `done` | The last stage is approved. Only reachable from the last stage | Done |
| `cancelled` | As before | Cancelled |

"Done" is not a stage. It is the state after the last stage.

Why keep the state list: the "Needs me" strip, the notifications, the agent hooks and the CLI all work on states and keep working. A task in `review` at stage `plan` shows in "Needs me" as "Plan waits for approval".

In a parallel step each stage has its own state, and `state` is the most urgent of them (section 3.6).

## 3. Stages

### 3.1 Stage kinds

Every stage has a kind. The kind decides what runs and when the stage ends.

| Kind | What runs | Output | Ends when |
|---|---|---|---|
| `context` | The context sources of the task (section 4) | `context.md` | Sources are read; then the gate |
| `agent` | The task's agent with the stage prompt | A file named by the stage (`spec.md`, `plan.md`), or code changes | The agent finishes its turn (`agent.finished`); then the gate |
| `review` | Nothing. You read the diff, comment, approve or send back | Review comments | You approve, or send it back to an earlier stage |
| `testing` | The agent with the stage prompt when there is one, then a command (for example `pnpm test`) in a task terminal | New tests, the command output | The command exits: 0 passes, other fails |
| `release` | Push and open a pull request (one click, or on entry when the gate is `auto`) | The pull request | The pull request is merged |
| `manual` | Nothing. A step you do yourself | — | You approve |

### 3.2 The default pipeline

| Stage | Kind | Gate | Prompt or command (default) |
|---|---|---|---|
| `context` | context | manual | — |
| `spec` | agent | manual | Read `context.md`. Write `spec.md`: goal, scope, out of scope, acceptance criteria. Do not change code |
| `plan` | agent | manual | Read `context.md` and `spec.md`. Write `plan.md`: the steps, the files to change, the tests to add. Do not change code |
| `test-spec` (parallel) | agent | manual | Read `context.md` and `spec.md`, not the code. Write `test-spec.md`: under a Cases heading, test cases with input, expected result and edge cases. Do not change code |
| `implement` (parallel) | agent | auto | Read `context.md`, `spec.md` and `plan.md`. Write the tests first, then the code that makes them pass. Do not commit: you read the changes first. A subtask commits: only commits reach its parent |
| `review` | review | manual | — |
| `testing` | testing | auto | An agent turns each case in `test-spec.md` into a test that is not there yet, then the project's test command runs all tests. The agent does not commit |
| `release` | release | manual | — |

- **Every agent prompt** names `natamux skill` (how Natamux works, for any agent), then ends with "When you are done, run `natamux done --summary '<what you did, found and left, in 3 sentences>'`, unless the steps above say not to" (section 3.5). The last part lets a prompt of your own say when the agent must not run it, for example after `natamux stage back`.
- **Commits:** the `implement` and `testing` prompts tell the agent not to commit. You read the changes in the Changes tab and commit them there. A stage with `requireCommit` asks the agent to commit instead.
- **Gate `manual`:** when the stage output is ready, the state becomes `review` and the task waits for you.
- **Gate `auto`:** when the stage output is ready, the task moves to the next stage at once.
- **Gate `auto` and failures:** a failed `testing` stage goes to `failed`. You then retry it, or send the task back to `implement` with the test output as the next prompt.

### 3.3 Moving between stages

Four actions, each one an event:

| Action | Event | Who | Effect |
|---|---|---|---|
| Approve | `stage.approved` | human | `review` → the next stage, state `ready`. The last stage → state `done` |
| Pass | `stage.passed` | system | An `auto` gate: the next stage, state `ready` |
| Send back | `stage.reopened` (`payload.to`) | human | An earlier stage, state `ready`. The review comment becomes the next prompt |
| Skip | `stage.skipped` | human | The next stage, without output. For small tasks that need no spec or plan |

- **Entering a stage with an agent:** the daemon starts the stage at once.
  - When the agent runs already, the stage prompt is sent to it as the next prompt, as review comments are today, and the agent keeps what it learned in earlier stages.
  - When no agent runs, the daemon starts one with the stage prompt.
- **`review.approved`:** stays for old clients and means the same as `stage.approved`.
- **`state.overridden`:** still sets any state, and now also takes an optional `stage`.

### 3.4 Where stage files live

Stage files are `context.md`, `spec.md`, `plan.md`, `test-spec.md` and test output.

- **While the task has a workspace:** they are in `.natamux-task/` inside the worktree.
  - The agent reads and writes there without leaving its folder, so no extra permission prompts.
  - The daemon adds `.natamux-task/` to the repository's `.git/info/exclude`, so the files are never committed.
- **Without a workspace, and as a copy:** they are in `<data dir>/tasks/T-0001/`.
  - The daemon copies the worktree files there on each approval and before the workspace is removed.
  - It copies only the files directly in `.natamux-task/`, with letters, digits, `-`, `_` and dots in the name.
  - A removed workspace does not lose them.
- **Editing:** you can edit a stage file in the app before you approve it, for example to fix the spec by hand. This edits the working copy.
- **Reading:** the daemon reads the working copy while the worktree exists, else the archived copy.
- **A task without a worktree yet:** stage files are written straight to `<data dir>/tasks/T-0001/`. When the workspace is made, the daemon copies them into `.natamux-task/`.
- **A task in the main checkout (no worktree):** its workspace is the project folder, so the files are in `<project>/.natamux-task/`. Only one open task works there at a time. When the task is detached (remove workspace, delete, or a new main checkout task after it finished), the daemon archives the files and deletes them from the project folder, unless the project commits `.natamux-task/`. Subfolders and files with other names, which the archive does not keep, stay there; with none of them the whole folder goes.
- **Leaving the machine:** only `spec.md`, as the body of an issue Natamux opens (section 5). Nothing else is sent anywhere.

With the default folders (`<data dir>` = `<repo>/.natamux/`):

```
<data dir>/
├── index.sqlite
├── tasks/
│   ├── T-0012.md                 the task and its state
│   ├── T-0012.events.jsonl       its history
│   └── T-0012/                   archived stage files
│       ├── context.md
│       ├── spec.md
│       ├── plan.md
│       └── test-spec.md
└── worktrees/
    └── <task folder>/            the task's git worktree
        ├── src/ …
        └── .natamux-task/        working stage files, ignored by git
            ├── context.md
            ├── spec.md
            ├── plan.md
            └── test-spec.md
```

### 3.5 When a stage is finished

A stage is finished (✓) only after three steps, in this order: the stage reports it is done, the daemon checks the result, and the gate lets it through.

**Step 1: the report.** Who says "done" depends on the kind:

| Kind | Report |
|---|---|
| `context` | Manual: you save the text. GitHub issue: `gh issue view` succeeded. Skill or MCP: the agent runs `natamux done` |
| `agent` | The agent runs `natamux done`. The stage prompt ends with that instruction |
| `review`, `manual` | None; your approval is the report |
| `testing` | The command exits. With an agent part, the agent runs `natamux done` first, then the command runs |
| `release` | The pull request watcher sees the pull request merged |

- `natamux done` sends `stage.reported`. It reads the task from `NATAMUX_TASK_ID` and the terminal from `NATAMUX_TERMINAL`, which the daemon sets in each terminal; the terminal tells the stage inside a group.
- **The `Stop` hook is not a report.** Claude Code fires it after every turn, also when the agent stops to ask something in plain text. A `Stop` without `natamux done` moves the stage to `needs-input`, with "The agent ended its turn. Reply in the terminal, or resume it." and a **Mark as done** button. That button counts as the report and runs the checks.
- **A paused turn is not a stop.** When the `Stop` lists background work that will wake the agent again (a background shell, a monitor, a scheduled prompt), the stage stays `running` with "Waiting for …" as its summary (`agent.waiting`, see `docs/claude-code-adapter.md`).

**Step 2: the checks.** After the report the daemon checks the result itself:

| Stage | Check | Default |
|---|---|---|
| Every stage with `output` | The file exists in `.natamux-task/`, is not empty, and was changed after the stage started (so a file from an earlier round does not count) | On |
| Every stage with `sections` | The file has a heading for each listed section | See below |
| `context` | `context.md`, as above | On |
| `spec` | Sections: Goal, Scope, Out of scope, Acceptance criteria | On |
| `plan` | Sections: Steps, Files, Tests | On |
| `test-spec` | Section Cases, with at least one case under it (a `###` heading or a list item) | On |
| Any stage with `requireCommit` | At least one new commit on the task branch since the stage started | Off |
| Any stage with `requireClean` | No uncommitted changes in the worktree; `.natamux-task/` is ignored, so it does not count | Off |
| Any stage with `check` | The command (for example `pnpm typecheck`) exits with 0 | Off |
| `testing` | The test command exits with 0 | On |

- **A failed check, the first time:** the daemon sends the reasons to the agent as its next prompt, for example "plan.md has no Tests section" or "2 files are not committed". The stage stays `running`.
- **A failed check, the second time:** the stage moves to `needs-input` and lists the reasons. You can send it to the agent again, edit the file, or **Approve anyway**. Approve anyway is logged with the reasons it skipped.
- `testing` does not retry by itself: a failed command moves the stage to `failed` (section 3.2).

**Step 3: the gate.**
- `manual`: the stage moves to `review` ("waiting for approval"). It is finished when you approve.
- `auto`: it is finished as soon as the checks pass.

**Events and times.** Each step is an event, so the progress view (7.5) can show times and names:

| Event | When |
|---|---|
| `stage.started` | The stage begins (`startedAt`) |
| `stage.reported` | `natamux done`, Mark as done, or the report of the kind |
| `stage.check-failed` | A check failed; `payload.reasons` lists why |
| `stage.approved` / `stage.passed` | The gate let it through (`endedAt`; `approvedBy` for `stage.approved`) |

**Settings.** Each stage can change its checks in `.natamux.json`: `output`, `sections`, `requireCommit`, `requireClean`, `check`. An empty `sections` list turns the section check off. The Stages tab edits `check` as **Check command** on every stage.

### 3.6 Parallel stages

A step of the pipeline is one stage, or a group of stages that run at the same time. The default has one group: Test spec and Implement.

- **Lanes:** while a task is in a group, `stage` is the group id (`build`) and a new field `lanes` holds the state of each stage in it, for example `{ "test-spec": "review", "implement": "running" }`. Outside a group `lanes` is empty.
- **Gates per lane:** each stage keeps its own gate. Test spec waits for your approval; Implement passes by itself.
- **End of the group:** when every lane is finished (approved or passed), the task moves to the next step. Review then shows the diff and `test-spec.md` together.
- **Task state:** `state` is the most urgent lane state, in this order: `needs-input`, `failed`, `blocked`, `review`, `running`, `ready`. So "Needs me" shows the task when any lane needs you.
- **Agents:** each lane has its own agent session in its own terminal, in the same worktree. Implement keeps terminal 1 and the session of the earlier stages; Test spec gets a new terminal.
  - The terminal gets `NATAMUX_TERMINAL`, and each hook sends it (`X-Natamux-Terminal`), so the daemon knows which lane a hook is about.
  - Test spec writes only `.natamux-task/test-spec.md`, which git ignores, so the two agents do not touch the same files.
- **Why Test spec does not read the code:** it is written from the spec alone, like a separate tester, so it checks what was asked, not what was built. Implement does not wait for it; it writes its own tests from the spec and the plan. In Testing, an agent adds a test for each case in `test-spec.md` that the code does not test yet.
- **Events name the lane:** `stage.approved`, `stage.passed`, `stage.reopened` and `stage.skipped` carry `payload.stage` inside a group.
- **Send back:** Review can send the task back to one stage of a group. That lane runs again; the other keeps its result.
- **Rules:** groups do not nest, hold 2 to 4 stages, and hold only `agent` and `manual` kinds. A group may be a step of a branch path (section 3.10).

### 3.7 Where task data lives

All of it is in the daemon's data folder (`NATAMUX_DATA_DIR`, default `<repo>/.natamux/`), on the machine that runs the daemon.

| Where | What | Role |
|---|---|---|
| `tasks/T-0001.md` | The task fields, `state`, `stage`, `stages`, `lanes`, `stageSince`, `workflowStages` | The source of truth |
| `tasks/T-0001.events.jsonl` (new) | Every event of the task, one JSON line each | The history; it survives a lost index |
| `index.sqlite` | The tasks and the events again, for fast lists and filters | A cache; rebuilt from the two files above |
| `tasks/T-0001/` | Copies of the stage files (section 3.4) | Kept after the workspace is gone |

- **Write order:** an event is appended to the `.jsonl` file first, then to SQLite. A crash between the two loses nothing.
- **Rebuild:** at start the daemon compares the event count of each task with SQLite and reloads the tasks that differ. A missing `index.sqlite` is rebuilt whole.
- **Old tasks:** their history is only in SQLite. At the first start after this change the daemon writes their `.jsonl` files from it, once.
- **`stageSince`:** the time the current step started. Lists use it for "time in this stage" without reading events.

### 3.8 Workflow stages

A hard stage can run as a Claude Code workflow: the agent splits the work across sub-agents and checks the result. More accurate, many more tokens.

- **Offer:** the stage field `workflow: true` (section 6). Default: `plan` and `implement`. In Project settings, the details of an agent stage have **Tasks can run it as a workflow** (Default or Changed against the catalog).
- **Choice:** per task, the field `workflowStages` (stage ids), default empty. Set with `PUT /tasks/:id/workflow` `{ stage, on }` or `natamux stage workflow <task> on|off --stage <id>`; each change logs `stage.workflow-set` (`payload.stage`, `payload.on`). The Progress view shows the checkbox on each upcoming or current stage that offers it.
- **Refused:** turning it on for a stage that does not offer it, or for a task whose agent is not Claude Code. Turning it off always works.
- **Prompt:** when an `agent` stage starts with the offer, the choice and Claude Code as its agent, `stagePrompt` adds one line with the keyword `ultracode` before the `natamux done` line. Claude Code runs a workflow only when the prompt asks for it in words. The line is added on every start (new agent, pasted prompt, send back), not to the failed-check prompt.
- **Running stage:** a change does not reach the agent; it counts at the next start. `stage.started` carries `workflow: true` when the line was sent, and the progress view marks such a stage with a "Workflow" label.
- **Waiting:** a workflow runs in the background, so the `Stop` hook lists it in `background_tasks` (type `workflow`). The stage stays `running` (`agent.waiting`), as for other background work.
- **Rules chosen:**
  - `workflow: false` on a stage of any kind parses and does nothing; only `true` needs an `agent` stage.
  - A done or skipped stage takes the choice, since it only matters for a later start (send back). Choosing the same value again writes no event.
  - The "Workflow" label follows how the stage last started (`stage.started` payload), not the current choice or settings.
  - A `workflowStages` value that is not a list of stage ids reads as empty, so a hand-edited task file still loads.
  - A default stage that is gone from the settings keeps its default settings (section 6), so `plan` and `implement` keep offering it there.

### 3.9 Skip a later stage early

A person can mark a stage the task has not reached yet; the task skips it when it gets there.

- **Choice:** per task, the field `skipStages` (stage ids), left out when none. Set with `PUT /tasks/:id/skip` `{ stage, on }`; each change logs `stage.skip-set` (`payload.stage`, `payload.on`). The Progress view shows **Skip** / **Don't skip** on each upcoming stage, and "Will be skipped" on a marked one.
- **Refused:** a stage the task does not have, the current stage or an earlier one (the current stage has its own **Skip**), the context stage, and any change on a task that is `done` or `cancelled`. Otherwise a mark can always come off. Choosing the same value again writes no event.
- **Skip:** when the task enters a step by a forward move (`stage.approved`, `review.approved`, `stage.passed`, `stage.checked`, `stage.skipped`), the stage runner applies `stage.skipped` (source `system`, `payload.planned: true`) to each marked stage of the step, then starts the others. A group whose stages are all marked is skipped as a whole.
- **Send back:** the mark stays, so the next forward pass skips the stage again. A send back straight to a marked stage runs it.
- A marked release stage ends the task as `done` when it is skipped.

### 3.10 Branches (if condition)

A step of the pipeline can also be a branch: 2 to 4 paths, each with a condition and its own stages. The task takes the first path whose condition holds, runs its stages one after another, then goes on to the step after the branch. The stages of the other paths never run for that task.

- **Model:** a step with `id`, optional `name` and `paths`. A path has `id`, optional `name`, `when`, optional `not: true` and `stages`: single stages and side-by-side groups, run one after another. The last path may leave out `when`: it is the Otherwise path. With no path holding and no Otherwise path, the task skips the branch.
- **Conditions:**
  - `{ "type": "output", "file": "plan.md", "section": "Size", "contains": "small" }`: the file in the stage folder has the text, ignoring case. With `section`, only the lines under that heading count (the same `sectionBody` as the checks).
  - `{ "type": "command", "run": "test -f .no-review" }`: the command exits with 0. It runs like a check command: worktree root (task folder without one), platform shell, 10 minute timeout.
- **Rules (`pipelineSchema`):**
  - Ids are unique across stages, groups, branches and paths.
  - Only the last path may have no `when`.
  - A path holds single stages and side-by-side groups: no branch ("A path holds stages and side-by-side groups, not a branch"), no context or release stage. A group in a path follows every group rule (section 3.6).
  - A branch is not the first step, and does not come right after a branch: the event that skips a branch picks no path for the next one.
  - A path with all stages off is left out of new tasks. A branch left with one path that has a `when` is an error ("Turn on a stage in another path, or remove the branch"); without a `when` its stages run as plain steps.
- **Task data:** the step ref `{ id, paths: [{ id, stages }] }` in `stages`, where a path's `stages` holds stage ids and group refs `{ id, parallel }`; conditions, names and `not` come from the current settings, as gates do. The task field `paths` maps a branch id to the path taken, `""` when the branch was skipped. It is part of the position, so `deriveTaskState` rebuilds it.
- **Trigger:** an event that ends the step before a branch. The stage runner (`withPath`) dry-runs the event with `applyTaskEvent`; when the next step is a branch (`entersBranch`), it checks the conditions first. This covers `stage.checked` (after the CI round when CI is on), `stage.approved`, `stage.passed`, `stage.skipped`, the pass of the context stage, the last lane of a group, and a person's `review.approved` through `POST /tasks/:id/events`. A manual gate is checked when you approve, so edits made while it waited count.
- **Payload:** the ending event gets `path` (the id taken; left out when skipped) and `because` (one line, for example `context.md contains "[small]"`, `test -f .no-review did not exit 0`, `Otherwise`, `No condition held`). No new event type. The reducer reads `path` and never runs a condition, so a replay of `.events.jsonl` gives the same position.
- **Order:** paths are checked in order and the first that holds wins. `not` turns the result around. A path the task does not have (the branch changed after the task was made) is passed over, and `because` starts with `<path> is not in this task`. Conditions and order come from the current settings; when the branch is gone from the settings, the task's own branch is used.
- **Failure paths:** a missing or unreadable file, a command that fails to start, and a command that times out all mean "does not hold". A timeout or a start failure adds its reason and the last 2000 characters of output to `because`. A condition never fails or blocks a stage: the worst case is the Otherwise path or the skip.
- **Moving:**
  - Entering a branch enters the first stage of the path named in the event and records it in `paths`. Without `path` the task goes to the step after the branch and records `""`.
  - Inside a path, a finished stage enters the next step of the path; the last one enters the step after the branch.
  - A group in a path runs as a top-level group does: `stage` is the group id, `lanes` holds its lanes, each lane gets its own terminal (the code stage Terminal 1, the others 2 to 4). When every lane is finished, the task enters the next step of the path. The lanes of one group share their place in the path, so a send back to a lane reopens that lane only (the others keep their state while the task is in the group, else count as done), and the branch keeps its path.
  - Only the first branch reached by an event uses its `path`. A branch right after a skipped branch is skipped too, without a check.
  - `findStep` and `stepIndex` find a stage or a group inside a path and return the branch. `stepToRun` gives the unit to run: the stage itself inside a path, or its group.
- **Send back:**
  - With `to`: refused for a stage of a path not taken ("`<id>` is on a path this task did not take"), and for a later stage of the same path.
  - Without `to`: the last agent stage before, through earlier stages of the current path, then earlier steps, where a branch counts only its taken path.
  - Going back to a step before the branch drops its choice, and the conditions are checked again when the task gets there. The same holds for `state.overridden` with a stage.
- **Shells:** a stage in a path is a single stage: Shell 1, the own shell (5), or 6 and up with its own agent.
- **Progress:** the stage status `not-taken` for stages of a path not taken; stages of a branch not reached are `upcoming`. `StageProgress` gets `path`, and `because` on the first stage of the taken path (every lane, when the path starts with a group). A lane of a group in a path also gets `group`. The timeline adds "→ <path name>" to an event with `path`.
- **Known limits:**
  - The command runs before the event is applied, up to 10 minutes. The task may move meanwhile; the reducer then ignores a stale `path`. There is no lock.
  - A later stage of a path cannot be marked to skip early while the task is in the same path.
  - A branch of a group lane, a branch inside a path, a loop and a person's choice of path are not built. Deeper nesting was weighed and left out (T-0283): it needs a tree-shaped task position for cases no one has asked for.

## 4. Task context

### 4.1 Sources

| Type | Who reads it | Input when the task is made | Built in this work |
|---|---|---|---|
| `manual` | Nobody; you type it | Text, links | Yes |
| `github-issue` | The daemon, with `gh issue view --comments` | Issue number or address | Yes |
| `skill` | The task's agent, with prompt `/<skill> <ref>` | The skill (picked in the dialog or configured), and the record key or address | Yes |
| `mcp` | The task's agent, told which MCP server to use | The ticket key or address | Yes |
| `url` | The daemon fetches the page | An address | Later |

Agent sources (`skill`, `mcp`):
- The agent runs in the task's worktree, with the prompt from the project settings.
- A skill needs no entry in the project settings. The **Start a task** dialog offers **An agent skill** when `GET /repos/:id/skills` lists one. The user picks the skill with the skill picker; the task stores it in `context.skill`. Start needs an agent: a plain shell cannot run a skill.
- It writes `context.md`.
- Natamux does not set up MCP servers or skills. The agent uses the ones it already has (its user settings or the repository's `.mcp.json`).

The `context` stage ends when `context.md` exists. With gate `manual` you read it, edit it if needed, and approve. A `manual` source is the exception: its context is only the task's own title and notes, so there is nothing new to read, and the stage passes by itself (`stage.passed`). Otherwise every new backlog task would wait in Needs you.

### 4.2 Task fields

```ts
context: { source: 'manual' | 'github-issue' | 'skill' | 'mcp'; name?: string; skill?: string; ref: string } | null
issue: { provider: 'github' | string; key: string; url: string } | null
```

- `context` says where the context came from.
- `name` picks a configured skill or MCP source. `skill` is a skill picked in the dialog; the daemon runs it as `{ type: 'skill', name: skill, skill }` and skips the settings. A task without `skill` works as before.
- `issue` is the link to the tracker item: `#42` on GitHub, `ABC-123` on Jira.
- A task imported from an issue gets both. Import now finds earlier imports by `issue.url`, not by the "Imported from" line in the notes. The old line is still read, for tasks made before this change.

## 5. Issue links (tracker)

### 5.1 When an issue is made

`tracker.createIssue` in the project settings:

| Value | When |
|---|---|
| `never` | Never |
| `manual` (default) | You click "Create issue" on the task |
| `on-spec-approved` | When you approve the `spec` stage. The issue body is `spec.md` |
| `on-pr` | When the pull request is opened, just before it |

- When the pipeline has no `spec` stage, `on-spec-approved` acts as `on-pr`.
- The default is `manual`, so no issue opens without the person asking. The **Issues** tab of Project settings edits this value.
- `never` hides "Create issue".
- A task that has `issue` already never makes another one. "Create issue" becomes "Open issue".

### 5.2 Providers

- **`github`:** the daemon runs `gh issue create --title --body` in the repository and keeps the address.
- **Other trackers (Jira, Linear):** later.
  - The plan: an agent with that tracker's MCP server makes the item, then calls `natamux task link T-0001 --issue ABC-123 --url …`.
  - The CLI command is part of this work, so an agent can already link an item by hand.

### 5.3 Pull request

When `tracker.linkInPr` is on (the default):
- The pull request body ends with `Closes #42` (GitHub).
- For another tracker, it ends with the key and address.

Comments on the issue when the stage changes are later.

## 6. Project settings

The app has one default pipeline: the eight stages of section 1, with Test spec and Implement side by side. A repository without settings uses it.

A project changes it in a file `.natamux.json` at the root of the repository, next to `.natamux-setup`. It is committed, so the team shares it. Every field is optional; a missing field takes the default.

The name is not `.natamux/project.json`, because `.natamux/` is the daemon's default data folder.

```json
{
  "stages": [
    { "id": "context", "kind": "context", "gate": "manual" },
    { "id": "spec", "kind": "agent", "gate": "manual", "output": "spec.md" },
    { "id": "plan", "kind": "agent", "gate": "manual", "output": "plan.md" },
    {
      "id": "build",
      "parallel": [
        { "id": "test-spec", "kind": "agent", "gate": "manual", "output": "test-spec.md" },
        { "id": "implement", "kind": "agent", "gate": "auto" }
      ]
    },
    { "id": "review", "kind": "review", "gate": "manual" },
    { "id": "testing", "kind": "testing", "gate": "auto", "command": "pnpm test" },
    { "id": "release", "kind": "release", "gate": "manual" }
  ],
  "context": {
    "sources": [
      { "type": "manual" },
      { "type": "github-issue" },
      { "type": "mcp", "name": "Jira", "prompt": "Use the jira MCP server to read {ref}, with its comments. Write a summary to {dir}/context.md" },
      { "type": "skill", "name": "Ticket", "skill": "fetch-ticket" }
    ]
  },
  "tracker": { "type": "github", "createIssue": "manual", "linkInPr": true }
}
```

Stage fields:
- `id`, `kind`, `gate`: required in each stage entry. `id` is lower case words joined by "-".
- `name`: shown in the app, default from the id.
- `prompt`: replaces the default prompt. Placeholders: `{title}`, `{description}`, `{dir}` (the stage file folder), `{ref}` (the context reference), `{skill:<name>}` (a skill, called the way the task's agent calls it; see "Skills in a prompt" below).
- `enabled`: `false` turns the stage off. It stays in the file with its prompt and gate, but new tasks do not get it. The rules (context first, release last, groups of 2 to 4) count only stages that are on.
- `output`: the file the stage must write (`agent` kind).
- `command`: the test command (`testing` kind).
- `sections`, `requireCommit`, `requireClean`, `check`: the checks of 3.5.
- `doneWhen`: the sentence the progress page shows before the stage is reached (7.5).
- `workflow`: the stage offers its tasks a "Run with a workflow" checkbox (3.8). `agent` stages only.
- `endShell`: when the stage's lane is done (passed, approved, checked with an auto gate, or skipped), or a send back leaves its step, the daemon closes its shell (`terminalOfStage`, or the command shell of a `testing` stage with a `command`) before the next stage starts. When the stage's own agent ended it (`natamux done` or a send back from its shell, so a report is noted for that shell), the shell closes at that agent's turn end instead, or after 60 s (`END_SHELL_GRACE_MS`) when no turn end comes; a next stage that starts in that shell closes it first. A next stage in that shell starts a new agent. Not on the last step: the task's finish keeps the screens. `context`, `agent` and `testing` stages only. Never Shell 1 (`endsShell1`): it keeps the task's agent and session, so the flag is ignored there and the settings show a note in place of the checkbox.
- A group is `{ "id", "name"?, "parallel": [stages] }` (section 3.6).

Other rules:
- **Custom stages:** a project can drop, reorder or add stages, for example a `security` stage of kind `agent` with its own prompt. It can also group stages, or take a stage out of a group so it runs on its own.
- **Snapshot:** a new task copies the list of stage ids to the task (`stages` field). Later edits to the list do not move tasks that are on the way. Prompts, gates and commands are read from the current settings, so a better prompt helps tasks that are running already. A stage id that is gone from the settings keeps the default settings of that id (spec, plan, …); a custom stage that is gone acts as kind `manual`.
- **Editing:** **Settings** in the menu of a project opens **Project settings** with a **Stages** tab, an **Issues** tab and a **JSON** tab. Save writes the file in the repository's main folder. You commit it yourself. **Reset to default** puts the default pipeline in the editor. See "The Stages tab" below.
- **Stages left out:** when the pipeline equals the default, Save leaves `stages` out of the file, so the project follows later changes of the default. Save changes only `stages`; other fields and unknown keys stay.
- **Concurrent edits:** `GET /repos/:id/settings` returns a `version` (a hash of the file text, `none` without a file). `PUT` sends it in `If-Match` and gets 409 `conflict` when the file changed. The screen then offers **Reload** or **Overwrite**.

### The stage catalog

The catalog lives in the Rust daemon (`natamux-proto`), so every client reads the same list. Each entry has a stage (id, name, kind, gate, output, sections), a phase (Understand, Design, Build, Check, Ship), a sentence for the picker, and a default prompt for agent and testing kinds. The default pipeline is built from 8 of its entries: `context`, `spec`, `plan`, `test-spec`, `implement`, `review`, `testing` and `release`. The table of all 27 entries is in the user docs (`reference/configuration.md`, "Stage catalog").

- A catalog stage that is gone from the settings keeps its catalog settings for a task on its way (`resolveSteps`).
- `lint` and `e2e` are testing stages that need the project's own `command`.
- Stages after the merge (deploy, monitoring, retrospective) are not in the catalog: a release ends the task.

### The Stages tab

- **Layout:** a pipeline preview (flow chart) on top, the stage list on the left, the details of the selected stage on the right, and a footer with **Reset to default**, **Cancel** and **Save** (`Mod+Enter`). Below 640 px it is one column; the details open in place of the list with **Back**.
- **List:** a row has a drag handle, an on/off switch, the name, and marks for "waits for approval" and "custom prompt". The row menu has **Move up**, **Move down** (`Alt+ArrowUp`, `Alt+ArrowDown`), **Run alongside the stage above**, **Run on its own** and **Remove**.
- **Details:** **Name**, **Wait for my approval** (with "Default" or "Changed" and **Use default**; always checked for `review` and `manual`), **Tasks can run it as a workflow** (agent stages, 3.8), **Prompt**, **Command**, **Output file**, **Required sections**, **Finished when**. `requireCommit`, `requireClean` and `check` are edited in the **JSON** tab.
- **Validation:** the browser runs the same schema as the daemon, counting only stages that are on. Save is off while there are problems.
- **Unsaved edits:** closing asks "Discard your changes?".

### Skills in a prompt

`{skill:<name>}` (plugin skills `<plugin>:<skill>`) is filled by the daemon when a stage starts, for the task's agent (`agent-skills.ts`):

1. The agent has the skill and a sure call: that call (`/name` for Claude Code and Copilot CLI, `$name` for Codex). Gemini CLI and Cursor CLI have no sure call.
2. Otherwise a `SKILL.md` of that name exists for any agent, in the worktree or then in the main checkout: `the skill in <path> (read that file and follow it)`.
3. Otherwise `the <name> skill`, and the stage card says "The skill <name> was not found for <agent>."

The `skill` context source follows the same rules as a whole line. The folders each agent reads are in `docs/agent-adapters.md`. `GET /repos/:id/skills` lists the skills of all agents for the **Insert skill** picker.
- **Wrong settings:** a file that fails to parse shows an error on the page, and the daemon uses the defaults.

## 7. Changes per package

### 7.1 `core`

- `stage.ts`:
  - The `projectSettingsSchema` (zod) and the default pipeline.
  - `nextStep(steps, id)`, and `combinedState(lanes)` for the order in 3.6.
  - `applyTaskEvent(position, event, pipeline)`, where `position` is `{ stage, state, lanes }`.
- `task.ts`: new fields `stage`, `stages`, `lanes`, `stageSince`, `context`, `issue`.
- `progress.ts`: `stageProgress(task, events, pipeline)` for the progress view (7.5).
- `events.ts`: new events `stage.started`, `stage.reported`, `stage.check-failed`, `stage.approved`, `stage.passed`, `stage.reopened`, `stage.skipped`, `context.fetched`, `issue.linked`, `issue.created`.
- Tests for each move in 3.3, the gates, parallel lanes, the snapshot rule, and the migration in section 8.

### 7.2 `daemon`

- `project-settings.ts`: reads `.natamux.json` of a repository, caches it, and watches the file.
- `stage-runner.ts`:
  - Enters a stage: starts the agent or sends it the prompt, or runs the test command, or opens the pull request.
  - Enters a group: one agent per lane, a new terminal for each lane after the first.
  - Listens to `stage.reported`, finds the lane by `NATAMUX_TERMINAL`, runs the checks of 3.5, and passes or waits at the gate.
  - Listens to `agent.finished` (the `Stop` hook): without a report it moves the stage to `needs-input`.
- `stage-checks.ts`: the checks of 3.5 (file, sections, commits, clean worktree, `check` command).
- `stage-files.ts`: the folder rules of 3.4 and the `.git/info/exclude` entry.
- The `manual` and `github-issue` context sources are read in `stage-runner.ts` (`manualContext` in `stage-prompts.ts`). `skill` and `mcp` go through an agent prompt (`contextPrompt`).
- `issue-linker.ts`: `gh issue create`, and the `Closes #N` line for the pull request body (`workspace-service.openPullRequest`).
- Routes:
  - `POST /tasks/:id/stage` with `{ action: 'approve' | 'reopen' | 'skip' | 'pass' | 'fail' | 'report' | 'start', stage?, terminal?, to?, reason? }`.
  - `GET` and `PUT /tasks/:id/files/:name`.
  - `GET` and `PUT /repos/:id/settings`.
  - `POST /tasks/:id/issue`.
- `task-index.ts`: a `stage` column, so the board can group by it.
- `event-log.ts`: the `.jsonl` files, the write order and the rebuild of 3.7.
- No progress route: the web app calls `stageProgress` (core) on the task and its events (`GET /tasks/:id/events`).
- The testing command reports through the CLI:

  ```
  <command> && natamux stage pass T-0001 || natamux stage fail T-0001
  ```

### 7.3 `cli`

New commands:
- `natamux stage approve|back|skip|pass|fail <task> [--stage <id>]`. Inside an agent terminal the stage comes from `NATAMUX_TERMINAL`.
- `natamux done` now sends `stage.reported` for the stage of its terminal. From the terminal of a stage that does not run now, it is refused.
- `natamux task link <task> --issue <key> --url <url>`.
- `natamux task create --context github-issue:42`.

### 7.4 `web`

- **Task header:** the progress strip of 7.5.
- **Approve and Send back:** buttons, with the existing `a` and `r` keys.
- **Docs tab:** for each task, `context.md`, `spec.md`, `plan.md`, `test-spec.md`, readable as markdown and editable before approval.
- **Table:** a "Stage" column. The state badge reads "Plan · Waiting for approval"; in a group, "Test spec · Waiting for approval, Implement · Running".
- **Board:** columns by step, plus Done. A group is one column. A switch keeps the old "by state" columns.
- **New task and New workspace dialogs:** a context source picker (from the project settings) and a reference field (`#42`, `ABC-123`).
- **Project settings:** the **Stages** tab (preview, stage list with order, on or off and "run alongside the stage above", details with approval and prompt, skill picker, see section 6) and the **JSON** tab for the whole file, including the context sources and the tracker.
- **Issue:** a link on the task, and "Create issue" when there is none.
- **Needs me:** keeps working on states. The text names the stage.

### 7.5 Progress view

Two places show how far tasks are: a strip in each task, and a view across all tasks.

**Markers.** One marker per stage, the same everywhere:

| Marker | Meaning |
|---|---|
| Check on a green disk | Done: approved or passed |
| Tinted disk, ring in the state color, the state shape inside | Current: running, waiting for approval, needs input, failed, blocked |
| Hollow circle | Not reached yet |
| Dashed circle with a dash | Skipped |
| "×2" beside a marker | The stage ran twice, because it was sent back |

**Motion.** Motion shows only what is alive; everything else is still. The shapes are the state glyphs of `docs/ui-spec.md` 4.10; the designs that were compared are in `docs/design-icons.md` (T-0058).

| Marker | Look | Motion |
|---|---|---|
| Running | Tinted disk, ring, a full disk inside | The inner disk blinks once every 2 s, with every running glyph of the app |
| Waits for approval | Tinted disk, ring, a rounded square inside | None |
| Line into a running stage | A line in the running color | It fills toward the stage, then fades as the node blinks, every 2 s |
| Needs input, failed | Tinted disk, ring, a diamond or a triangle inside | None |
| Done | A green disk with a check | None |

- **Reduced motion** (`prefers-reduced-motion`): nothing moves. Running shows its still disk; the line into it is a full line.
- **Window without focus:** the same still look as reduced motion (`data-window="inactive"`, set by `lib/window-focus.ts`). While any endless animation runs, the browser draws every frame, so a dashboard left open on another screen used about 20% CPU.
- **With focus,** `lib/motion-ticker.ts` pauses every endless CSS animation and moves them all to the same time 8 times a second (every 125 ms). The page draws 8 frames a second instead of 120 on a 120 Hz screen. The blink and the fill have keyframes on those ticks, so they show the frames as drawn.
- **Endless motion** animates `transform` or `opacity` only. Animating `background-position` repaints every frame.
- **Colors:** the state colors of the app (`running`, `review`, `needs-input`, `failed`, `done`), in light and dark.
- **Mock-up:** the canvas "Natamux stage progress" shows both views, with a light and dark switch.

**Task progress page** (the Progress view of the details panel, beside the workspace). It shows what each stage did and the evidence that it is finished. The panel is narrow (320-560), so everything is one column.

- **Overview:** one row of figures split by thin lines, each a short label over its value, with the full meaning in a tooltip: `Stages` (done out of all, as `1/6`), `Total` (time since the task started; `Start to finish` once it is done or cancelled), `This stage` (time in the current stage, while the task is open), and `Sent back` (only when above 0). Each figure is as wide as its content, so the labels stay on one line at 320 px. No bar of stages: it redrew every second and its stripes kept the CPU busy, and the stage timeline below already shows each stage.
- **Stage timeline:** one card per stage, top to bottom, on a rail of markers.
  - Done stage: time, who approved and when, and evidence chips. **Show evidence** opens the passed checks and, for a stage that ran twice, each round with the comment that sent it back.
  - Current stage: everything the checks of 3.5 will look at, live. A parallel step shows its stages side by side, each in its own card.
  - Stage not reached: what will finish it, in one sentence ("Finished when the pull request is merged").
  - Branch: its name and one line, "Took <path>: <reason>", "Picks a path when it gets here" or "No path was taken". Under it one lane per path with a left rule. The taken lane says **Taken**. A lane not taken is one folded row (name, condition, **Not taken**, stage count) that opens to its stages, so the path that runs stays in view.
  - Only stage cards are boxes. A branch or a side-by-side step has a header, no box.
- **Evidence per stage kind:**

| Kind | Evidence shown |
|---|---|
| `context` | The source (issue number and comment count, or the skill or MCP server), `context.md` and its size |
| `agent` with `output` | The file, its size or item count (cases, steps), the first items, the checks |
| `implement` | What the agent does now (from `PreToolUse`), the commits since the stage started, files and lines changed, the checks |
| `review` | Review comments sent to the agent, the approval |
| `testing` | The command, passed and failed counts, the log of a failed run |
| `release` | The pull request, its checks, the merge, the issue it closes |

- **One column:** the overview figures in one row and the time bar, then the stages. A done or skipped stage is one line until it is opened; the current stage is always open and scrolls into view; a parallel group stacks its cards. Approve is the first button of the current stage and spans the card.
- **Below the stages:** "Context and issue" (open), "Time per stage" and "Latest events" (closed), as sections that fold.
- **Stage files** open in the Docs tab of the workspace; the panel stays open.
- **Data:** the evidence of each stage entry (`checks`, `files`, `commits`, `rounds`) is built in the web app from the task's events and stage files (`GET /tasks/:id/events`, `GET /tasks/:id/files`).

**Custom pipelines in the progress views.** Both views are drawn from the pipeline; no stage is fixed in the web code.

- **Which list:** the task page uses the task's `stages` snapshot. Names, gates and checks come from the current settings, so a renamed stage shows its new name at once.
- **Colors and markers** follow the state, never the stage. A new stage needs no color or icon.
- **Board, one section per repository,** with that repository's columns. Tasks whose `stages` differ from the current settings (made before a change) go into a sub-section "Earlier pipeline", with columns of their own, so no row is out of line.
- **Groups** of 2 to 4 stages: their columns share a band and the "Side by side" label on the board; on the task page their cards wrap.
- **Long pipelines:** the board scrolls sideways; the Task and Next columns stay in place.
- **A stage id that is gone from the settings:** a default stage keeps its default settings; a custom one is shown with its id as its name, as kind `manual`.
- **Evidence comes from the kind and the checks of a stage,** not its name. A custom `agent` stage with `output`, `sections` and `check` shows its file, its sections and its command result. A `manual` stage shows only who approved it and when.
- **"Finished when …"** for a stage not reached yet is built from its checks; the stage field `doneWhen` replaces it.

**Task progress strip** (task header):
- The steps from left to right, each with its marker, its name, and its time: time spent for a done stage, time so far for the current one.
- A parallel group is one column with its stages stacked, each with its own marker and time.
- Under the strip, one line per current stage: the stage, its state, the time so far, and its actions (Approve, Send back, open its file).
- Hover a done stage: who approved it and when. Click it: its file in the Docs tab, or the diff for Implement.

**Progress view** (dashboard, a third view beside Table and Board):
- A row per task and a column per step, one section per repository, because each repository has its own pipeline.
- Each cell holds the marker. The current cell also shows the state and the time in the stage (from `stageSince`).
- Column headers count the tasks at that step and how many wait for you.
- Tasks that wait for you come first, then the ones furthest along. Done tasks fold at the bottom ("12 done"); cancelled tasks are hidden.
- Keys as in the table: `j`/`k` move, `enter` opens, `a` approves the current stage.
- Narrow windows: each row becomes the task name over a small strip of markers.

**Data.** `stageProgress` (core) turns the task and its events into one entry per stage: `{ stage, status: 'done' | 'current' | 'upcoming' | 'skipped', state?, rounds, startedAt?, endedAt?, approvedBy? }`. The task strip computes it from the task's events. The progress view needs no events: it uses `stage`, `stages`, `lanes` and `stageSince` from the task list.

## 8. Old tasks

Task files without `stage` are read like this. Nothing is rewritten until the task changes.

| Old state | Stage | State |
|---|---|---|
| `review` | `review` | `review` |
| `done` | the last stage | `done` |
| any other | `implement` | unchanged |

- **`stages`:** old tasks get `implement`, `review`, `release`. That is the work they had before, so no old task suddenly waits for a spec.
- **`issue`:** an old task with an "Imported from <url>" line gets `issue` from that line.
- **Agents started before the change** were not told to run `natamux done`. Their next `Stop` moves the task to `needs-input` with Mark as done, instead of to review.

## 9. Build order

Separate pull requests, in this order:

1. `core`: stages, groups and lanes, settings schema, events, migration, tests.
2. `daemon` and `cli`: settings file, stage runner, stage files, event log files, routes, CLI commands.
3. Context sources: `manual`, `github-issue`, `skill`, `mcp`.
4. Tracker: GitHub issue on spec approval, manual "Create issue", `Closes #N` in the pull request.
5. `web`: progress strip and progress view, Docs tab, stage column and board, source picker, Project settings page.
6. Docs: `plan-features.md` rows, README, CLI docs.

Step 5 needs the UI pull requests #54 to #58 merged first; it builds on their components.

## 10. Open points

- **One agent session for all stages, or a new one per stage?** The plan above keeps one session for the main line (less to set up, the agent remembers), and a new one for each extra lane of a group. Bigger tasks may need a fresh session for `implement`. That can be a later stage setting (`session: "new"`). See [design-agent-context.md](design-agent-context.md), C1.
- **Two agents in one worktree:** safe in the default group, because Test spec writes only an ignored file. A custom group of two code-writing stages would clash; the settings page warns when a group has more than one stage without `output`.
- **`testing` runs before the pull request,** so CI on the pull request is not part of it. CI stays visible in `release`, as today.
- **Later:**
  - Jira and Linear issue creation.
  - Comments on the issue at each stage.
  - The `url` source.

## 11. Notes on the build

Where the code differs from the text above, or is not built yet:

- **Terminal, not stage, in the environment:** the main agent session keeps terminal 1 across stages, so the daemon maps a terminal to a stage (`NATAMUX_TERMINAL`) instead of setting the stage in the environment.
- **Release starts as ready, not as "waits for you":** it waits for its pull request to be merged, which is not shown under "Needs me". `stage.passed` or a merge finishes it.
- **Without `.natamux.json`** a repository uses the default pipeline. Tasks made before stages keep the legacy pipeline (implement, review, release).
- **Not built yet:**
  - The `url` context source, Jira and Linear issue creation, comments on the issue at each stage.
  - The Implement card does not list its commits yet; the History tab has them.
  - Stage files show as plain text, not rendered markdown.
  - A mark for stages that wait for a person, in every view.
