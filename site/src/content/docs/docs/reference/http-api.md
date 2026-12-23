---
title: HTTP API
description: A short overview of the daemon's HTTP API, for scripting.
sidebar:
  order: 5
---

:::caution
The API may change before version 1.0.
:::

The daemon owns all task state. The dashboard, the `natamux` command and the agents' hooks all use this API.

## Base URL and auth

- Base URL: `http://127.0.0.1:4317` by default (`NATAMUX_PORT` changes the port). In the Docker test stack, the API is also under `/api` on the published port.
- Send the token in a header on every request:

  ```sh
  curl -H "Authorization: Bearer $NATAMUX_TOKEN" http://127.0.0.1:4317/tasks
  ```

- `GET /health` needs no token and answers `{"status":"ok"}`.
- A wrong or missing token gets 401.

### The agent token

The terminals of each task get that task's own token, the agent token, in `NATAMUX_TOKEN`. It looks like `T-42.<secret>`. The daemon keeps it in memory only, so after a daemon start new shells get new tokens. Deleting the task ends its token at once. When the task becomes Done or Cancelled, its token ends 60 seconds later, together with the terminal tickets it asked for. When the token ends, its open `/events` socket and the terminal sockets opened with its tickets close (close code 4401); a task reopened before then keeps it, and new shells of a task reopened later get a new token. Agents and the `natamux` command in a task terminal use it, so the history shows what an agent did.

Every route has a name for what it does (for example `task.read.own` or `git.push.own`). A route without one answers 403 to the agent token, so a new route stays closed until it gets one. The agent token of a task may call only:

- the routes under `/tasks/<its id>` that have a name, so not `DELETE`, `fan-out` or `ci-approve`;
- reads of its direct subtasks: `GET /tasks/<id>` gives only `id`, `title`, `state`, `stage`, `parentId`, `pr`, `prStatus`, `stageSince`, `branch` and `summary`; the events, review comments, files and attachments of the subtask are readable as for the desktop;
- `GET /tasks`: its own task in full and its direct subtasks in the short form above. Other tasks are not listed;
- `GET /jobs`, `/activity`, `/usage`, `/diffstats` and `/workspaces/preparing`, with only the rows of its own task;
- `GET /repos`: only the id and name of its own task's project, no folders. `GET /repos/:id/settings`, `/repos/:id/skills`, `/git/branches` and `/git/remote-branches` only for that project; another project answers 403;
- `GET /events`: only the messages of its own task, and the task messages (`task.created`, `task.updated`, `task.changed`) of its direct subtasks, each with only the short form above and no event. `jobs.changed`, `repos.changed` and `limits.changed` are not sent;
- `POST /tasks` with `parentId` set to its own task. A `repo` other than the parent's, or a `dependsOn` outside its own task and its direct subtasks, answers 403. A subtask's token cannot make subtasks (400);
- `POST /tasks/<id>/workspace` and `POST /tasks/<id>/agent` of a direct subtask, to make its workspace and start its agent (`subtask.start`). Another task's subtask answers 403;
- `POST /tasks/<id>/tell` (`subtask.tell`), `POST /tasks/<id>/cancel` (`subtask.cancel`) and `POST /tasks/<id>/back` (`subtask.back`) of a direct subtask. Its own task and any other answer 403;
- `PATCH /tasks/<its id>`: `dependsOn` only on its own task and its direct subtasks; `repo` or `parentId` in the body answers 403;
- `POST /hooks/:agent`. The hook is for the token's task; the `X-Natamux-Task` header and the folder are not used;
- `POST /limits/:agent`, which `natamux statusline` sends for Claude Code.

`GET /templates` and `GET /limits` answer 403: they have no task to cut them to. Everything else answers 403 `forbidden`, and the daemon log gets one line `agent-api: denied <action> <route> task=<own task>`, with no body, query or token, and with control characters escaped. With the audit log on, every refusal of an agent token also writes one `agent-api.denied` line to it, also one a route makes after this check. At most two requests with a large body (`POST /tasks`, `POST /workspaces`, `PUT /tasks/:id/file`) are read at once; others wait.

