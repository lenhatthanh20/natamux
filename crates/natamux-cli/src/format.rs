//! The text the command prints (`packages/cli/src/format.ts`), letter for letter.

use natamux_proto::events::task_event::{EVENT_SOURCES, StoredEvent, sendable_event_types};
use natamux_proto::tasks::task::{TASK_PRIORITIES, TASK_STATES, Task, TaskContext};
use serde_json::Value;

use crate::daemon::{RemoveWorkspaceResult, SendEventResult};

pub const DEFAULT_URL: &str = natamux_client::config::DEFAULT_URL;

pub fn usage() -> String {
    format!(
        r#"Usage: natamux <command> [options]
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
  --priority <name>     task create, task edit: {priorities}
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
  --state <state>       task list: only tasks in this state ({states})
  --limit <n>           task search: how many lines, 1 to 100 (default: 20)
  --source <name>       event: {sources} (default: human)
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

Event types: {events}

Environment:
  NATAMUX_TOKEN         Token of the daemon (default: the running Natamux app's; not in a
                        task's terminal, for hook and statusline, or in Strict mode)
  NATAMUX_URL           Address of the daemon (default: the app's, else {DEFAULT_URL})
  NATAMUX_TASK_ID       The task of this terminal: its hooks, ask and done report on it.
                        Terminals that Natamux opens set it
  NATAMUX_TERMINAL      The terminal of the task, which tells the stage done is about
"#,
        priorities = TASK_PRIORITIES.join(", "),
        states = TASK_STATES.join(", "),
        sources = EVENT_SOURCES.join(", "),
        events = sendable_event_types().collect::<Vec<_>>().join(", "),
    )
}

/// "jira-ticket (skill) ABC-1": a source with a skill or a name says which one it runs.
fn context_text(context: &TaskContext) -> String {
    let source = match context.skill.as_ref().or(context.name.as_ref()) {
        Some(name) => format!("{name} ({})", context.source),
        None => context.source.clone(),
    };
    format!("{source} {}", context.reference).trim().to_string()
}

/// The length JavaScript gives a string: UTF-16 code units.
fn js_len(text: &str) -> usize {
    text.encode_utf16().count()
}

pub(crate) fn table(header: &[&str], rows: &[Vec<String>]) -> String {
    let widths: Vec<usize> = header
        .iter()
        .enumerate()
        .map(|(column, title)| {
            rows.iter()
                .map(|row| row.get(column).map_or(0, |cell| js_len(cell)))
                .max()
                .unwrap_or(0)
                .max(js_len(title))
        })
        .collect();
    let line = |cells: &[&str]| {
        cells
            .iter()
            .enumerate()
            .map(|(column, cell)| {
                let width = widths.get(column).copied().unwrap_or(0);
                format!("{cell}{}", " ".repeat(width.saturating_sub(js_len(cell))))
            })
            .collect::<Vec<_>>()
            .join("  ")
            .trim_end()
            .to_string()
    };
    let mut lines = vec![line(header)];
    for row in rows {
        lines.push(line(&row.iter().map(String::as_str).collect::<Vec<_>>()));
    }
    lines.join("\n")
}

pub fn format_task_list(tasks: &[Task]) -> String {
    if tasks.is_empty() {
        return "No tasks.".into();
    }
    let rows: Vec<Vec<String>> = tasks
        .iter()
        .map(|task| {
            vec![
                task.id.clone(),
                task.state.name().to_string(),
                task.priority.clone(),
                task.title.clone(),
            ]
        })
        .collect();
    table(&["ID", "STATE", "PRIORITY", "TITLE"], &rows)
}

fn or_dash(value: &Option<String>) -> &str {
    value.as_deref().unwrap_or("-")
}

fn joined_or_dash(values: &[String]) -> String {
    if values.is_empty() {
        "-".into()
    } else {
        values.join(", ")
    }
}

fn lane_state(value: &Value) -> String {
    match value {
        Value::String(state) => state.clone(),
        other => other.to_string(),
    }
}

/// The notice `natamux done --summary` prints when the daemon will cut the summary.
pub fn summary_cut_notice(summary: Option<&str>) -> Option<&'static str> {
    // Same limit as natamux_stages::subtasks_section::MAX_SUMMARY_CHARS (the daemon cuts).
    let long = summary.is_some_and(|text| text.trim().chars().count() > 600);
    long.then_some("Summary cut to 600 characters.\n")
}

pub fn format_task(task: &Task) -> String {
    let lanes = if task.lanes.is_empty() {
        String::new()
    } else {
        let lanes: Vec<String> = task
            .lanes
            .iter()
            .map(|(stage, state)| format!("{stage} {}", lane_state(state)))
            .collect();
        format!(" ({})", lanes.join(", "))
    };
    let mut lines = vec![
        format!("{}  {}", task.id, task.title),
        format!("Stage:      {}{lanes}", task.stage),
        format!("State:      {}", task.state.name()),
        format!("Priority:   {}", task.priority),
        format!("Labels:     {}", joined_or_dash(&task.labels)),
        format!("Agent:      {}", or_dash(&task.agent)),
        format!("Branch:     {}", or_dash(&task.branch)),
        format!("Workspace:  {}", or_dash(&task.workspace)),
        format!("PR:         {}", or_dash(&task.pr)),
        format!(
            "Issue:      {}",
            task.issue
                .as_ref()
                .map_or("-".into(), |issue| format!("{} {}", issue.key, issue.url))
        ),
        format!(
            "Context:    {}",
            task.context.as_ref().map_or("-".into(), context_text)
        ),
        format!("Repo:       {}", task.repo.as_deref().unwrap_or("default")),
        format!("Depends on: {}", joined_or_dash(&task.depends_on)),
    ];
    if let Some(parent) = &task.parent_id {
        lines.push(format!("Parent:     {parent}"));
    }
    if let Some(summary) = &task.summary {
        lines.push(format!("Summary:    {summary}"));
    }
    // The subtask view an agent gets has no dates.
    if !task.created_at.is_empty() {
        lines.push(format!("Created:    {}", task.created_at));
    }
    if !task.updated_at.is_empty() {
        lines.push(format!("Updated:    {}", task.updated_at));
    }
    if !task.description.is_empty() {
        lines.push(String::new());
        lines.push(task.description.clone());
    }
    lines.join("\n")
}

pub fn format_event_result(result: &SendEventResult) -> String {
    if result.accepted {
        format!(
            "Accepted. {} is now {}.",
            result.task.id,
            result.task.state.name()
        )
    } else {
        format!(
            "Not accepted. {} stays in {}.",
            result.task.id,
            result.task.state.name()
        )
    }
}

pub fn format_workspace_created(task: &Task) -> String {
    [
        format!("Created the workspace of {}", task.id),
        format!("Branch:    {}", or_dash(&task.branch)),
        format!("Workspace: {}", or_dash(&task.workspace)),
    ]
    .join("\n")
}

pub fn format_workspace_removed(result: &RemoveWorkspaceResult) -> String {
    let branch = if result.branch_deleted {
        "The branch was deleted.".to_string()
    } else {
        match &result.task.branch {
            None => "The task has no branch.".to_string(),
            Some(branch) => format!("The branch {branch} is kept."),
        }
    };
    format!("Removed the workspace of {}. {branch}", result.task.id)
}

pub fn format_event_log(events: &[StoredEvent]) -> String {
    if events.is_empty() {
        return "No events.".into();
    }
    let rows: Vec<Vec<String>> = events
        .iter()
        .map(|stored| {
            vec![
                stored.seq.to_string(),
                stored.event.at.clone(),
                stored.event.source.clone(),
                stored.event.kind.clone(),
                if stored.accepted { "yes" } else { "no" }.to_string(),
            ]
        })
        .collect();
    table(&["SEQ", "AT", "SOURCE", "TYPE", "ACCEPTED"], &rows)
}
