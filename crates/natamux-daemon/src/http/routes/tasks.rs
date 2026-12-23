//! The task routes (`routes/tasks.ts`). The store does file and SQLite work, so each call runs on
//! a blocking thread.

use std::sync::Arc;
use std::time::Instant;

use hyper::StatusCode;
use natamux_core::events::schema::{DAEMON_ONLY_EVENT_TYPES, GATE_EVENT_TYPES};
use natamux_core::tasks::attachments::base64_length;
use natamux_core::tasks::inputs::{
    apply_event_input, attachment_params, attachments_body, issue_link_body, list_query,
    task_id_param, task_repo_body, template_id_param,
};
use natamux_core::workspaces::text_find::{FindOptions, Matcher};
use natamux_proto::tasks::attachments::MAX_TASK_ATTACHMENT_SIZE;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_store::attachments::{list_attachments, read_attachment};
use serde_json::{Value, json};

use crate::http::agent_rules::{Caller, audit_denied_later};
use crate::http::errors::{
    Answer, error_answer, file_answer, forbidden, internal_error, json_answer, task_error,
    workspace_error, zod_answer,
};
use crate::http::routes::agent_fields;
use crate::http::routes::stages::stage_answer;
use crate::http::routes::workspaces::bool_query;
use crate::http::server::{AppState, query_value};
use crate::privacy::audit;
use crate::shared::event_bus::task_view;
use crate::stages::run::EventInput;
use crate::tasks::errors::{TaskError, TaskResult};
use crate::tasks::model_note::model_note;
use crate::tasks::search::search_tasks;
use crate::tasks::upload::decode_attachments;
use crate::workspaces::search::SEARCH_TIME;

const SEARCH_HITS: usize = 20;
const MAX_SEARCH_HITS: usize = 100;

/// A new task may bring its attachments in its JSON body, as base64.
pub fn new_task_body_limit() -> usize {
    (base64_length(MAX_TASK_ATTACHMENT_SIZE) + 1_000_000) as usize
}

/// Runs store work on a blocking thread and answers with its JSON, or its error.
pub async fn answer(
    status: StatusCode,
    work: impl FnOnce() -> TaskResult<Value> + Send + 'static,
) -> Answer {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(body)) => json_answer(status, &body),
        Ok(Err(error)) => task_error(&error),
        Err(_) => internal_error(),
    }
}

fn to_value<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

pub async fn list_tasks(state: Arc<AppState>, state_query: Option<Value>) -> Answer {
    let wanted = match list_query(state_query.as_ref()) {
        Ok(wanted) => wanted,
        Err(error) => return zod_answer(&error),
    };
    answer(StatusCode::OK, move || {
        let filter = wanted.and_then(|name| serde_json::from_value::<TaskState>(json!(name)).ok());
        Ok(json!({ "tasks": to_value(&state.tasks.list_tasks(filter)?) }))
    })
    .await
}

/// The lines of all tasks with a text. Case does not count.
pub async fn search(state: Arc<AppState>, query: &str) -> Answer {
    let invalid = |message| error_answer(StatusCode::BAD_REQUEST, "invalid_request", message);
    let text = query_value(query, "text");
    let text = text.as_ref().and_then(Value::as_str).unwrap_or_default();
    let Ok(Some(matcher)) = Matcher::new(text.trim(), FindOptions::default()) else {
        return invalid("text: The search text is empty or too long");
    };
    let limit: Option<usize> = match query_value(query, "limit") {
        None => Some(SEARCH_HITS),
        Some(limit) => limit.as_str().and_then(|limit| limit.parse().ok()),
    };
    let Some(limit) = limit.filter(|limit| (1..=MAX_SEARCH_HITS).contains(limit)) else {
        return invalid("limit: Give a number from 1 to 100");
    };
    answer(StatusCode::OK, move || {
        let tasks = state.tasks.list_tasks(None)?;
        let until = Instant::now() + SEARCH_TIME;
        let found = search_tasks(&state.data_dir, &tasks, &matcher, limit, until);
        Ok(to_value(&found))
    })
    .await
}

/// The direct subtasks of a task. An agent gets the short view of each, as when it reads one.
pub async fn list_subtasks(
    state: Arc<AppState>,
    id: String,
    state_query: Option<Value>,
    by_agent: bool,
) -> Answer {
    let wanted = match list_query(state_query.as_ref()) {
        Ok(wanted) => wanted,
        Err(error) => return zod_answer(&error),
    };
    answer(StatusCode::OK, move || {
        let id = task_id_param(&id)?;
        state.tasks.get_task(&id)?;
        let mut subtasks = state.tasks.subtasks_of(&id)?;
        if let Some(wanted) = &wanted {
            subtasks.retain(|task| task.state.name() == wanted);
        }
        let view: fn(&Task) -> Value = if by_agent { task_view } else { to_value };
        let tasks: Vec<Value> = subtasks.iter().map(view).collect();
        Ok(json!({ "tasks": tasks }))
    })
    .await
}

