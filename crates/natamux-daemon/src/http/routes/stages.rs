//! The stage routes (`routes/stages.ts`): stage actions, the marks of a stage (workflow, CI, skip
//! and resume plan), and the stage files. The stage engine waits for processes, so each call runs
//! on a blocking thread.

use std::sync::Arc;

use hyper::StatusCode;
use natamux_core::formats::TERMINAL;
use natamux_core::tasks::inputs::task_id_param;
use natamux_core::zod::{Issues, Rule, ZodError, invalid_type, object, one_of, string};
use natamux_proto::stages::actions::STAGE_TICKET_HEADER;
use natamux_stages::actions::{AGENT_REFUSED_ACTIONS, STAGE_ACTIONS, StageAction};
use natamux_stages::files::{
    list_stage_files, read_stage_file, read_stage_file_bytes, write_stage_file,
};
use serde_json::{Value, json};

use crate::http::agent_rules::{Caller, audit_denied_later};
use crate::http::errors::{
    Answer, error_answer, file_answer, forbidden, internal_error, json_answer, stage_error,
    zod_answer,
};
use crate::http::server::AppState;
use crate::stages::act::StageActionInput;
use crate::stages::errors::{StageError, StageResult};

/// Runs stage work on a blocking thread and answers with its JSON, or its error.
pub async fn stage_answer(
    status: StatusCode,
    work: impl FnOnce() -> StageResult<Value> + Send + 'static,
) -> Answer {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(body)) => json_answer(status, &body),
        Ok(Err(error)) => stage_error(&error),
        Err(_) => internal_error(),
    }
}

fn to_value<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn optional_string(
    map: &serde_json::Map<String, Value>,
    key: &str,
    rules: &[Rule],
    issues: &mut Issues,
) -> Option<String> {
    map.get(key)
        .and_then(|value| string(Some(value), &[json!(key)], rules, issues))
}

/// `stageBodySchema`: the action and what it names.
fn stage_body(value: Option<&Value>) -> Result<(StageAction, StageActionInput), ZodError> {
    let mut issues = Issues::default();
    let mut parsed = None;
    if let Some(map) = object(value, &[], &mut issues) {
        let names: Vec<&str> = STAGE_ACTIONS.iter().map(|each| each.as_str()).collect();
        let what = one_of(map.get("action"), &[json!("action")], &names, &mut issues);
        let name = [Rule::Min(1), Rule::Max(40)];
        let input = StageActionInput {
            stage: optional_string(map, "stage", &name, &mut issues),
            terminal: optional_string(map, "terminal", &[Rule::Regex(TERMINAL)], &mut issues),
            to: optional_string(map, "to", &name, &mut issues),
            reason: optional_string(
                map,
                "reason",
                &[Rule::Trim, Rule::Min(1), Rule::Max(20_000)],
                &mut issues,
            ),
            by_agent: false,
            by_script: false,
            // No length rule: the report cuts a long summary, never refuses it.
            summary: optional_string(map, "summary", &[], &mut issues),
        };
        parsed = what
            .and_then(|what| StageAction::parse(&what))
            .map(|what| (what, input));
    }
    issues.into_result(parsed)
}

/// `{ stage, on }` of the marks.
fn mark_body(value: Option<&Value>) -> Result<(String, bool), ZodError> {
    let mut issues = Issues::default();
    let mut parsed = None;
    if let Some(map) = object(value, &[], &mut issues) {
        let stage = string(
            map.get("stage"),
            &[json!("stage")],
            &[Rule::Min(1), Rule::Max(40)],
            &mut issues,
        );
        let on = match map.get("on") {
            Some(Value::Bool(on)) => Some(*on),
            other => {
                issues.push(invalid_type("boolean", other, &[json!("on")]));
                None
            }
        };
        parsed = stage.zip(on);
    }
    issues.into_result(parsed)
}

/// `stageFileParamsSchema`: the task id and a name of 1 to 100 characters.
fn file_params(id: &str, name: &str) -> Result<(String, String), ZodError> {
    let id = task_id_param(id)?;
    let mut issues = Issues::default();
    let name = string(
        Some(&json!(name)),
        &[json!("name")],
        &[Rule::Min(1), Rule::Max(100)],
        &mut issues,
    );
    issues.into_result(name).map(|name| (id, name))
}

