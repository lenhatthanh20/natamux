# Stages

A task goes through a pipeline of stages. The default one: Context, Spec, Implement, Review, Release. A project changes it in `.natamux.json` (see `natamux skill config`).

## Kinds and gates

| Kind | Who works | Ends when |
|---|---|---|
| `context` | Natamux, or an agent for a skill or MCP source | `context.md` is written |
| `agent` | An agent | It runs `natamux done` and the checks pass |
| `testing` | A command, or an agent when the stage has no `command` | The command exits with 0, or as `agent` |
| `review`, `manual` | A person | They approve |
| `release` | The git host | The pull request is merged |

- Gate `auto`: the task goes on when the checks pass. Gate `manual`: it waits for approval.
- The default Spec waits for approval. Implement and Review go on by themselves.

## Checks after natamux done

- `output`: the file is in `.natamux-task/`, not empty, and changed since the stage started. `sections`: it has these headings.
- `requireCommit`: a new commit since the stage started. `requireClean`: nothing uncommitted. `check`: a command that exits with 0 within 10 minutes.
- First failure: the reasons come as your next prompt. Fix them and run `natamux done` again. Second failure: the task waits for the user.
- `natamux done` is refused in the terminal of a stage that does not run now.
- Two stages run side by side and Natamux cannot tell which is yours: `natamux done --stage implement`.

## Commit or not

- The default prompts say whether to commit. Implement leaves the changes uncommitted: the user reads them in **Changes** first. In a subtask, they say to commit, as only commits reach the parent.
- A prompt of the project's own gets no commit rule: do what it says.

## Send a task back

A review stage that finds problems sends the task back, then stops without `natamux done`:

```sh
natamux stage back "$NATAMUX_TASK_ID" --to implement --reason 'src/cart.rs: the empty list is not handled'
```

- Without `--to`: the last agent stage before this one.
- The reason is added to the prompt of that stage as "What to change". The stages after it run again.
- No limit by default. With `agents.maxSendBacks`, the next one past the limit waits for the user.

## Terminals of stages

- Terminal 1: the task's agent. Stages in a row share its session.
- Terminal 5: stages with `ownShell`, such as Review, with a new session.
- From Terminal 6: a stage with its own `agent` or `args`.

## Groups and paths

- Group: 2 to 4 `agent` or `manual` stages that run at the same time in the same worktree. Change only the files of your stage.
- Branch: 2 to 4 paths with a condition (text in a stage file, a command, a label). The task takes the first path that holds. The check runs when the stage before the branch ends.

## What the user does

The stage card in **Progress** has **Approve**, **Send back**, **Skip**, **Start** and **Mark as done**. In a terminal outside a task:

```sh
natamux stage approve T-0001
natamux stage skip T-0001
natamux stage start T-0001
```

## Options of one task

The user sets them on the stage card, or in a terminal outside a task. The project must offer them on the stage. They count from the next start of the stage.

```sh
natamux stage workflow T-0001 on --stage implement
natamux stage ci T-0001 on --stage implement
```

- `workflow`: Claude Code splits the stage across sub-agents. It uses many more tokens.
- `ci`: after the checks, Natamux pushes a snapshot of the tracked files to `natamux-ci/` plus the branch name and waits up to 30 minutes for its runs. A failed run comes back as a prompt with the log. Files that git does not track are not sent. The CI workflow must run on pushes to `natamux-ci/**`.

## Task flow "One agent"

In **Start a task**, **One agent** gives a task with only Context and Agent. The agent opens without a prompt. `natamux done` finishes the task.
