//! The terminal routes of part 1 (`routes/terminals.ts`), but the socket (`terminal_socket.rs`).

use hyper::StatusCode;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_proto::terminals::query::is_terminal_name;
use serde_json::{Map, Value, json};

use crate::http::agent_rules::Caller;
use crate::http::errors::{Answer, Issue, invalid, json_answer, task_error, terminal_error};
use crate::http::server::AppState;
use crate::terminals::shell_files::read_ended_shells;

const TASK_ID_MESSAGE: &str = "Task id looks like T-42 or ABC-42";
const TERMINAL_MESSAGE: &str = "A terminal is named by a number";

/// The rules of `taskIdSchema`, as zod reports them.
pub fn task_id_issues(id: &str) -> Vec<Issue> {
    let mut issues = Vec::new();
    if id.encode_utf16().count() > 32 {
        issues.push(Issue {
            path: "id",
            message: "Too big: expected string to have <=32 characters",
            detail: json!({ "origin": "string", "code": "too_big", "maximum": 32, "inclusive": true }),
        });
    }
    if !looks_like_task_id(id) {
        issues.push(Issue {
            path: "id",
            message: TASK_ID_MESSAGE,
            detail: json!({
                "origin": "string", "code": "invalid_format", "format": "regex",
                "pattern": "/^[A-Z]+-\\d+$/",
            }),
        });
    }
    issues
}

/// `^[A-Z]+-\d+$` without the length limit.
fn looks_like_task_id(id: &str) -> bool {
    id.split_once('-').is_some_and(|(letters, digits)| {
        !letters.is_empty()
            && letters.bytes().all(|byte| byte.is_ascii_uppercase())
            && !digits.is_empty()
            && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

pub fn terminal_issues(terminal: &str) -> Vec<Issue> {
    if is_terminal_name(terminal) {
        return Vec::new();
    }
    vec![Issue {
        path: "terminal",
        message: TERMINAL_MESSAGE,
        detail: json!({
            "origin": "string", "code": "invalid_format", "format": "regex",
            "pattern": "/^[1-9]\\d{0,2}$/",
        }),
    }]
}

fn ok(body: Value) -> Answer {
    json_answer(StatusCode::OK, &body)
}

/// The last screens of the shells of a done or cancelled task, for its wrap-up.
pub fn ended_shells(state: &AppState, id: &str) -> Answer {
    let issues = task_id_issues(id);
    if !issues.is_empty() {
        return invalid(&issues);
    }
    if let Err(error) = state.tasks.get_task(id) {
        return task_error(&error);
    }
    ok(json!({ "shells": read_ended_shells(&state.data_dir, id) }))
}

/// The open shells, and those that wait to come back after a restart, so their panes show. The
/// lanes may run `ps`, so the work runs on a blocking thread.
pub async fn list_terminals(state: std::sync::Arc<AppState>, id: String) -> Answer {
    let issues = task_id_issues(&id);
    if !issues.is_empty() {
        return invalid(&issues);
    }
    match tokio::task::spawn_blocking(move || terminals_of(&state, &id)).await {
        Ok(answer) => answer,
        Err(_) => crate::http::errors::internal_error(),
    }
}

/// The open shells where an agent runs now, so a shell left after a restart is not called the
/// agent's. The hook states of the other shells are forgotten.
pub(crate) fn agent_shells(state: &AppState, id: &str, open: &[String]) -> Vec<String> {
    let run = &state.stages.run;
    let agents: Vec<String> = open
        .iter()
        .filter(|name| run.agent_runs(id, name))
        .cloned()
        .collect();
    state.hooks.forget_shells_except(id, &agents);
    agents
}

/// What the terminal of an agent shows, for the desktop and the phone.
pub(crate) struct Lane {
    pub stage: Option<String>,
    pub state: Option<TaskState>,
    pub agent: Option<String>,
    /// The number of its wait, only for an agent on no stage of the current step: its question has
    /// no id in the task's log.
    pub wait: Option<i64>,
}

/// Each agent shows the state of its own stage, not the state of the whole task, and the agent
/// that runs there, which may not be the task's. An agent on no stage of the current step has
/// the state its hooks gave, if any. May run `ps`.
pub(crate) fn lane_of(state: &AppState, task: &Task, name: &str) -> Lane {
    let run = &state.stages.run;
    let agent = run.agent_in(&task.id, name);
    let lane = run.lane_of_terminal(task, name).unwrap_or_default();
    let current = lane
        .stage
        .as_ref()
        .is_some_and(|stage| *stage == task.stage || task.lanes.contains_key(stage.as_str()));
    let (lane_state, wait) = if current {
        (lane.state, None)
    } else {
        let hooks = &state.hooks;
        let own = hooks.shell_state(&task.id, name).or(lane.state);
        (own, hooks.shell_wait(&task.id, name))
    };
    Lane {
        stage: lane.stage,
        state: lane_state,
        agent,
        wait,
    }
}

fn terminals_of(state: &AppState, id: &str) -> Answer {
    let task = match state.tasks.get_task(id) {
        Ok(task) => task,
        Err(error) => return task_error(&error),
    };
    let open = state.terminals.list(id);
    let mut terminals = open.clone();
    for name in state.open_shells.waiting(id) {
        if !terminals.contains(&name) {
            terminals.push(name);
        }
    }
    terminals.sort_by_key(|name| name.parse::<u32>().unwrap_or(u32::MAX));
    let agents = agent_shells(state, id, &open);
    let mut lanes = Map::new();
    for name in &agents {
        let lane = lane_of(state, &task, name);
        lanes.insert(
            name.clone(),
            json!({ "stage": lane.stage, "state": lane.state, "agent": lane.agent }),
        );
    }
    let mut programs = Map::new();
    for name in &open {
        let program = state.terminals.foreground(id, name).map(|program| {
            let base = program.rsplit(['/', '\\']).next().unwrap_or(&program);
            base.to_string()
        });
        programs.insert(name.clone(), json!(program));
    }
    let mut restoring = Map::new();
    for (name, agent) in state.open_shells.restoring(id) {
        restoring.insert(name, json!(agent));
    }
    let run = &state.stages.run;
    let mut closing = run.closing_shells(id);
    closing.sort_by_key(|name| name.parse::<u32>().unwrap_or(u32::MAX));
    // The names stages may use: New terminal in the app skips them (T-0419).
    let reserved = run.reserved_terminals(&task).unwrap_or_default();
    ok(json!({
        "terminals": terminals,
        "agents": agents,
        "lanes": lanes,
        "programs": programs,
        "restoring": restoring,
        "closing": closing,
        "reserved": reserved,
        "shells": state.terminals.shell_ids(id),
    }))
}

pub fn close_terminal(state: &AppState, id: &str, terminal: &str) -> Answer {
    let mut issues = task_id_issues(id);
    issues.extend(terminal_issues(terminal));
    if !issues.is_empty() {
        return invalid(&issues);
    }
    state.terminals.close_one(id, terminal);
    ok(json!({ "terminals": state.terminals.list(id) }))
}

/// `who` is recorded as the issuer, so revoking an agent token also drops its tickets.
pub fn ticket(state: &AppState, id: &str, who: &Caller) -> Answer {
    let issues = task_id_issues(id);
    if !issues.is_empty() {
        return invalid(&issues);
    }
    let issuer = match who {
        Caller::Agent(own) => Some(own.as_str()),
        _ => None,
    };
    match state.terminals.issue_ticket(id, issuer) {
        Ok(ticket) => ok(json!({ "ticket": ticket })),
        Err(error) => terminal_error(&error),
    }
}
