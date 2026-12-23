# Project settings: .natamux.json

- One file at the root of the repository. Every field is optional. Unknown fields are ignored.
- Natamux reads the file of the project folder, not the one of a task's worktree. An edit in a worktree counts once it is merged and pulled there.
- It is read again when it changes. A file with an error: Natamux uses the defaults and shows the problem in **Settings** of the project.
- New tasks get the new list of stages. Tasks on their way keep their list, but use the new prompts, gates and checks.
- The user can edit it on a screen: the gear next to the project in the sidebar, with the tabs **General**, **Stages** and **JSON**.
- Commands in the file run only after a person approved the project.

## Default pipeline

Leave `stages` out to use it. Copy it to change it:

```json
{
  "stages": [
    { "id": "context", "kind": "context", "gate": "manual", "output": "context.md" },
    { "id": "spec", "kind": "agent", "gate": "manual", "output": "spec.md",
      "sections": ["Goal", "Scope", "Out of scope", "Acceptance criteria", "Code map"] },
    { "id": "implement", "kind": "agent", "gate": "auto", "workflow": true, "ci": true },
    { "id": "agent-review", "name": "Review", "kind": "agent", "gate": "auto",
      "output": "review.md", "sections": ["Findings"], "ownShell": true },
    { "id": "release", "kind": "release", "gate": "manual" }
  ]
}
```

## Fields of a stage

| Field | Meaning |
|---|---|
| `id`, `kind`, `gate` | Required. Id: lower case words joined by `-`, unique in the file. Kinds and gates: `natamux skill stages` |
| `name` | Name on the screen |
| `prompt` | Your own prompt in place of the default one. Say in it whether the agent commits |
| `output`, `sections` | The `.md` file the stage must write in `.natamux-task/`, and its headings |
| `requireCommit`, `requireClean`, `check` | Checks after `natamux done` |
| `command` | For `testing`: the command that decides the stage |
| `agent`, `args` | Another agent, or words such as `--model sonnet`, for this stage. Not on the stage right after the context |
| `ownShell` | A terminal and a session of its own. Needs an `output` |
| `endShell` | End the agent and close its terminal when the stage is done |
| `workflow`, `ci` | Tasks may run the stage as a workflow, or check it on CI |
| `enabled` | `false` keeps the stage in the file but out of new tasks |
| `doneWhen` | The text shown before the stage starts |

- A prompt can use `{id}`, `{title}`, `{description}`, `{dir}` (the folder `.natamux-task`), `{ref}` and `{skill:name}`.
- Natamux adds the line about `natamux done` itself. When the agent must not run it, for example after a send back, the prompt must say so.
- Ids of the catalog, which bring their own settings and, for most agent stages, a prompt: `research`, `clarify`, `spec`, `ux-design`, `architecture`, `threat-model`, `plan`, `test-spec`, `implement`, `agent`, `migration`, `refactor`, `docs`, `i18n`, `lint`, `self-review`, `security`, `performance`, `accessibility`, `agent-review`, `review`, `testing`, `e2e`, `qa`, `design-review`, `changelog`, `staging`, `release`.

## Rules of the pipeline

- Exactly one `context` stage, first and always on. At most one `release` stage, last.
- A group is `{ "id", "parallel": [2 to 4 stages] }`, only of kinds `agent` and `manual`.
- A branch is `{ "id", "paths": [2 to 4 paths] }`. It is not the first step and not right after another branch. A path is `{ "id", "when", "stages" }`. Only the last path can leave out `when`. No branch, `context` or `release` inside a path.
- Conditions: `{ "type": "output", "file", "section", "contains" }`, `{ "type": "command", "run" }`, `{ "type": "label", "label" }`. `"not": true` on the path turns it around.

Tests by a command, a review by Codex, and a path by label:

```json
{
  "stages": [
    { "id": "context", "kind": "context", "gate": "manual", "output": "context.md" },
    { "id": "implement", "kind": "agent", "gate": "auto", "requireCommit": true },
    { "id": "testing", "kind": "testing", "gate": "auto", "command": "make test" },
    { "id": "agent-review", "kind": "agent", "gate": "auto", "output": "review.md",
      "sections": ["Findings"], "ownShell": true, "agent": "codex" },
    { "id": "by-label", "paths": [
      { "id": "by-hand", "when": { "type": "label", "label": "manual test" },
        "stages": [{ "id": "qa", "kind": "manual", "gate": "manual" }] },
      { "id": "read", "stages": [{ "id": "review", "kind": "review", "gate": "manual" }] }
    ] },
    { "id": "release", "kind": "release", "gate": "manual" }
  ],
  "agents": { "maxSendBacks": 2 }
}
```

## Other fields

| Field | Default | Meaning |
|---|---|---|
| `context.sources` | `manual`, `github-issue` | Where a task gets its context. Also `skill` (`name`, `skill`) and `mcp` (`name`, `prompt`) |
| `tracker.type` | `github` | `none` turns issues off |
| `tracker.createIssue` | `manual` | Also `never`, `on-spec-approved`, `on-pr` |
| `tracker.linkInPr` | `true` | The pull request closes the issue |
| `git.branchName` | `{project}/{id}-{slug}` | The branch of a new task |
| `agents.permissionMode` | `auto` | `ask`: agents start without the flag that skips permission questions |
| `agents.maxSendBacks` | no limit | Send backs by an agent or CI before the task waits for the user |
| `agents.pauseIdleAfterMinutes` | `30` | Pause an idle agent. `0`: never |
| `agents.maxRunningAgents` | `0` (off) | New stages wait while this many agents work, in all projects |
| `agents.maxOpenSubtasks` | `5` | Open subtasks of one task, 1 to 20 |
| `agents.askParentMinutes` | `15` | When a question to a parent goes to the user |
| `agents.subtaskIdleMinutes`, `agents.subtaskQuietMinutes` | `0` (off) | Tell the parent about a subtask that may be stalled |
| `agents.subtaskReviewNotice` | `false` | Tell the parent when a subtask waits for the user's review |
| `agents.waitForMergedSubtasks` | `false` | The parent also waits for the pull requests of its subtasks |
| `agents.programs` | none | Your own program names that run a known agent, such as `{ "my-claude": "claude-code" }` |

```json
{
  "context": {
    "sources": [
      { "type": "manual" },
      { "type": "mcp", "name": "Jira", "prompt": "Read ticket {ref} with the Jira MCP server. Write a summary to {dir}/context.md." }
    ]
  },
  "tracker": { "type": "github", "createIssue": "on-spec-approved" },
  "git": { "branchName": "{project}/{id}" },
  "agents": { "permissionMode": "ask", "maxOpenSubtasks": 3 }
}
```

## Setup script

`.natamux-setup` (macOS, Linux; run with `sh`) or `.natamux-setup.ps1` (Windows) at the root of the repository runs once in Terminal 1 of each new worktree, for example to install packages. The agent of a subtask waits for it.

## Cleanup script

`.natamux-cleanup` (macOS, Linux; run with `sh`) or `.natamux-cleanup.ps1` (Windows) at the root of the repository runs in the worktree before a workspace is removed, for example to stop containers. It gets `PORT` and `NATAMUX_TASK_ID`, and at most 2 minutes. Until the removal is over, no terminal or agent starts in the workspace. It must stop only what belongs to its own task. The first time it fails, the workspace stays; the next removal goes on even if it fails again.

All fields and limits: https://natamux.dev/docs/reference/configuration/
