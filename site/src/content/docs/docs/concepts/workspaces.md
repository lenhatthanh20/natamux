---
title: Workspaces
description: How Natamux gives each task its own git worktree, branch, ports and terminals, or lets it work in the project folder.
sidebar:
  order: 2
---

A workspace is where a task's work happens. By default, Natamux makes a git worktree and a branch for each task, so tasks that run side by side never touch the same files. Stages of one task that run side by side share that task's workspace.

A workspace has four parts:

- a **worktree**: a folder with its own checkout of your repository
- a **branch** for the task
- a block of **ports** for dev servers
- one or more **terminals**, where agents and your commands run

## Worktree or project folder

| **Create a worktree** in **Start a task** | Where the task works |
|---|---|
| On (the default) | A new git worktree on a new branch. Other tasks cannot touch its files. |
| Off | The project folder itself (the main checkout), on the branch checked out there. Natamux checks nothing out and makes no branch. |

A task in the project folder shares its files with you and with anything else you run there. Only one open task of a project can work in its project folder at a time; Natamux refuses a second one until the first is finished, or you pick a worktree. With the API, send `worktree: false` to `POST /workspaces` (see [HTTP API](/docs/reference/http-api/)).

## Create a workspace

Use the dashboard (see [Dashboard](/docs/guides/dashboard/)) or the CLI:

```bash
natamux workspace create T-0001
natamux workspace create T-0001 --base release/1.2
```

Natamux refuses to create a workspace when:

- the task has one already
- the task is `done` or `cancelled`
- the base branch does not exist
- git refuses

### Branch and folder names

| Item | Name | Example |
|---|---|---|
| Branch | A slug of the project name + `/` + task id in lower case + a slug of the title | `my-app/t-0001-fix-login-redirect` |
| Folder | The worktrees folder + the task id | `.natamux/worktrees/T-0001` |

The slug uses lower case letters, digits and `-`. It has at most 40 characters. A title or project name with no usable characters gives the slug `task`.

### Base branch

A new branch starts from the base branch. The base is a local branch, or a branch of `origin` written as `origin/<branch>`. In the new workspace dialog, pick it from the branch list. The list starts on the default branch. **Remote branches** lists the branches of `origin` that have no local branch of the same name, also ones you never fetched.

A base `origin/<branch>` works without a local copy:

- Natamux fetches only that branch first, into `origin/<branch>`. It makes no local branch for it.
- Without a network, a copy fetched earlier is used.
- When `origin` has no such branch, the task is made, but its workspace fails with "There is no branch <branch> on origin". Pick another base and create the workspace again.

Without `--base`, the base is the default branch of the repository, the first of these that is a local branch:

1. The default branch of `origin` (`origin/HEAD`, as the clone set it)
2. `main`
3. `master`
4. The branch of your main checkout

With no branch at all, the new branch starts from `HEAD` of your main checkout.

The new branch starts from the base as its remote has it now:

- Natamux fetches the base from its remote first, such as `origin/main`, so a branch you did not pull does not start the task from old code. Your checkout and your local branches do not change.
- When the local base has commits that are not pushed, or the fetch fails (no network, no remote), the branch starts from the local base.
- The new branch follows no remote branch until it is pushed.
- The diff size of a workspace counts from the same point, so commits you did not pull do not count as the task's work.

If a task already has a branch from an earlier workspace, and the branch still exists, Natamux uses that branch again. The work of the task carries on.

### Branch name

By default, the branch is `<project>/<id>-<slug>`, such as `my-app/abc-12-fix-login` in the project "My App". Older tasks keep their `natamux/...` branches. You can change it in three ways. The first that applies wins:

1. A branch the task kept from an earlier workspace, as above.
2. The name you give for this task.
3. The project pattern.