In Strict mode with `agentApi.mode: scoped`, the agent token gets only these actions: `task.read.own`, `task.update.own`, `event.post.own`, `stage.report.own`, `hook.post`, `limits.post`, `subtask.create`, `subtask.read.status` (also `GET /tasks/<its id>/subtasks`), `terminal.ticket.own`, `files.rw.own`, `workspace.commit.own`, `agent.message.own`, `question.ask.own` and `question.answer.own`. `agentApi.grants` can add `git.push.own`, `pr.create.own`, `issue.create.own`, `agent.start.own`, `agent.reopen.own`, `workspace.create.own`, `rollback.own`, `subtask.read.workspace` (the files of direct subtasks), `events.subscribe`, `repo.read.own`, `tasks.list`, `subtask.start` (make the workspace of a direct subtask and start its agent), `subtask.tell`, `subtask.cancel` and `subtask.back`. With `requireHumanForPush` (the default), `git.push.own` is never given. The dashboard reads (`/jobs`, `/activity`, `/usage`, `/diffstats`, `/workspaces/preparing`) answer 403, and `GET /events` takes the agent token only in the `Authorization` header, not in `?token=`. The push, pull request and issue routes check the grant again in their handler.

With the agent token:

- `POST /tasks/:id/events` records `source: agent`, whatever `source` the request names.
- Stage actions record `source: agent`. Every send-back by the agent counts for `maxSendBacks`, with or without a `terminal`.
- These answer 403 `forbidden` and change nothing:
  - `POST /tasks/:id/events` with `review.approved`, `stage.approved`, `stage.passed`, `stage.skipped` or `state.overridden`, and with the events only the daemon sends: `stage.checked`, `stage.started`, `stage.reopened` and `pr.merged`
  - `POST /tasks/:id/fan-out`
  - `POST /tasks/:id/stage` with `approve`, `skip` or `pass`. The one exception: the script of a command stage passes it with a one-time ticket in the `X-Natamux-Stage-Ticket` header
  - `PUT /tasks/:id/ci`, `PUT /tasks/:id/resume`, `PUT /tasks/:id/skip`, `PUT /tasks/:id/workflow`
  - `PUT /repos/:id/settings`
  - `GET /repos/:id/trust`, `POST /repos/:id/trust`

To do these from a script, use the daemon's own token, not the one in a task terminal.

`POST /tasks/:id/stage` with `report` for a stage that has a `command` answers 409 `conflict` and changes nothing: such a stage passes when its command passes.

## Main endpoints

