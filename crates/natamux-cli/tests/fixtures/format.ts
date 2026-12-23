import { EVENT_SOURCES, TASK_PRIORITIES, TASK_STATES, type Task } from '@natamux/core'
import type { RemoveWorkspaceResult, SendEventResult, StoredEvent } from './client.js'
import { SENDABLE_EVENT_TYPES } from './command.js'
import { DEFAULT_URL } from './default-url.js'

// "jira-ticket (skill) ABC-1": a source with a skill or a name says which one it runs.
function contextText(context: NonNullable<Task['context']>): string {
  const name = context.skill ?? context.name
  const source = name === undefined ? context.source : `${name} (${context.source})`
  return `${source} ${context.ref}`.trim()
}

export { DEFAULT_URL }

export const USAGE = `Usage: natamux <command> [options]
       nmx <command> [options]   (short name)

Commands:
  task create <title>        Create a draft task
  task list                  List tasks, newest update first
  task search <text>         Find a task by its title, notes, summary or stage files
  task show <id>             Show one task
  task edit <id>             Change the title, notes, priority, labels or dependencies
  task link <id>             Link the task to its issue or ticket (--issue, --url)
  task tell <id> <text>      Queue a message for a subtask, typed at its next idle (or --all)
  task cancel <id>           Cancel a subtask; its worktree and branch stay
  task back <id> <text>      Send a done subtask back to the stage --to, with what to change
  agent start <id>           Start the task's agent in its terminal, or another with --agent
  ask <question>             For an agent: say the task waits for the user
  ask --to parent <question> For a subtask's agent: ask the parent task instead
  reply <question id> <text> Answer a subtask's question, such as T-0512/q3
  done                       For an agent: say its stage is done, so the daemon checks it
  stage <command> <id>       approve, back, skip, pass, fail or start the task's stage
  stage workflow <id> on|off Run a stage as a workflow (Claude Code; needs --stage)
  stage ci <id> on|off       Check a stage on CI before it passes (needs --stage)
  stage ci-approve <stage>   Approve the exact tree a Strict CI push sends (--task, --tree)
  event <id> <type>          Send an event to a task
  events <id>                Show the event log of a task
  workspace create <id>      Create a git worktree and a branch for a task
  workspace remove <id>      Remove the worktree of a task (needs --yes)
  repo trust <repo>          Show the commands a project runs; approve them with --approve
  repo verify-launch         For a launch script: check the worktree is still the approved one
  security                   Show the security mode and what each rule blocks
  mobile                     Phone page: on, off, pair, devices, revoke <id> (--port, --host)
  support-bundle             Save a support bundle with no task text to a private file (--out)
  purge-data                 Remove task data, logs and the token; worktrees stay (needs --yes)
  hooks claude-code          Print Claude Code settings that report a task's progress
  hooks opencode|qwen|droid  Print the hook file Natamux writes into a task's worktree
  hook <agent>               For an agent's hook: send the JSON on stdin to the daemon (silent)
  skill [topic]              For an agent: how Natamux works, and which topics it can read
  help                       Show this help

Options:
  --title <text>        task edit: new title
  --description <text>  task create, task edit: notes
  --priority <name>     task create, task edit: ${TASK_PRIORITIES.join(', ')}
  --label <name>        task create, task edit: label, stored in lower case (repeat for more);
                        at most 10 labels of 24 characters
  --agent <name>        task create: agent that works on the task (with --start, default: the
                        parent's agent); agent start: the agent that takes over the stage
                        (default: the one it has)
  --model <name>        task create: model of the task's agent; a stage with its own model
                        or agent keeps that, and the command says so
  --depends-on <id>     task create, task edit: task that must finish first (repeat for more)
  --prompt <text>       agent start: first prompt (default: the task title and notes)
  --task <id>           ask, done: the task (default: NATAMUX_TASK_ID); repo trust,
                        repo verify-launch: the task whose worktree is read
  --context <source>    task create: where its context comes from, such as github-issue:42
  --repo <id>           task create: the project (default: the project of NATAMUX_TASK_ID's
                        task, or the only project)
  --parent <id>         task create: the parent task; makes a subtask (5 open, or the project's
                        agents.maxOpenSubtasks);
                        task list: only its subtasks, with their open questions and summary
  --all                 task tell: every open subtask of --parent (default: NATAMUX_TASK_ID)
  --start               task create: make its workspace and start its agent at once
  --stages <ids>        task create: only these stages of the project, in its order, such as
                        implement,agent-review; also ids inside a group or branch
  --key <text>          task create --parent: a name of your own for the subtask; the same call
                        again gives the open subtask back, not a second one
  --attach <path>       task create: a file for the agents to read (repeat for more)
  --stage <id>          stage, done, ask: the stage, when two run side by side; stage workflow,
                        stage ci: the stage to change
  --to <id>             stage back: the stage to go back to (default: the last agent stage);
                        task back: the same, always needed; ask: parent, to ask the parent task
  --reason <text>       stage back, stage fail: why, for the agent and the log
  --escalate            ask --to parent: also ask the user at once
  --to-owner            reply: in place of an answer, pass the question on to the user
  --summary <text>      done: what was done, found and left (cut at 600 characters)
  --issue <key>         task link: the issue or ticket, such as #42 or ABC-123
  --url <address>       task link: its address
  --provider <name>     task link: github, jira, … (default: from the address)
  --state <state>       task list: only tasks in this state (${TASK_STATES.join(', ')})
  --limit <n>           task search: how many lines, 1 to 100 (default: 20)
  --source <name>       event: ${EVENT_SOURCES.join(', ')} (default: human)
  --payload <json>      event: JSON object sent with the event
  --base <branch>       workspace create, agent start: the new workspace starts from this
                        local branch, or origin/<branch> fetched first (default: main, master
                        or the default of origin)
  --branch <name>       workspace create, agent start: the new workspace uses this branch:
                        local, or origin/<name> tracked, or new from the base
  --yes                 workspace remove: confirm that the worktree folder is deleted;
                        purge-data: confirm the removal
  --out <file>          support-bundle: where to save it (default: natamux-support-bundle.json)
  --delete-branch       workspace remove: also delete the branch when it is merged
  --approve <hash>      repo trust: approve the commands with this hash (from the list)
  --digest <hash>       repo verify-launch: the digest the launch was approved with
  --tree <id>           stage ci-approve: the tree id shown in the approval
  --json                Print JSON instead of text
  -h, --help            Show this help

Event types: ${SENDABLE_EVENT_TYPES.join(', ')}

Environment:
  NATAMUX_TOKEN         Token of the daemon (default: the running Natamux app's; not in a
                        task's terminal, for hook and statusline, or in Strict mode)
  NATAMUX_URL           Address of the daemon (default: the app's, else ${DEFAULT_URL})
  NATAMUX_TASK_ID       The task of this terminal: its hooks, ask and done report on it.
                        Terminals that Natamux opens set it
  NATAMUX_TERMINAL      The terminal of the task, which tells the stage done is about
`