The project pattern is `git.branchName` in `.natamux.json`. It can use `{project}`, `{id}` and `{slug}`. For example, `{id}` gives `ABC-12`, and `{project}/{id}` gives `my-app/ABC-12`. See [Configuration](/docs/reference/configuration/#git).

To name the branch of one task:

- In **Start a task**, fill **Branch**. While you do not edit it, it follows the project pattern and the key at the start of the title (`ABC-12: Fix it`). A title without a key leaves it empty, and the placeholder shows the pattern. Natamux fills the name after the task is made.
- With the CLI, use `--branch <name>`. With the API, send `branch`.

A name you give, or the pattern, can point to a branch that exists:

| Where the branch is | What happens |
|---|---|
| Local | The workspace checks it out as it is. The base is ignored. |
| Only on `origin` | Natamux makes a local branch that tracks `origin/<name>` and checks it out. The base is ignored. |
| Nowhere | A new branch starts from the base. |

When a local branch is checked out in another worktree, the workspace fails with "Branch <name> is checked out in <path>". Pick another name, or free the branch first.

Natamux follows the branch the task really uses. When an agent switches the worktree to another branch, the task takes that branch. The pull request lookup, the CI check and the branch delete use it. Natamux never takes the default branch this way. The first branch is not deleted.

### Worktrees folder

By default, worktrees go in `worktrees/` inside the data folder (`.natamux/worktrees`). To use another folder, set `NATAMUX_WORKTREES_DIR` when you start the daemon. There is one subfolder per task id. See [Environment variables](/docs/reference/environment-variables/).

A project can also have its own worktree folder. Set it in **Worktree folder** when you add the project; see [Repositories](/docs/guides/dashboard/#repositories). Workspaces made before keep their place.

## Setup script

A new worktree has only the files that git tracks. To install packages or prepare files, add a setup script to your repository. It runs only when the project is trusted. Once you approved the project, it runs in every worktree, also after the script changed. In Strict mode, and before your first approval, it runs only when the worktree's script is the one approved (see [Approve the project's commands](/docs/guides/project-settings/#approve-the-projects-commands)).

| Platform | File | Command Natamux runs |
|---|---|---|
| macOS and Linux | `.natamux-setup` | `sh ./.natamux-setup` |
| Windows | `.natamux-setup.ps1` | `& ./.natamux-setup.ps1` |

```bash
#!/bin/sh
pnpm install
```

Rules:

- Commit the file at the root of the repository, so every new worktree has it.
- The script runs once, right after the workspace is created.
- It runs in the first terminal of the task, in the worktree. You can read its output there.
- If the script fails, the workspace stays. The terminal shows the error, with a line that names the task and the exit code, and the task's activity list has it too.
- On Windows, any error that PowerShell throws ends the script, also without `$ErrorActionPreference = 'Stop'`.
- The agent of a task you start yourself does not wait for the script.
- The agent of a [subtask](/docs/guides/delegation/) starts when the script is done. If the script fails, no agent starts: the subtask goes to `needs-input` and says why. Fix it in Terminal 1, then resume the stage.
- If the script of a subtask still runs after 15 minutes, for example because it waits for input or starts a server, the subtask goes to `needs-input` too. When the script ends without an error, the agent starts.
- Without a script file, nothing runs.

## Cleanup script

A setup script or an agent can leave things running outside the worktree, such as containers or a local site. To stop them when the workspace goes, add a cleanup script next to the setup script. Natamux runs it in the worktree, after it closed the terminals and before it deletes the folder.

| Platform | File | Command Natamux runs |
|---|---|---|
| macOS and Linux | `.natamux-cleanup` | `sh ./.natamux-cleanup` |
| Windows | `.natamux-cleanup.ps1` | `powershell.exe -File ./.natamux-cleanup.ps1` |

```bash
#!/bin/sh
docker compose down
```

Rules:

- It follows the same trust rule as the setup script. When the project is not approved, the script does not run, the task's log says **Cleanup script skipped**, and the workspace is removed.
- It runs before every removal of a worktree: **Remove workspace**, **Delete task**, `natamux workspace remove`, the removal of finished or merged tasks, and the delete of old tasks by age.
- It gets `PORT`, `NATAMUX_PORT` and `NATAMUX_TASK_ID`, as in a terminal of the task. It gets no input.
- Until the removal is over, you cannot open a terminal or start an agent in the workspace. A stage that is due waits. If the workspace stays, that stage starts then.
- After 2 minutes it is stopped, with the programs it started, and counts as failed.
- The end of its output is in the task's log.
- When it fails, the workspace stays, and the error shows the last lines of the output. Look at it, then remove the workspace again: the script runs once more, and the workspace goes even if the script fails again. The daily removal works the same way: it keeps the workspace for one run and removes it at the next.
- Files that the script makes in the worktree and that git sees count as changes that are not committed, so they stop the removal.
- It does not run for a task in the project folder, or when the worktree folder is already gone.

:::caution
The script also runs when many workspaces are removed at once. Let it stop only what belongs to its own task. Do not let it delete data that tasks share, such as a common database or volume.
:::

## Ports

Each task gets its own block of 10 ports, so dev servers of tasks that run at the same time do not clash.

The block comes from the number at the end of the task id. Task `T-0001` gets ports 20010 to 20019. `T-0002` gets 20020 to 20029. The numbers wrap after 1000 tasks. A task with your own id, such as `ABC-1`, shares the block of `T-0001`.

Natamux sets these variables in every terminal of the task:

| Variable | Value |
|---|---|
| `PORT` | The first port of the block, such as `20010`. Many dev servers read it. |
| `NATAMUX_PORT` | The same value. |
| `NATAMUX_TASK_ID` | The task id, such as `T-0001`. |
| `NATAMUX_TERMINAL` | The name of the terminal, such as `1`. |

:::note
Inside a task terminal, `NATAMUX_PORT` is the port block of the task. It is not the port of the daemon. To pass the daemon port, use `NATAMUX_URL`.
:::

Use `PORT` in your scripts:

```bash
pnpm dev --port "$PORT"
```

## Terminals

Each task has its own terminals, started in the worktree. The first terminal is called `1`. Natamux starts the agent there.

- A terminal keeps running when you close the dashboard.
- Stages that run side by side use more terminals, one each. A testing stage with a command runs it in a terminal of its own.
- Natamux allows at most 64 terminals for one task, and 512 in all.
- When a task is `done` or `cancelled`, Natamux closes its terminals.

See [Terminal](/docs/guides/terminal/).

## Stage files

Agents read and write stage files, such as `spec.md`, in a `.natamux-task/` folder in the worktree. Natamux adds this folder to the ignore list of your repository, so the files never reach a commit. Natamux copies them to its data folder when a stage ends and puts them back in a new worktree. It copies only files directly in the folder whose name has letters, digits, `-`, `_` and dots: a subfolder such as `.natamux-task/shots/`, or `my notes.txt`, is only in the worktree. See [Stages](/docs/concepts/stages/).

## Remove a workspace

Removing a workspace deletes the worktree folder. The task stays. For a task in the project folder, see [Detach from the project folder](#detach-from-the-project-folder).

```bash
natamux workspace remove T-0001 --yes
natamux workspace remove T-0001 --yes --delete-branch
```

You can also remove it in the dashboard, with **Remove workspace**.

Rules:

- `--yes` is required. It confirms that the folder is deleted.
- The CLI refuses when the worktree has changes that are not committed: "T-0001 has 2 changes that are not committed. Commit or discard them first". It has no flag to discard them.
- In the dashboard, the dialog lists the files that are not committed. **Remove anyway** discards them with the folder; the button then reads **Discard and remove**.
- Natamux closes the terminals of the task, runs the [cleanup script](#cleanup-script) when the project has one, then removes the worktree.
- With `--delete-branch`, Natamux deletes the branch only when it is fully merged. Otherwise the branch stays, and the task keeps its branch name. The command output says whether the branch was deleted.

:::caution
Removing a workspace also deletes the files that git ignores, such as `node_modules` or an edited `.env`. Commits stay in the branch. The dialogs of the desktop app name up to five of these files, without build folders such as `node_modules`, links and the files Natamux writes itself. An ignored file in a `bin` or `build` folder that git does not ignore as a whole counts, and so does what is in `.natamux-task/` and is [not copied](#stage-files). They only tell you: the button still removes the workspace. The CLI does not name them.
:::

After you remove a workspace, you can create a new one. If the branch stayed, the new workspace continues on it.

### Remove the workspaces of merged tasks by age

Natamux can remove the workspaces of merged tasks for you. It is off until you pick **7 days**, **14 days** or **30 days** in **Settings > Security > Remove workspaces of merged tasks**.

- It takes tasks that are done, whose pull request GitHub shows as merged, and that did not change for that time. The daemon looks at its start and once a day after that.
- The task, its stage files and its history stay. The branch is deleted only when it is fully merged, or when the pull request is merged and origin has all its commits.
- A workspace is kept while it has something to lose or is in use:
  - changes that are not committed, also files that were never added;
  - commits that only its branch holds. Commits up to the last one of the merged pull request do not count;
  - files that git ignores, such as an edited `.env`. Build folders such as `node_modules`, links and the files Natamux writes itself do not count;
  - folders and other files in `.natamux-task/` that Natamux does [not copy](#stage-files), such as `.natamux-task/shots/`;
  - a submodule that is checked out;
  - an open terminal, with an agent in it or not.
- All of this is checked again right before the removal. The daemon log names each workspace that was removed, and each one that was kept with the reason.
- A task that works in the project folder is never touched.

### Detach from the project folder

A task that works in the project folder has **Detach from checkout** in place of **Remove workspace**. Detaching ends the task's terminals and archives its stage files. What Natamux does [not copy](#stage-files) stays in `.natamux-task/`. The project folder, its changes and its branch stay. Natamux never deletes them. `natamux workspace remove` detaches such a task too.