pub async fn create_task(state: Arc<AppState>, body: Option<Value>, who: &Caller) -> Answer {
    // An agent makes subtasks of its own task only (`natamux task create --parent`).
    let parent = body
        .as_ref()
        .and_then(|body| body.get("parentId"))
        .and_then(Value::as_str);
    if let Caller::Agent(own) = who {
        if parent != Some(own.as_str()) {
            audit_denied_later(&state, own).await;
            return forbidden("make a task that is not a subtask of this one");
        }
        if let Some(refused) = agent_fields::refused(&state, own, body.as_ref(), None).await {
            return refused;
        }
    }
    answer(StatusCode::CREATED, move || {
        let object = body.clone().unwrap_or_else(|| json!({}));
        let repo = task_repo_body(&object)?;
        let uploads = attachments_body(&object)?;
        check_repo(&state, repo.as_deref(), &object)?;
        let files = decode_attachments(&uploads)?;
        let task = state.tasks.create_task(body.as_ref(), &files, true)?;
        let mut made = json!({ "task": to_value(&task) });
        if task.model.is_some() {
            let steps = state.tasks.steps_of(&task)?;
            let trusted = state.stages.run.repo_trusted(&task);
            if let Some(note) = model_note(&task, &steps, trusted) {
                made["modelNote"] = json!(note);
            }
        }
        Ok(made)
    })
    .await
}

/// The project of a new task must exist. A subtask that names none is in its parent's project,
/// not in the default one. An unknown parent is refused when the task is made.
fn check_repo(state: &AppState, repo: Option<&str>, body: &Value) -> TaskResult<()> {
    match body.get("parentId").and_then(Value::as_str) {
        Some(parent) if repo.is_none() => {
            if let Ok(parent) = state.tasks.get_task(parent) {
                state.repos.get(parent.repo.as_deref())?;
            }
        }
        _ => {
            state.repos.get(repo)?;
        }
    }
    Ok(())
}

pub async fn get_task(state: Arc<AppState>, id: String) -> Answer {
    answer(StatusCode::OK, move || {
        let id = task_id_param(&id)?;
        Ok(json!({ "task": to_value(&state.tasks.get_task(&id)?) }))
    })
    .await
}

/// The task and everything stored with it. A workspace and its branch go too; uncommitted changes
/// refuse the delete, so the task, the worktree and the branch all stay. `force=true` discards
/// them instead.
pub async fn delete_task(state: Arc<AppState>, id: String, query: &str) -> Answer {
    let force = match bool_query(query, "force") {
        Ok(force) => force,
        Err(error) => return zod_answer(&error),
    };
    let work = move || -> Result<Value, Box<Answer>> {
        let id = task_id_param(&id).map_err(|error| Box::new(zod_answer(&error)))?;
        let deleted = state.workspaces.delete_task_and_workspace(&id, force);
        let result = if deleted.is_ok() { "ok" } else { "refused" };
        audit::write(&state.data_dir, "task.delete", &id, result);
        let tasks = deleted.map_err(|error| Box::new(workspace_error(&error)))?;
        state.terminals.revoke_agent(&id);
        Ok(json!({ "id": id, "tasks": to_value(&tasks) }))
    };
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(body)) => json_answer(StatusCode::OK, &body),
        Ok(Err(refused)) => *refused,
        Err(_) => internal_error(),
    }
}

pub async fn update_task(
    state: Arc<AppState>,
    id: String,
    body: Option<Value>,
    who: &Caller,
) -> Answer {
    if let Caller::Agent(own) = who
        && let Some(refused) = agent_fields::refused(&state, own, body.as_ref(), Some(&id)).await
    {
        return refused;
    }
    answer(StatusCode::OK, move || {
        let id = task_id_param(&id)?;
        Ok(json!({ "task": to_value(&state.tasks.update_task(&id, body.as_ref())?) }))
    })
    .await
}

pub async fn list_events(state: Arc<AppState>, id: String) -> Answer {
    answer(StatusCode::OK, move || {
        let id = task_id_param(&id)?;
        Ok(json!({ "events": to_value(&state.tasks.list_events(&id)?) }))
    })
    .await
}