function table(header: readonly string[], rows: readonly (readonly string[])[]): string {
  const widths = header.map((title, column) =>
    Math.max(title.length, ...rows.map((row) => row[column]?.length ?? 0)),
  )
  const line = (cells: readonly string[]) =>
    cells
      .map((cell, column) => cell.padEnd(widths[column] ?? 0))
      .join('  ')
      .trimEnd()
  return [line(header), ...rows.map(line)].join('\n')
}

export function formatTaskList(tasks: readonly Task[]): string {
  if (tasks.length === 0) {
    return 'No tasks.'
  }
  return table(
    ['ID', 'STATE', 'PRIORITY', 'TITLE'],
    tasks.map((task) => [task.id, task.state, task.priority, task.title]),
  )
}

export function formatTask(task: Task): string {
  const lines = [
    `${task.id}  ${task.title}`,
    `Stage:      ${task.stage}${
      Object.keys(task.lanes).length === 0
        ? ''
        : ` (${Object.entries(task.lanes)
            .map(([stage, state]) => `${stage} ${state}`)
            .join(', ')})`
    }`,
    `State:      ${task.state}`,
    `Priority:   ${task.priority}`,
    `Labels:     ${task.labels.join(', ') || '-'}`,
    `Agent:      ${task.agent ?? '-'}`,
    `Branch:     ${task.branch ?? '-'}`,
    `Workspace:  ${task.workspace ?? '-'}`,
    `PR:         ${task.pr ?? '-'}`,
    `Issue:      ${task.issue === null ? '-' : `${task.issue.key} ${task.issue.url}`}`,
    `Context:    ${task.context === null ? '-' : contextText(task.context)}`,
    `Repo:       ${task.repo ?? 'default'}`,
    `Depends on: ${task.dependsOn.join(', ') || '-'}`,
    `Created:    ${task.createdAt}`,
    `Updated:    ${task.updatedAt}`,
  ]
  if (task.description !== '') {
    lines.push('', task.description)
  }
  return lines.join('\n')
}

export function formatEventResult(result: SendEventResult): string {
  return result.accepted
    ? `Accepted. ${result.task.id} is now ${result.task.state}.`
    : `Not accepted. ${result.task.id} stays in ${result.task.state}.`
}

export function formatWorkspaceCreated(task: Task): string {
  return [
    `Created the workspace of ${task.id}`,
    `Branch:    ${task.branch ?? '-'}`,
    `Workspace: ${task.workspace ?? '-'}`,
  ].join('\n')
}

export function formatWorkspaceRemoved(result: RemoveWorkspaceResult): string {
  const branch = result.branchDeleted
    ? 'The branch was deleted.'
    : result.task.branch === null
      ? 'The task has no branch.'
      : `The branch ${result.task.branch} is kept.`
  return `Removed the workspace of ${result.task.id}. ${branch}`
}

export function formatEventLog(events: readonly StoredEvent[]): string {
  if (events.length === 0) {
    return 'No events.'
  }
  return table(
    ['SEQ', 'AT', 'SOURCE', 'TYPE', 'ACCEPTED'],
    events.map(({ seq, accepted, event }) => [
      String(seq),
      event.at,
      event.source,
      event.type,
      accepted ? 'yes' : 'no',
    ]),
  )
}