/// The one-time result ticket of a command stage, sent by its script's `natamux stage`.
pub fn ticket_of(headers: &hyper::HeaderMap) -> Option<String> {
    headers
        .get(STAGE_TICKET_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

/// Moves a task through its stages: approve, send back, skip, pass, fail, report done, start.
/// The agent token reaches its own task only (`agent_rules`), so `id` is its task.
pub async fn act(
    state: Arc<AppState>,
    id: String,
    body: Option<Value>,
    who: &Caller,
    ticket: Option<String>,
) -> Answer {
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    let (what, mut input) = match stage_body(body.as_ref()) {
        Ok(parsed) => parsed,
        Err(error) => return zod_answer(&error),
    };
    let by_agent = who.is_agent();
    let tickets = &state.stages.run.options.stage_tickets;
    // Checked now, spent only once the runner accepts the report: a refused one (409) keeps it,
    // so the script or a person can report again. Any accepted report spends it, so one left
    // after a fail cannot pass.
    let held = match (by_agent, ticket, input.stage.as_deref()) {
        (true, Some(ticket), Some(stage)) => tickets.holds(&id, stage, &ticket).then_some(ticket),
        _ => None,
    };
    // What only a person may do, so an agent cannot pass a manual gate by itself. The script of
    // a command stage passes with its ticket.
    let ticketed_pass = what == StageAction::Pass && held.is_some();
    if by_agent && AGENT_REFUSED_ACTIONS.contains(&what) && !ticketed_pass {
        audit_denied_later(&state, &id).await;
        return forbidden(&format!("{} a stage", what.as_str()));
    }
    input.by_agent = by_agent;
    // The reason of a fail is the script's. A pass has none, and stays logged with its token's side.
    input.by_script = what == StageAction::Fail && held.is_some();
    stage_answer(StatusCode::OK, move || {
        let task = state.stages.run.act(&id, what, &input)?;
        if let Some(ticket) = held {
            state.stages.run.options.stage_tickets.spend(&id, &ticket);
        }
        Ok(json!({ "task": to_value(&task) }))
    })
    .await
}

/// Which mark a `PUT` changes, and what the agent token may not do.
#[derive(Clone, Copy)]
pub enum Mark {
    Workflow,
    Ci,
    Skip,
    ResumePlan,
}

impl Mark {
    fn refused(self) -> &'static str {
        match self {
            Mark::Workflow => "turn a workflow on or off",
            Mark::Ci => "turn a CI check on or off",
            Mark::Skip => "mark a stage to skip",
            Mark::ResumePlan => "plan the resume of a stage",
        }
    }
}

/// Whether a stage runs as a workflow, waits for CI, is skipped when the task reaches it, or
/// resumes after the plan limit that stopped it resets.
pub async fn set_mark(
    state: Arc<AppState>,
    id: String,
    body: Option<Value>,
    by_agent: bool,
    mark: Mark,
) -> Answer {
    // The agent token reaches its own task only (`agent_rules`), so `id` is its task.
    if by_agent {
        audit_denied_later(&state, &id).await;
        return forbidden(mark.refused());
    }
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    let (stage, on) = match mark_body(body.as_ref()) {
        Ok(parsed) => parsed,
        Err(error) => return zod_answer(&error),
    };
    stage_answer(StatusCode::OK, move || {
        let tasks = &state.tasks;
        let task = match mark {
            Mark::Workflow => tasks.set_workflow(&id, &stage, on)?,
            Mark::Ci => tasks.set_ci(&id, &stage, on)?,
            Mark::Skip => tasks.set_skip(&id, &stage, on)?,
            Mark::ResumePlan => state.stages.run.set_resume_plan(&id, &stage, on)?,
        };
        Ok(json!({ "task": to_value(&task) }))
    })
    .await
}

/// `{ tree }`: the tree id the person read in the approval.
fn tree_body(value: Option<&Value>) -> Result<String, ZodError> {
    let mut issues = Issues::default();
    let mut parsed = None;
    if let Some(map) = object(value, &[], &mut issues) {
        parsed = string(
            map.get("tree"),
            &[json!("tree")],
            &[Rule::Min(1), Rule::Max(64)],
            &mut issues,
        );
    }
    issues.into_result(parsed)
}

/// A person approves the exact tree a CI push under `ciPush: approved-snapshot` sends (F4). The
/// agent token never may; another tree than the one waiting answers 409 and starts nothing.
pub async fn ci_approve(
    state: Arc<AppState>,
    id: String,
    stage: String,
    body: Option<Value>,
    by_agent: bool,
) -> Answer {
    if by_agent {
        audit_denied_later(&state, &id).await;
        return forbidden("approve a CI push");
    }
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    let tree = match tree_body(body.as_ref()) {
        Ok(tree) => tree,
        Err(error) => return zod_answer(&error),
    };
    stage_answer(StatusCode::OK, move || {
        let task = state.stages.run.approve_ci(&id, &stage, &tree)?;
        Ok(json!({ "task": to_value(&task) }))
    })
    .await
}

pub async fn list_files(state: Arc<AppState>, id: String) -> Answer {
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    stage_answer(StatusCode::OK, move || {
        let task = state.tasks.get_task(&id)?;
        let files = list_stage_files(&state.data_dir, &task.id, task.workspace.as_deref());
        let files: Vec<Value> = files
            .iter()
            .map(|file| json!({ "name": file.name, "size": file.size, "modifiedAt": file.modified_at }))
            .collect();
        Ok(json!({ "files": files }))
    })
    .await
}

pub async fn read_file(state: Arc<AppState>, id: String, name: String) -> Answer {
    let (id, name) = match file_params(&id, &name) {
        Ok(params) => params,
        Err(error) => return zod_answer(&error),
    };
    let missing = format!("{id} has no {name}");
    let read = tokio::task::spawn_blocking(move || -> StageResult<Option<Value>> {
        let task = state.tasks.get_task(&id)?;
        let text = read_stage_file(&state.data_dir, &task.id, task.workspace.as_deref(), &name)
            .map_err(|error| StageError::File(error.to_string()))?;
        Ok(text.map(|text| json!({ "name": name, "text": text })))
    })
    .await;
    match read {
        Ok(Ok(Some(body))) => json_answer(StatusCode::OK, &body),
        Ok(Ok(None)) => error_answer(StatusCode::NOT_FOUND, "not_found", &missing),
        Ok(Err(error)) => stage_error(&error),
        Err(_) => internal_error(),
    }
}

/// The bytes of a stage file, for the Docs image view. Only an image comes with its type.
pub async fn read_file_raw(state: Arc<AppState>, id: String, name: String) -> Answer {
    let (id, name) = match file_params(&id, &name) {
        Ok(params) => params,
        Err(error) => return zod_answer(&error),
    };
    let missing = format!("{id} has no {name}");
    let own = name.clone();
    let read = tokio::task::spawn_blocking(move || -> StageResult<Option<Vec<u8>>> {
        let task = state.tasks.get_task(&id)?;
        read_stage_file_bytes(&state.data_dir, &task.id, task.workspace.as_deref(), &own)
            .map_err(|error| StageError::File(error.to_string()))
    })
    .await;
    match read {
        Ok(Ok(Some(bytes))) => file_answer(&name, bytes),
        Ok(Ok(None)) => error_answer(StatusCode::NOT_FOUND, "not_found", &missing),
        Ok(Err(error)) => stage_error(&error),
        Err(_) => internal_error(),
    }
}

/// An edit by hand, for example to fix the spec before approving it.
pub async fn write_file(
    state: Arc<AppState>,
    id: String,
    name: String,
    body: Option<Value>,
) -> Answer {
    let (id, name) = match file_params(&id, &name) {
        Ok(params) => params,
        Err(error) => return zod_answer(&error),
    };
    let mut issues = Issues::default();
    let text = object(body.as_ref(), &[], &mut issues)
        .and_then(|map| string(map.get("text"), &[json!("text")], &[], &mut issues));
    let text = match issues.into_result(text) {
        Ok(text) => text,
        Err(error) => return zod_answer(&error),
    };
    stage_answer(StatusCode::OK, move || {
        let task = state.tasks.get_task(&id)?;
        write_stage_file(
            &state.data_dir,
            &task.id,
            task.workspace.as_deref(),
            &name,
            &text,
        )
        .map_err(|error| StageError::File(error.to_string()))?;
        Ok(json!({ "name": name, "text": text }))
    })
    .await
}