/// An event from a person or an agent. The agent token may not pass a gate, and what it sends is
/// the agent's whatever source it names.
pub async fn post_event(
    state: Arc<AppState>,
    id: String,
    body: Option<Value>,
    by_agent: bool,
) -> Answer {
    let id = match task_id_param(&id) {
        Ok(id) => id,
        Err(error) => return zod_answer(&error),
    };
    let mut input = match apply_event_input(body.as_ref()) {
        Ok(input) => input,
        Err(error) => return zod_answer(&error),
    };
    if by_agent {
        let kind = input.get("type").and_then(Value::as_str).unwrap_or("");
        if GATE_EVENT_TYPES.contains(&kind) || DAEMON_ONLY_EVENT_TYPES.contains(&kind) {
            // The agent token reaches its own task only (`agent_rules`), so `id` is its task.
            audit_denied_later(&state, &id).await;
            return forbidden(&format!("send {kind}"));
        }
        input.insert("source".into(), json!("agent"));
    }
    let input = EventInput {
        source: input
            .get("source")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        kind: input
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        payload: input
            .get("payload")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default(),
    };
    // Any event may end the step before a branch, whose conditions are checked first. Only the
    // daemon picks the path.
    stage_answer(StatusCode::OK, move || {
        if !by_agent && input.kind == "agent.resumed" {
            let text = |name: &str| input.payload.get(name).and_then(Value::as_str);
            let run = &state.stages.run;
            run.refuse_held_resume(&id, text("stage"), text("agent"))?;
        }
        let event = state.stages.run.with_path(&id, input)?;
        let applied = state.tasks.apply_event(&id, Some(&event.to_value()))?;
        Ok(json!({ "task": to_value(&applied.task), "accepted": applied.accepted, "moved": applied.moved }))
    })
    .await
}

pub async fn list_templates(state: Arc<AppState>) -> Answer {
    answer(StatusCode::OK, move || {
        Ok(json!({ "templates": to_value(&state.templates.list()?) }))
    })
    .await
}

pub async fn save_template(state: Arc<AppState>, body: Option<Value>) -> Answer {
    answer(StatusCode::CREATED, move || {
        Ok(json!({ "template": to_value(&state.templates.save(body.as_ref())?) }))
    })
    .await
}

pub async fn task_from_template(state: Arc<AppState>, id: String, body: Option<Value>) -> Answer {
    answer(StatusCode::CREATED, move || {
        let id = template_id_param(&id)?;
        let repo = task_repo_body(body.as_ref().unwrap_or(&json!({})))?;
        state.repos.get(repo.as_deref())?;
        Ok(json!({ "task": to_value(&state.templates.create_task(&id, body.as_ref())?) }))
    })
    .await
}

pub fn list_jobs(state: &AppState) -> Answer {
    json_answer(
        StatusCode::OK,
        &json!({ "jobs": to_value(&state.jobs.list()) }),
    )
}

pub async fn list_task_attachments(state: Arc<AppState>, id: String) -> Answer {
    answer(StatusCode::OK, move || {
        let id = task_id_param(&id)?;
        state.tasks.get_task(&id)?;
        let attachments = list_attachments(&state.data_dir, &id)?;
        Ok(json!({ "attachments": to_value(&attachments) }))
    })
    .await
}

/// The bytes of an attachment, sent as `file_answer` says.
pub async fn get_attachment(state: Arc<AppState>, id: String, name: String) -> Answer {
    let work = move || -> TaskResult<Result<(String, Vec<u8>), Answer>> {
        let (id, name) = attachment_params(&id, &name)?;
        state.tasks.get_task(&id)?;
        let bytes = read_attachment(&state.data_dir, &id, &name)
            .map_err(|error| TaskError::Attachment(error.to_string()))??;
        Ok(match bytes {
            Some(bytes) => Ok((name, bytes)),
            None => Err(error_answer(
                StatusCode::NOT_FOUND,
                "not_found",
                &format!("{id} has no {name}"),
            )),
        })
    };
    let (name, bytes) = match tokio::task::spawn_blocking(work).await {
        Ok(Ok(Ok(found))) => found,
        Ok(Ok(Err(missing))) => return missing,
        Ok(Err(error)) => return task_error(&error),
        Err(_) => return internal_error(),
    };
    file_answer(&name, bytes)
}

pub async fn link_issue(state: Arc<AppState>, id: String, body: Option<Value>) -> Answer {
    answer(StatusCode::OK, move || {
        let id = task_id_param(&id)?;
        let link = issue_link_body(body.as_ref())?;
        Ok(json!({ "task": to_value(&state.tasks.link_issue(&id, &link, "human")?) }))
    })
    .await
}
