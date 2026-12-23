---
title: GitHub
description: Import issues as tasks, read an issue as context, open issues and pull requests, and follow pull request checks.
sidebar:
  order: 4
---

Natamux talks to GitHub through the GitHub CLI, `gh`. It has no GitHub login of its own.

## Set up the GitHub CLI

Install `gh` on the machine that runs the daemon, then sign in once:

```sh
gh auth login
```

The daemon runs `gh` in your repository folder. It must find `gh` on its `PATH`.

These features need `gh` signed in:

| Feature | Where |
|---|---|
| Import issues as tasks | **Import GitHub issues** |
| Read an issue as task context | Context source `github-issue` |
| Open an issue for a task | **Create issue**, or automatically |
| Create a pull request | **Create PR** |
| Pull request status and checks | Details panel |

**Push** uses git, not `gh` directly. For `github.com` it asks `gh` for credentials when you have no other git credential helper set up.

If `gh` is missing or signed out, Natamux says so. The import dialog shows one of these messages:

- **The GitHub CLI is not installed. Install `gh`, run `gh auth login` in a terminal, then try again.**
- **GitHub CLI is not signed in. Run `gh auth login` in a terminal, then try again.**
- **Natamux could not read the issues from GitHub. Check the connection and try again.**

The dialog shows **Could not load the issues** with the raw error. Click **Retry** after you fix it.

## Import issues as tasks

1. Run **Import GitHub issues** from the command palette. It reads the project of the open task. With no task open, it reads the project you picked last in **Start a task**, or the first project.
2. Tick the issues you want. The dialog lists up to 100 open issues of the repository, with their labels.
3. Click **Import N issues**, or press `Mod+Enter`.

Natamux makes one draft task for each issue and says **Imported N issues.** The task has the issue title as its title, the issue text as its notes, and the issue labels as its labels. The notes end with a line such as `Imported from https://github.com/owner/repo/issues/42`. The task is linked to its issue.

An issue becomes a task once. Issues that were imported already are ticked and greyed out, with the id of their task.

## Use a GitHub issue as task context

A task can read its context from a GitHub issue instead of its own notes. The first stage of the default pipeline fetches the context into `context.md`: the title, the link, the labels, the text and the comments of the issue. See [Stages](/docs/concepts/stages/).

In the dashboard, open **Start a task** (`c`), then pick **A GitHub issue** in **Context from**. Enter `#42` or the address of the issue. This list shows only when the project offers more than one context source, which is the default.

In the CLI:

```sh
natamux task create "Export tasks" --context github-issue:42
```

The reference can be `42`, `#42`, `owner/name#42` or the full issue address. An address of another repository reads the issue from that repository.

When the task has no linked issue yet, Natamux links it to the issue it reads. If it cannot find an issue number, the stage fails with **Give the issue number, such as #42, to read the context from**.

The **Details** tab of the details panel shows the context source and the issue in **Context and issue**.

## Open an issue for a task

Natamux can open a GitHub issue for a task that you made in the app, and link the two. The issue has the task title as its title. Its body is the spec (`spec.md`) when there is one, and otherwise the task notes, plus a line `Made by Natamux for T-0001.`

Natamux opens no issue on its own until you turn it on. Choose when in the **General** tab of [Project settings](/docs/guides/project-settings/#github-issues). It writes `tracker.createIssue` in the `.natamux.json` file at the root of the repository.

| Value | Natamux opens the issue |
|---|---|
| `manual` (default) | Only when you click **Create issue** |
| `on-spec-approved` | When you approve the `spec` stage. In a pipeline without a spec stage, when the pull request opens. |
| `on-pr` | When the pull request opens |
| `never` | Never. The **Create issue** button is hidden. |

```json
{
  "tracker": {
    "type": "github",
    "createIssue": "on-spec-approved",
    "linkInPr": true
  }
}
```

To open an issue by hand, open the **Details** tab of the task and click **Create issue** in **Context and issue**. A toast says **Opened issue #N.** The button shows only when the task is not finished and has no issue yet, the tracker is `github`, and `createIssue` is not `never`. Set `tracker.type` to `none` to turn issues off.

If opening an issue fails in the background, the task stays without an issue and the daemon logs the error. Click **Create issue** to try again.

## Pull requests

**Create PR** in the workspace header pushes the branch and opens a pull request. See [Changes and history](/docs/guides/changes-and-history/).

The pull request of a [subtask](/docs/concepts/tasks/#subtasks) goes into the branch of its parent. Natamux pushes the parent branch first. If that push fails, **Create PR** shows git's message.

A pull request that the agent or you open another way, such as with `gh pr create`, is found too. Once origin has the task branch, Natamux looks for an open or merged pull request from that branch when the agent stops, on each status check, and on **Check now**. It then links it to the task, as if **Create PR** had opened it. A closed pull request is not linked.

When the task is linked to an issue and `tracker.linkInPr` is true (the default), the pull request body ends with `Closes #N`. GitHub then closes the issue when the pull request merges. For an issue of another tracker, the line is `Tracked in KEY: address`.

### Checks and status

While a dashboard or the app is connected, Natamux runs `gh api graphql` for open or draft pull requests and pushed branches every 60 seconds while checks are pending or a pushed branch has no pull request, and every 5 minutes otherwise. It also runs `gh pr list` and `gh pr view` when an agent stops. In [offline mode](/docs/help/security-review/#offline-mode) none of this runs. The **Pull request** section of the details panel shows:

- The pull request link.
- A summary such as `open, checks pass`, `open, checks fail` or `draft, checks running`. It ends with `conflicts` when the pull request cannot merge into its base branch, and with `changes requested` when GitHub says so. GitHub needs a moment to work a conflict out after a push, so it can show at a later check.
- When the last check failed, why, and how old the summary is, such as `Last checked 52m ago: GitHub CLI failed: error connecting to api.github.com`.
- **Check now**, to ask at once.

The failure line is about the whole project. It shows only on a pull request that is not merged or closed, and goes away on the next check that works. When no check worked since the daemon started, the line says `Not checked since the daemon started:` and the error. Natamux tries again within 5 minutes while a dashboard or the app is connected.

A pull request with a failed check, a conflict or requested changes makes its task need you while no agent is at work on it. See [Needs you](/docs/guides/dashboard/#needs-you).

When the pull request is merged and the task is at review or later, the task moves to Done.

## Link a task to Jira or another tracker

Link a task to an issue that is not on GitHub with `natamux task link`:

```sh
natamux task link T-0001 --issue ABC-123 --url https://jira.example.com/browse/ABC-123
```

`--issue` is the key and `--url` is its address. Add `--provider jira` to name the tracker. Without `--provider`, the provider is `github` when the address contains `github.com`, and `tracker` otherwise.

The link shows in **Context and issue** in the **Details** tab of the details panel. With `tracker.linkInPr` on, the pull request body ends with `Tracked in ABC-123: https://…`. Natamux does not read from or write to the other tracker. Jira is not used for context unless you add a `skill` or `mcp` context source. See [CLI reference](/docs/reference/cli/).