| Method and path | Meaning |
|---|---|
| `GET /tasks?state=<state>` | List tasks. A subtask that asked its parent has `questions`: `[{ id, message, at }]`, the ones with no answer yet. A task with a stage held by `agents.maxRunningAgents` has `slotStages`: the ids of the stages that wait. `startedWith` has the tasks of `dependsOn` that were done when an agent stage started: they do not hold a later stage |
| `POST /tasks` | Create a task (`title` is required). Optional `labels` (a list of strings) are normalised: trimmed, lower case, inner spaces joined, empty and repeated names dropped. More than 10 labels, or a label over 24 characters, answers 400. An optional `model` is passed to the task's agent as `--model`; see [Models](#models). When a stage of the new task will not get it, the answer also has `modelNote`, a sentence that names those stages. An optional `stages` (a list of step ids of the project, such as `["implement", "agent-review"]`) gives the task only those steps; a group or branch id takes the whole group or branch, and the id of a stage inside a group or branch takes only that stage. An unknown id, a stage that is off, ids out of project order or repeated, or `stages` with `mode: "single-agent"` answer 400. With `parentId`, a parent that has 5 open subtasks (`agents.maxOpenSubtasks`) answers 409. An optional `terminal` (a terminal name, such as `"8"`) is used only with `parentId`: it is the terminal of the agent that made the subtask, stored as `parentTerminal`, and notices for the parent come to it. A bad name answers 400. An optional `key` (1 to 100 characters) is also used only with `parentId`: when the parent has an open subtask made with that key, the answer is that subtask and no task is made; with another title it answers 409 |
| `GET /tasks/:id` | One task |
| `GET /search?text=<text>` | Search the title, notes, summary and stage files of every task: `{ hits, more }`, the task with the newest update first. Each hit is the first line with the text in one place: `id`, `title`, `place` (`title`, `notes`, `summary` or the name of a stage file), `line` (from 1) and `text`. Case does not count. `limit` is 1 to 100 (default 20). `more` is true when the search stopped at the limit or after 10 seconds. Answers 400 for an empty text or a bad limit. An agent token gets 403 |
| `DELETE /tasks/:id` | Delete the task, its notes and its history. A workspace and its branch are removed too, also when the branch has commits that are not merged. Answers 409 when that workspace has changes that are not committed, and the task, the worktree and the branch stay. Answers 409 too the first time the [cleanup script](/docs/concepts/workspaces/#cleanup-script) fails. `?force=true` discards those changes and deletes anyway |
| `PATCH /tasks/:id` | Change `title`, `description`, `priority`, `labels` (same rules as on create, but labels the task already has are kept even when over the limits, and the 10 label limit applies only when the list grows), `dependsOn` or `model`. A `model` of `null` or `""` clears it |
| `GET /tasks/:id/subtasks?state=<state>` | The direct subtasks of a task: `{ tasks }`. `state` is optional. An agent token gets each in the short form of a subtask |
| `GET /tasks/:id/events` | The event log of a task |
| `POST /tasks/:id/events` | Send an event `{ source, type, payload? }`. Answers `{ task, accepted }`. `agent.resumed` answers 409 when the text it types could not go in, as there is unsent text or a dialog in the agent's terminal |
| `POST /tasks/:id/stage` | A stage action `{ action, stage?, terminal?, to?, reason? }`. Actions: `approve`, `reopen`, `skip`, `pass`, `fail`, `report`, `start` |
| `PUT /tasks/:id/ci` | Whether a stage waits for CI before it passes `{ stage, on }`. Answers 400 when the stage does not offer it |
| `PUT /tasks/:id/resume` | Whether a stage that a plan limit stopped resumes by itself after the limit resets `{ stage, on }`. Answers 409 when the stage did not fail at a plan limit, or when its reset time is unknown or over |
| `PUT /tasks/:id/skip` | Whether a stage not reached yet is skipped when the task reaches it `{ stage, on }`. Answers 400 when marking the current stage or an earlier one or the context stage, and for any change on a task that is over |
| `PUT /tasks/:id/workflow` | Whether a stage runs as a workflow the next time it starts `{ stage, on }`. Answers 400 when the stage does not offer it or the agent is not Claude Code |
| `POST /tasks/:id/workspace` | Create the worktree and branch. Body `{ base?, branch? }`. `branch` is 1 to 255 characters and a valid branch name, else 400. Answers 409 when a local branch of that name is checked out in another worktree, and for a `mainCheckout` task that was detached |
| `DELETE /tasks/:id/workspace?deleteBranch=true` | Remove the worktree. Answers 409 when it has changes that are not committed; `&force=true` discards them and removes anyway. Answers 409 too the first time the [cleanup script](/docs/concepts/workspaces/#cleanup-script) fails, also with `force`; the next request removes the worktree. The request takes as long as the script, at most 2 minutes. Until it ends, a start of an agent or a terminal of the task is refused. A `mainCheckout` task is only detached: its terminals end and its stage files are archived; the folder, its changes and its branch stay |
| `POST /tasks/:id/agent` | Start an agent `{ agent?, stage?, prompt?, base?, branch? }`. Without `agent`, the task goes on with the agent it has. On a stage that stopped, another `agent` takes the place of the one before it; `stage` limits that to one stage of a group. `branch` works as on `POST /tasks/:id/workspace`, for a task without a workspace. Answers `{ task }`, with `waitsForSetup: true` when the agent starts only after the setup script of the workspace, or `waitsForSlot: true` when it waits because of `agents.maxRunningAgents`. When an agent runs in the task already, it gets the `prompt`: `queued: true` says that it is typed at the next idle of that agent, and `started: true` beside it that this call started the agent: it made the workspace, or the picked `agent` took over. Answers 409 when the agent waits for an answer, or cannot get the prompt now ([when](/docs/reference/cli/#agent-start)), when the stage went on before the picked `agent` could take over, and to an agent token when the task is done or cancelled |
| `POST /tasks/:id/agent/reopen` | Start the agent of Terminal 1 of a done or cancelled task again, on its last session: `{ task }`. The task keeps its state. Answers 409 when the task is not finished, has no workspace or no agent, or an agent runs in Terminal 1 |
| `GET /tasks/:id/changes` | Files changed in the workspace since the last commit. `?scope=branch`: since the commit where the branch left its base (the parent's branch for a subtask, else the default branch), committed or not; 409 when there is not exactly one such commit. The answer is kept for 5 seconds; `?fresh=1` reads git now |
| `GET /tasks/:id/ignored-files` | What git ignores in the worktree and a removal deletes with it: `{ names, total }`. `names` holds the first five, a folder with `/` at its end. Build folders such as `node_modules`, links and the files Natamux writes are left out; what the archive of the stage files does not keep, such as `.natamux-task/shots/`, is in it. Empty for a task in the main checkout. Answers 409 when git fails or takes more than 5 seconds. An agent token cannot call it |
| `GET /tasks/:id/graph` | The history of the task branch next to the base branch. Kept and `?fresh=1` as for changes |
| `GET /tasks/:id/commits/:hash` | What one commit changed: `{ patch, truncated }`. `patch` is the text of `git show` with the list of files, cut to 1 MB when `truncated`. `hash` is a commit hash of 7 characters or more |
| `POST /tasks/:id/commit-message` | A commit message for the changes, by the task's agent: `{ message, source, agent, reason? }`. `source` is `draft` when the agent failed and the message is a simple one; `reason` says why. Answers 409 when nothing changed |
| `POST /workspaces` | Make a task with a worktree and optionally start an agent. The body can have `base` and `branch`. With `worktree: false`, the task works in the project folder (the main checkout): its `workspace` is that folder, `branch` the branch checked out there, and `mainCheckout` is `true`; nothing is checked out, `base` and `branch` are not used, and the agent starts at once. Answers 409 and makes no task when another open task of the project works in its main checkout. Set `mode` to `single-agent` with a known `agent` for only Context and Agent; omit it for the project's full pipeline. An optional `model` is passed to the task's agent as `--model` (see [Models](#models)). Optional `labels` follow the same rules as in `POST /tasks`. An invalid branch, mode, model or labels list answers 400 and no task is made. Answers 202 with the task as soon as it is made; the worktree and agent come after (see `workspace.preparing`) |
| `GET /workspaces/preparing` | The workspaces being made, and the step of each: `{ preparing: { "T-0001": "checkout" } }` |
| `POST /hooks/:agent` | Where an agent's hook posts. Always answers `200 {}` for a known agent |
| `GET /repos` | Projects Natamux manages, and the daemon's worktree folder: `{ repos, worktreesDir }`. A project with its own worktree folder has `worktreesDir`. Each project has `trusted`: whether its commands are approved. When the last pull request check of a project failed, the answer also has `githubFailures: { "<project id>": { error, lastGoodAt } }`: the first line of the error, and the time of the last check that worked, left out when none did since the daemon started |
| `POST /repos` | Add a project `{ path, name?, worktreesDir? }`. `worktreesDir` is an absolute folder for the project's worktrees; it is made when missing. Answers 400 when it is not absolute or cannot be made |
| `PUT /repos/order` | Save the order of the projects `{ ids }`: every project id once, in the new order. Answers 204 and sends `repos.changed`. Answers 409 `conflict` when the ids are not the projects the daemon has (one was added or removed since you read the list) |
| `PATCH /repos/:id` | Rename a project `{ name }`. The name is trimmed and has 1 to 100 characters. Only the name changes: the id, the folder, the tasks and the branches stay. Answers `{ repo }` and sends `repos.changed`. Answers 400 for a bad name and 404 for an unknown project. Daemon token only: an agent token gets 403 |
| `DELETE /repos/:id` | Forget a project. Any project can be removed. Answers 409 while it has workspaces |
| `GET /repos/:id/settings` | The settings of a project: `settings`, `error`, `path`, `text` (the text of `.natamux.json`, or `null` without a file) and `version` (`none` without a file) |
| `PUT /repos/:id/settings` | Save the settings to `.natamux.json`. Send the version you read in the header `If-Match: <version>`. Answers `{ settings, version }`. Answers 409 `conflict` when the file changed since that version. Keys of the file that Natamux does not know are kept. The saved commands count as approved, unless a setup script or an agent config file changed since the last approval. Such a save approves only that content: it does not cover later changes the way `POST /repos/:id/trust` does |
| `GET /repos/:id/trust` | The commands of a project that run on this machine: `{ trusted, covered, hash, commands, setup, agentFiles }`. A command is `{ where, text }`; a setup script, a cleanup script (both in `setup`) or an agent config file is `{ file, text }`. A project with no commands is `trusted`, and so is a project you approved once, also after a change (Strict mode: only the approved content). `covered` is `true` once you approved the project with `POST`, and always in Strict mode. While it is `false` the app asks once per project: after you add it, before Start a task, and in the project settings. A client that gets no `covered` (an older daemon) reads it as `true`. With `?task=<id>` it reads that task's worktree and adds the changed files |
| `POST /repos/:id/trust` | Approve the commands `{ hash }`, with the hash `GET` gave. Answers the new view. Answers 409 `conflict` when the commands changed since. With `?task=<id>` it approves that task's worktree; outside Strict mode this is also the one approval of the project |
| `GET /security` | Strict mode: `{ strict, keys, ignored, warning, isolation, network, machineStrict, removeMergedWorkspacesDays }`. Each key is `{ value, blocked, reason }`. `isolation` is `{ mode, backend, abi, ok, reason }` for this daemon run. `network` is the state of the `network` key of `security.json` (see [Network settings](/docs/help/security-review/#network-settings)). `machineStrict` is true when the settings file of the machine forces Strict mode. `removeMergedWorkspacesDays` is the number of days after which [the workspaces of merged tasks](/docs/concepts/workspaces/#remove-the-workspaces-of-merged-tasks-by-age) go; 0 is never. Any token may read it, also an agent token |
| `PUT /security` | Save Strict mode with a body in the shape of `security.json`. `isolation`, `network`, `data` and `removeMergedWorkspacesDays` stay as they are when the body leaves them out. Exception: when the file was changed by hand since the last save, such a save turns `removeMergedWorkspacesDays` and `data.retentionDays` off. Daemon token only: an agent token gets 403. Answers 400 for a key looser than its Strict value, else the new state. Sends `security.changed` |
| `GET /mobile` | The phone page: `{ on, port, hosts, running, devices }`. Daemon token only |
| `PUT /mobile` | Change `on`, `port` (1024 to 65535) and `hosts`; the listener starts, moves or stops at once. Answers 403 for `on: true` in Strict mode. Daemon token only |
| `POST /mobile/pairing` | A one-use pairing code: `{ code, endsAt }`, valid 5 minutes. 409 while mobile is off. Daemon token only |
| `GET /mobile/devices` | The paired phones: `{ devices: [{ id, name, createdAt, lastSeen }] }`. Daemon token only |
| `DELETE /mobile/devices/:id` | Revoke a phone; its next request gets 401. Daemon token only |
| `GET /support-bundle` | The support bundle: `{ createdAt, daemonVersion, os, arch, uptimeSecs, security, tasks, log }`, no task text. Daemon token only: an agent token gets 403 |
| `GET /repos/:id/skills` | The skills of every agent for the project: `{ skills, notices }`. A skill is `{ name, description, origin, agents, path }`, and `origin` is `project`, `plugin` or `user`. A notice says, for example, that a plugin is on but not installed |
| `POST /tasks/:id/launch-check` | The check that `natamux repo verify-launch` makes. Body `{ digest }`. Answers `{ ok: true }` while the task's worktree still has the approved digest, 409 `conflict` after any change, 400 without a `digest` |
| `POST /tasks/:id/stages/:stage/ci-approve` | Approve the exact tree of a CI push under Strict `ciPush: approved-snapshot`. Body `{ tree }` (1 to 64 characters). Answers `{ task }`. Another tree than the one waiting answers 409 and starts nothing. Daemon token only: an agent token gets 403 |
| `GET /limits` | The plan limits each agent told last, without windows that have reset: `{ limits }`. An agent token gets 403 |
| `GET /tasks/:id/symbols?query=<text>` | Go to Symbol in Workspace: search the code index of the worktree. Optional `types` (the file types the app adds) |
| `GET /tasks/:id/symbols/definitions?name=<name>` | Where a name is defined. More query fields (`want`, `class`, `selfClass`, `callClass`, `callName`, `from`, `types`, `propClass`, `propName`, `withLine`) narrow the lookup |
| `GET /tasks/:id/symbols/usages?name=<name>&kind=<kind>` | Where a name is used. `kind` is `class`, `function`, `method`, `const`, `property` or `other`. Optional `class`, `path`, `row`, `column`, `after`, `types` |
| `GET /tasks/:id/symbols/state` | How far the code index of the worktree is: `state` is `none`, `building` or `ready`, or `off` while the code index is turned off |
| `PUT /symbols/types?types=<list>` | The app sends its custom file types, so the index is built with them at once. Answers `{}` |
| `PUT /symbols/enabled?on=true\|false` | Turns the code index on or off (**Settings → Editor → Code index** in the app; off after an install). Off: the daemon builds no index and drops the ones in memory; the index files stay. On: every project and live worktree is indexed again, from the kept files. Another `on`, or none: 400. Answers `{}`. Not for agents. While it is off, the three lookup routes above (`/symbols`, `/symbols/definitions`, `/symbols/usages`) answer 409 with `The code index is off` and build nothing |

The task is named in a hook by the `X-Natamux-Task` header. The `X-Natamux-Terminal` header names the terminal.

### Models

A task's `model` is optional; without it the agent uses its own default. It is 1 to 100 characters of `A-Z a-z 0-9 . _ - : / @ [ ]`, after trimming, and does not start with `-`. Anything else answers 400 `invalid_request` with the issue at `["model"]`, and `POST /tasks` and `POST /workspaces` make no task. Natamux keeps no list of model names: a well-formed but wrong name reaches the agent, which reports it.

The daemon adds `--model '<model>'` when it starts the task's agent, a built-in agent or a custom one on a built-in base. A stage with another agent gets none, and a stage whose `args` name a model (`--model`, `--model=`, `-m`) keeps its own.

## More endpoints

Files, git, GitHub, terminals and templates.

| Method and path | Meaning |
|---|---|
| `GET /tasks/:id/files` | The stage files of a task: `{ files }` |
| `GET /tasks/:id/files/:name` | One stage file, such as `spec.md` or `report.html`: `{ name, text }`. A name has letters, digits, `-`, `_` and dots, and does not start with a dot. Up to 1 MB. Answers 404 when it does not exist |
| `GET /tasks/:id/files/:name/raw` | The bytes of one stage file, up to 20 MB. An image (png, jpeg, gif, webp) comes with its type; any other file comes as a download. Answers 404 when it does not exist |
| `PUT /tasks/:id/files/:name` | Replace a stage file `{ text }`, for example to fix the spec before you approve it |
| `GET /tasks/:id/attachments` | The files attached to a task: `{ attachments }` |
| `GET /tasks/:id/attachments/:name` | One attachment. Images come with their type, any other file downloads |
| `GET /tasks/:id/ended-shells` | The last screens of the terminals of a done or cancelled task: `{ shells }`. Each has `name`, `agent`, `stage`, `session` (the agent's last session, or null), `endedAt` and `text` |
| `GET /tasks/:id/changes/file?path=<file>` | The diff of one changed file. `&scope=branch` as for the list. `contentId` stands for the content of the file now, for the viewed marks |
| `GET /tasks/:id/viewed-files` | The files marked as viewed: `{ files }`, each with `path` and `changed` (true when the file is not as it was when it was marked). Not for the agent token |
| `PUT /tasks/:id/viewed-files` | Mark one file `{ path, contentId }`, with the `contentId` of the diff you read, or null to take the mark away: `{ files }`, every mark. Not for the agent token |
| `GET /tasks/:id/changes/image?path=<file>&side=original\|modified` | One side of a changed image. `&scope=branch` as for the list |
| `GET /tasks/:id/blame?path=<file>&side=original\|modified` | Who last changed each line: `{ path, tracked, commits, runs }`. `modified` (the default) is the file in the worktree, `original` a changed file at the last commit, or with `&scope=branch` where the branch left its base. Each commit has `sha`, `author`, `time` (unix seconds), `tzOffset` (the author's minutes east of UTC) and `summary`; a line not committed has a sha of 40 zeros. Each run is `{ start, count, commit }`: lines from `start` (0-based) and the index of their commit. `tracked` is false, with no runs, for a file git does not track. Answers 413 for a file larger than 1 MB |
| `GET /tasks/:id/tree?path=<folder>` | One folder of the worktree: `{ entries }`. No `path` is the root. `.git` is never listed |
| `GET /tasks/:id/tree/files` | Every file of the worktree that git tracks or would add, sorted: `{ files, truncated }`. Ignored files are left out. At most 20,000 paths; `truncated` is true when there are more. An agent token cannot call it |
| `POST /tasks/:id/search` | Search the text of the worktree files. Body `{ term, matchCase, wholeWord, regex, mask, folder }`; `mask` is a file mask such as `*.rs, !*_tests.rs`, `folder` a worktree folder with `/`. Answers `{ files, matchCount, fileCount, truncated }`. Each file has `path`, `version` (sha256) and `matches` (a line each: `line`, `column`, `start`, `end`, `lineStart`, `lineText`, `ranges`, `starts`). `truncated` is null, `matches`, `files` or `time`. 400 for an empty term, a bad regex (`bad_regex`) or a bad folder. An agent token cannot call it |
| `POST /tasks/:id/replace` | Replace matches. Body: the search fields, `with`, `preserveCase` and `files: [{ path, version, starts }]` (1 to 1000 files; `starts` are the byte starts of the matches to replace, left out for all). Answers `{ files }`, one entry per file with `path`, `replaced`, `version` and `skipped` (null, `changed`, `too_large`, `unreadable` or `write_failed`). A file whose `version` is not the one on disk is skipped. An agent token cannot call it |
| `GET /tasks/:id/file?path=<file>` | One file of the worktree: `{ path, text, binary, tooLarge, version }` |
| `PUT /tasks/:id/file?path=<file>` | Save a file that exists `{ text }`, with the `version` you read in `If-Match`. Answers 409 when the file changed since |
| `POST /tasks/:id/agent/message` | Paste a comment into the agent's terminal `{ text }`. Answers 409 when no agent runs there, the agent shows a menu or still starts, or there is unsent text |
| `POST /tasks/:id/questions` | A subtask asks its parent `{ message, to: "parent", escalate?, terminal?, stage? }`: `{ question: { id }, held? }`, status 201. `held` is why the parent does not get it at once, such as `running` or `unsent-text`. `message` is 1 to 2000 characters. Answers 409 when the task has no parent |
| `POST /tasks/:id/answers` | Answer a question of a subtask of this task `{ question, answer }`: `{ answered, by }`. `answer` is 1 to 4000 characters. The first answer wins: a later one answers `answered: false` and who answered (`parent`, `owner` or `terminal`). With `{ question, toOwner: true }`, the question goes to the owner now, as after the timeout: `{ answered: false, toOwner: true }`, or who answered it before. Answers 404 for an unknown question |
| `POST /tasks/:id/tell` | Queue a message `{ text }` for the agent of this subtask: `{ queued: true }`, status 201. `text` is 1 to 4000 characters. It is typed at the next idle of the agent. Answers 409 when the task is no subtask, or is done or cancelled |
| `POST /tasks/:id/cancel` | Cancel this subtask: `{ task, next? }`. `next` is one line about the open tasks that depend on it: those that never start now, and those that started already and go on. With an agent token, only subtasks of the same parent. Answers 409 when the task is no subtask, or is done or cancelled already |
| `POST /tasks/:id/back` | Send this done subtask back to the agent stage `to` `{ to, text }`: `{ task }`. `text` is 1 to 4000 characters, for the agent of that stage. Only for the agent token of the parent: any other caller gets 403. Answers 400 when `to` is no agent stage of the task, and 409 when the subtask is not done, its pull request is merged, its workspace is gone, a task it depends on is not done, the parent is done or cancelled or has no place for one more open subtask, or `agents.maxSendBacks` is reached |
| `GET /tasks/:id/review-comments` | The review comments of the task: `{ comments }`, by file then line. Each has `id` (`c1`, `c2`, …), `path`, `side` (`old` or `new`), `start` and `end` (1-based lines; both 0 for the whole file), `quote`, `body`, `state` (`draft`, `sent` or `resolved`), `createdAt`, `sentAt`, `resolvedAt` and `outdated` (true when the quoted code is gone). Each comment follows its code when the file changes |
| `POST /tasks/:id/review-comments` | Add a draft `{ path, side, start, end, body }`: `{ comment }`, status 201. `body` is 1 to 5000 characters. Answers 400 for lines outside the file or `end` before `start` |
| `PATCH /tasks/:id/review-comments/:cid` | Change a comment `{ body?, state? }`: `{ comment }`. `body` only while it is a draft. `state` is `resolved` (from `sent`) or `sent` (from `resolved`). Answers 409 otherwise, 404 for an unknown id |
| `DELETE /tasks/:id/review-comments/:cid` | Delete a comment in any state. Answers 204 |
| `POST /tasks/:id/review-comments/send` | Write `.natamux-task/review-comments.md`, paste one prompt into the agent's terminal and mark every draft `sent`: `{ task, comments }`. Answers 409 when there is no draft, no agent runs there, the agent shows a menu or still starts, or there is unsent text |
| `POST /tasks/:id/review-comments/send-back` | Send the task back to the stage `to` with every draft `{ to, reason? }`: `{ task, comments }`. Writes `.natamux-task/review-comments.md`, adds the prompt to read it after `reason`, and marks the drafts `sent` once the send back is accepted. `reason` is 1 to 20000 characters. Answers 409 when there is no draft, or the agent of that stage shows a dialog or has unsent text in its terminal, and 400 when `to` is no earlier stage of kind `agent`. Not for the agent token |
| `POST /tasks/:id/commit` | Commit all changes `{ message }` |
| `POST /tasks/:id/rollback` | Put changed files back as they are in the last commit `{ paths }` (1 to 5000): `{ files }`. A new file is deleted. Answers 404 for a path that is not changed, and 409 for a conflict; then nothing changes |
| `POST /tasks/:id/rollback/undo` | Bring back the files of the last rollback as they were before it: `{ files }`. Answers 409 when there is nothing to undo |
| `POST /tasks/:id/push` | Push the task branch |
| `POST /tasks/:id/pull-request` | Open the pull request: `{ task }` |
| `POST /tasks/:id/pull-request/refresh` | Ask GitHub now for the state of the pull request, instead of waiting for the next check |
| `POST /tasks/:id/issue` | Open a GitHub issue for the task now |
| `PUT /tasks/:id/issue` | Link an issue that exists `{ provider, key, url }` |
| `POST /tasks/:id/fan-out` | Run more tries of a task `{ count, start? }`. `count` is 1 to 5 |
| `GET /tasks/:id/terminals` | The open terminals of a task: `{ terminals, agents, lanes, programs, restoring, closing, reserved, shells }`; `shells` maps each open terminal to its shell id; `reserved` lists the terminal names the task's stages may use, which **New terminal** never takes |
| `DELETE /tasks/:id/terminals/:terminal` | Close one terminal. `:terminal` is its number |
| `POST /tasks/:id/terminal/ticket` | A one-time ticket for the terminal WebSocket |
| `GET /templates` | The saved task templates: `{ templates }` |
| `POST /templates` | Save a template |
| `POST /templates/:id/tasks` | Make a task from a template: `{ title, repo?, labels? }`. `labels` are added to the template's. Over 10 labels, the extra template labels are dropped, never the ones you send |
| `GET /github/issues?repo=<id>` | The open issues of a project: `{ issues }` |
| `POST /github/issues/import` | Import issues as draft tasks `{ numbers, repo? }`. Up to 100 numbers |
| `GET /git/branches?repo=<id>` | The branches of a project, for **Branch from** |
| `GET /git/remote-branches?repo=<id>` | The branches of `origin` as `{ branches: ["origin/<name>"] }`, also ones never fetched. Asks `origin` over the network; no `origin` remote gives an empty list |
| `GET /activity` | What the agent of each task does now, from its last hook |
| `GET /usage` | Tokens and estimated cost of each task: `{ usage: { "<taskId>": { tokens, costUsd, unpricedModels, stages: [{ stage, agent, model, input, cacheRead, cacheWrite, output, costUsd }] } } }`. `costUsd` is an estimate at API list prices, `null` when no row has a price. `stage` is `""` for work on no stage. Answers before the login `PATH` |
| `GET /jobs` | The background jobs that run now, oldest first: `{ jobs: [{ id, kind, label, taskId, startedAt }] }` |
| `GET /diffstats` | The size of the changes of every workspace |
| `GET /custom-agents` | Your custom agents: `{ agents: [{ id, base, command }] }`. See [Custom agents](/docs/agents/other-agents/#custom-agents-a-built-in-agent-with-your-own-command) |
| `PUT /custom-agents` | Replace the whole list `{ agents }`: the saved list. Answers 400 for a bad or taken `id`, an unknown `base`, an empty or multi-line `command`, or more than 20 agents. The agent token may not call it |

## Live updates and terminals

A browser cannot set headers on a WebSocket, so:

- `GET /events` (WebSocket) streams live task changes, including `task.deleted` when a task is deleted. Pass the token as `?token=<token>`. Each message is JSON with a `kind`. Besides the task messages it sends:
  - `repos.changed` when a project is added or removed, the approval of its commands changes, or its pull request checks start to fail, fail in another way or work again, so a dashboard can read `GET /repos` again.
  - `activity.changed` with `{ taskId, activity }` when what an agent does changes. `activity` is the task's whole activity by terminal, as `GET /activity` gives it; `{}` means none.
  - `usage.changed` with `{ taskId, usage }` when a task's usage changes. `usage` is the task's entry, as `GET /usage` gives it.
  - `shells.changed` with `{ taskId }` when a terminal of the task starts or ends, when the program in front of a terminal changes (checked about every 500 ms while it prints, and when its output goes quiet), when an agent that comes back after a restart starts or is up, or when a hook changes the state of an agent that works on no stage, unless the last `GET /tasks/<id>/terminals` found no agent in that terminal. A move to another stage comes as `task.updated` with `moved: true`, and with no `shells.changed` when the agent that runs goes on: read the terminals of the task again then too, as `lanes` names the stage of each.
  - `workspace.dirty` with `{ taskId }` when files in the task's workspace may have changed: after an agent hook for a tool that ran or for the end of a turn, when its terminals go quiet, after a commit or a rollback, or after a save in the editor. Each comes 750 ms after a change. Up to 3 in a row come that soon; while changes go on after that, at most one per task every 10 s, and one more after the last change.
  - `review-comments.changed` with `{ taskId }` after a review comment is added, changed or deleted, a send, or when a file edit moved a comment. Read `GET /tasks/<id>/review-comments` again.
  - `workspace.preparing` with `{ taskId, step }` while a new workspace is made: `step` is `fetch` or `checkout`, then `null` when it ended. A failure also has `error`.
  - `jobs.changed` with `{ jobs }` when a background job starts or ends. `jobs` is the whole list, as `GET /jobs` gives it.
  - `index.failed` with `{ repo, reason }` when the code index of a project could not be built. The app shows a toast.
  - `security.changed` with `{ strict, warning }` when Strict mode changes, or `security.json` changed outside Natamux, so a dashboard can read `GET /security` again.
  - `resync` to one socket that missed messages because it read too slowly. The dashboard loads everything again.
- Terminals open with a one-time ticket. Call `POST /tasks/:id/terminal/ticket` to get `{ ticket }`, then open `GET /tasks/:id/terminal?ticket=...` (WebSocket) within 30 seconds.

## The full table

A request with a bad field answers 400 with an error that names the field and the reason, such as which field is too long.

The Rust daemon routes define each endpoint and its errors in [crates/natamux-daemon/src/http/routes](https://github.com/lenhatthanh20/natamux/tree/main/crates/natamux-daemon/src/http/routes).
