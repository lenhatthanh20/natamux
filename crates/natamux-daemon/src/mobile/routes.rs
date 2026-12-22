//! The phone routes (Scope part 3). A phone reads, answers, and starts a task (T-0492); it never
//! deletes or edits one.

use std::collections::HashMap;
use std::sync::Arc;

use hyper::body::Incoming;
use hyper::header::{HeaderValue, SET_COOKIE};
use hyper::{Method, Request, StatusCode};
use natamux_proto::tasks::task::{Task, TaskState, is_task_id};
use natamux_stages::files::{list_stage_files, read_stage_file};
use serde_json::{Value, json};

use super::approve::{approve_view, refused_read, stage_action};
use super::audit::{self, Event};
use super::edge::{
    allowed_hosts, check_request, clear_cookie, cookie_token, device_cookie, security_headers,
};
use super::new_task;
use super::page_files::static_file;
use super::pairing::PairError;
use super::screen::{SCREEN_ROWS, screen_body, screen_query, terminal_name, terminals};
use crate::http::body::read_body;
use crate::http::errors::{
    Answer, error_answer, internal_error, json_answer, not_found, stage_error, unauthorized,
};
use crate::http::routes::agents::paste_prompt;
use crate::http::routes::projects::{branches, get_settings, list_skills, remote_branches};
use crate::http::server::AppState;
use crate::projects::repos::DEFAULT_REPO;

const BODY_LIMIT: usize = 64 * 1024;
const MAX_FILE_BYTES: usize = 512 * 1024;
const MAX_REPLY: usize = 4000;

pub async fn handle(request: Request<Incoming>, state: Arc<AppState>) -> Answer {
    security_headers(route(request, state).await)
}

async fn route(request: Request<Incoming>, state: Arc<AppState>) -> Answer {
    let mobile = &state.mobile;
    // A request that is already in flight when Strict switches on gets no data.
    if super::listener::strict(&state) {
        mobile.stop();
        let message = "Strict mode keeps task data on the Mac.";
        return error_answer(StatusCode::FORBIDDEN, "forbidden", message);
    }
    let hosts = allowed_hosts(&mobile.settings().hosts);
    if let Some(refused) = check_request(request.method(), request.headers(), &hosts) {
        return refused;
    }
    let method = request.method().clone();
    let path = request.uri().path().to_string();
    let query = request.uri().query().unwrap_or_default().to_string();
    if method == Method::GET
        && let Some(file) = static_file(&path)
    {
        return file;
    }
    let (head, body) = request.into_parts();
    if method == Method::POST && path == "/pair" {
        return match read_body(&head.headers, body, BODY_LIMIT).await {
            Ok(body) => pair(&state, body),
            Err(error) => error.answer(),
        };
    }
    let device = cookie_token(&head.headers).and_then(|token| mobile.devices.find_by_token(&token));
    let Some(device) = device else {
        return unauthorized();
    };
    mobile.devices.touch(&device);
    let parts: Vec<&str> = path.split('/').skip(1).collect();
    match (&method, parts.as_slice()) {
        (&Method::GET, ["tasks"]) => tasks(state).await,
        (&Method::GET, ["tasks", id]) => task(state, id.to_string()).await,
        (&Method::GET, ["tasks", id, "files", name]) => {
            file(state, id.to_string(), name.to_string()).await
        }
        (&Method::GET, ["tasks", id, "screen"]) => screen(state, id.to_string(), &query).await,
        (&Method::POST, ["tasks", id, "reply"]) => {
            match read_body(&head.headers, body, BODY_LIMIT).await {
                Ok(body) => reply(state, device, id.to_string(), body).await,
                Err(error) => {
                    audit_reply(&state, &device, id, None, "refused");
                    error.answer()
                }
            }
        }
        (&Method::POST, ["tasks", id, "stage"]) => {
            match read_body(&head.headers, body, BODY_LIMIT).await {
                Ok(body) => stage_action(state, device, id.to_string(), body).await,
                Err(error) => {
                    refused_read(&state, &device, id);
                    error.answer()
                }
            }
        }
        (&Method::GET, ["new-task"]) => new_task::form(state).await,
        // The desktop's own reads, so the form follows the same rules.
        (&Method::GET, ["repos", id, "settings"]) => get_settings(state, id.to_string()).await,
        (&Method::GET, ["repos", id, "skills"]) => list_skills(state, id.to_string()).await,
        (&Method::GET, ["git", "branches"]) => branches(state, &query).await,
        (&Method::GET, ["git", "remote-branches"]) => remote_branches(state, &query).await,
        (&Method::POST, ["workspaces"]) => new_task::post(state, device, &head.headers, body).await,
        (&Method::POST, ["logout"]) => logout(&state, &device),
        _ => not_found(method.as_str(), &path),
    }
}

fn event(name: &'static str, result: &'static str) -> Event<'static> {
    Event {
        name,
        device: None,
        task: None,
        len: None,
        result,
    }
}

fn pair(state: &AppState, body: Option<Value>) -> Answer {
    let body = body.unwrap_or(Value::Null);
    let code = body["code"].as_str().unwrap_or_default();
    let name = body["name"].as_str().unwrap_or_default();
    let log = |name: &'static str, result: &'static str| {
        audit::write(&state.data_dir, &event(name, result));
    };
    match state.mobile.pairing.redeem(code) {
        Ok(()) => {}
        Err(PairError::Wrong) => {
            log("pair-failed", "refused");
            return error_answer(StatusCode::BAD_REQUEST, "wrong_code", "The code is wrong.");
        }
        // No active pairing: nothing to guess, and this route needs no cookie, so no line.
        Err(PairError::Idle) => {
            return error_answer(StatusCode::BAD_REQUEST, "wrong_code", "The code is wrong.");
        }
        Err(error @ (PairError::Locked | PairError::StillLocked)) => {
            // One line per lock, not one per try while it holds.
            if error == PairError::Locked {
                log("pair-locked", "refused");
            }
            return error_answer(
                StatusCode::TOO_MANY_REQUESTS,
                "locked",
                "Too many tries. Wait a minute.",
            );
        }
    }
    let Ok((id, token)) = state.mobile.devices.add(name) else {
        log("pair", "error");
        return internal_error();
    };
    let done = Event {
        device: Some(&id),
        ..event("pair", "ok")
    };
    audit::write(&state.data_dir, &done);
    let mut answer = json_answer(StatusCode::OK, &json!({ "ok": true, "id": id }));
    if let Ok(cookie) = HeaderValue::from_str(&device_cookie(&token)) {
        answer.headers_mut().insert(SET_COOKIE, cookie);
    }
    answer
}

fn logout(state: &AppState, device: &str) -> Answer {
    if state.mobile.devices.revoke(device).is_err() {
        let failed = Event {
            device: Some(device),
            ..event("logout", "error")
        };
        audit::write(&state.data_dir, &failed);
        return internal_error();
    }
    let done = Event {
        device: Some(device),
        ..event("logout", "ok")
    };
    audit::write(&state.data_dir, &done);
    let mut answer = json_answer(StatusCode::OK, &json!({ "ok": true }));
    if let Ok(cookie) = HeaderValue::from_str(&clear_cookie()) {
        answer.headers_mut().insert(SET_COOKIE, cookie);
    }
    answer
}

/// The groups of the desktop sidebar (`row_tier`), but a task that waits for approval needs the
/// user: answering what waits is what the phone is for.
pub(super) fn group(state: TaskState) -> &'static str {
    match state {
        TaskState::NeedsInput | TaskState::Failed | TaskState::Blocked | TaskState::Review => {
            "needs-you"
        }
        TaskState::Ready | TaskState::Running => "working",
        _ => "idle",
    }
}

/// The fields of a task the phone shows: a small copy, so the task store lock is short.
struct Row {
    id: String,
    title: String,
    repo: Option<String>,
    stage: String,
    state: TaskState,
    created_at: String,
    updated_at: String,
}

fn row_of(task: &Task) -> Row {
    Row {
        id: task.id.clone(),
        title: task.title.clone(),
        repo: task.repo.clone(),
        stage: task.stage.clone(),
        state: task.state,
        created_at: task.created_at.clone(),
        updated_at: task.updated_at.clone(),
    }
}

fn row_json(project: &str, row: &Row) -> Value {
    json!({
        "id": row.id,
        "title": row.title,
        "project": project,
        "stage": row.stage,
        "state": row.state.name(),
        "group": group(row.state),
        "waits": (row.state == TaskState::Review).then_some("approve"),
        // No "waiting since" field exists: the last change of the task is the wait age.
        "since": row.updated_at,
        "createdAt": row.created_at,
        "updatedAt": row.updated_at,
    })
}

pub(super) fn view(state: &AppState, task: &Task) -> Value {
    let project = state
        .repos
        .get(task.repo.as_deref())
        .map(|repo| repo.name)
        .unwrap_or_default();
    row_json(&project, &row_of(task))
}

/// The open tasks as the phone list shows them: needs-you first, then newest created, as the
/// desktop sidebar's default sort (`newest_first` in natamux-app).
fn list_body(rows: Vec<Row>, names: &HashMap<String, String>) -> Value {
    let mut open = rows;
    open.sort_by(|a, b| {
        (group(b.state) == "needs-you")
            .cmp(&(group(a.state) == "needs-you"))
            .then_with(|| b.created_at.cmp(&a.created_at))
            .then_with(|| b.id.cmp(&a.id))
    });
    let list: Vec<Value> = open
        .iter()
        .map(|row| {
            let id = row.repo.as_deref().unwrap_or(DEFAULT_REPO);
            row_json(names.get(id).map_or("", String::as_str), row)
        })
        .collect();
    json!({ "tasks": list })
}

/// The tasks the desktop sidebar lists (`workspace_groups_of` in natamux-app): a workspace, not
/// finished. Repeated here because the daemon must not depend on the app.
fn listed(task: &Task) -> bool {
    task.workspace.is_some() && !task.state.is_finished()
}

async fn tasks(state: Arc<AppState>) -> Answer {
    let read = tokio::task::spawn_blocking(move || {
        // `scan` copies only what the page shows, and only for tasks the sidebar shows.
        let rows = state
            .tasks
            .scan(|task| listed(task).then(|| row_of(task)))
            .map_err(|error| error.to_string())?;
        // An unknown project gives an empty name, as `view` does.
        let names: HashMap<String, String> = state
            .repos
            .list()
            .unwrap_or_default()
            .into_iter()
            .map(|repo| (repo.id, repo.name))
            .collect();
        Ok::<_, String>(list_body(rows, &names))
    })
    .await;
    match read {
        Ok(Ok(body)) => json_answer(StatusCode::OK, &body),
        _ => internal_error(),
    }
}

pub(super) fn known_task(state: &AppState, id: &str) -> Result<Task, Box<Answer>> {
    if !is_task_id(id) {
        return Err(Box::new(not_found("GET", id)));
    }
    state.tasks.get_task(id).map_err(|_| {
        Box::new(error_answer(
            StatusCode::NOT_FOUND,
            "not_found",
            "No such task.",
        ))
    })
}

async fn task(state: Arc<AppState>, id: String) -> Answer {
    let read = tokio::task::spawn_blocking(move || {
        let task = known_task(&state, &id)?;
        let files = list_stage_files(&state.data_dir, &task.id, task.workspace.as_deref());
        let files: Vec<Value> = files
            .iter()
            .map(|file| {
                json!({ "name": file.name, "size": file.size, "modifiedAt": file.modified_at })
            })
            .collect();
        let mut body = view(&state, &task);
        body["files"] = Value::Array(files);
        body["terminals"] = terminals(&state, &task);
        if let Some(approve) = approve_view(&state, &task) {
            body["approve"] = approve;
        }
        if let Some(summary) = &task.summary {
            body["summary"] = json!(summary);
        }
        // The page sends it back with a reply, so a late answer is told from a new prompt.
        if let Some(question) = state.questions.waiting(&task) {
            body["question"] = json!(question);
        }
        Ok::<_, Box<Answer>>(body)
    })
    .await;
    match read {
        Ok(Ok(body)) => json_answer(StatusCode::OK, &body),
        Ok(Err(answer)) => *answer,
        Err(_) => internal_error(),
    }
}

/// `text` cut to `max` bytes at a character border.
fn cut(mut text: String, max: usize) -> String {
    if text.len() > max {
        let mut end = max;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
}

/// A file as the page reads it. `truncated`: the text is only the start of the file.
fn file_body(name: &str, text: String) -> Value {
    let size = text.len();
    let text = cut(text, MAX_FILE_BYTES);
    let truncated = text.len() < size;
    json!({ "name": name, "text": text, "truncated": truncated })
}

async fn file(state: Arc<AppState>, id: String, name: String) -> Answer {
    let read = tokio::task::spawn_blocking(move || -> Result<Value, Box<Answer>> {
        let task = known_task(&state, &id)?;
        let text = read_stage_file(&state.data_dir, &task.id, task.workspace.as_deref(), &name)
            .map_err(|error| {
                Box::new(error_answer(
                    StatusCode::BAD_REQUEST,
                    "invalid_request",
                    &error.to_string(),
                ))
            })?;
        match text {
            Some(text) => Ok(file_body(&name, text)),
            None => Err(Box::new(error_answer(
                StatusCode::NOT_FOUND,
                "not_found",
                "No such file.",
            ))),
        }
    })
    .await;
    match read {
        Ok(Ok(body)) => json_answer(StatusCode::OK, &body),
        Ok(Err(answer)) => *answer,
        Err(_) => internal_error(),
    }
}

async fn screen(state: Arc<AppState>, id: String, query: &str) -> Answer {
    let (terminal, rev) = match screen_query(query) {
        Ok(asked) => asked,
        Err(answer) => return *answer,
    };
    let read = tokio::task::spawn_blocking(move || {
        let task = known_task(&state, &id)?;
        state
            .terminals
            .screen_rows(&task.id, &terminal, SCREEN_ROWS, rev.as_deref())
            .map(|read| screen_body(&terminal, &read, SCREEN_ROWS))
            .ok_or_else(|| {
                Box::new(error_answer(
                    StatusCode::NOT_FOUND,
                    "not_found",
                    "The shell is not open.",
                ))
            })
    })
    .await;
    match read {
        Ok(Ok(body)) => json_answer(StatusCode::OK, &body),
        Ok(Err(answer)) => *answer,
        Err(_) => internal_error(),
    }
}

/// 1 to 4000 characters; a line break is the only control character.
fn reply_text(body: Option<&Value>) -> Option<String> {
    let text = body?.get("text")?.as_str()?.to_string();
    let count = text.chars().count();
    let clean = text.chars().all(|c| !c.is_control() || c == '\n');
    ((1..=MAX_REPLY).contains(&count) && clean && !text.trim().is_empty()).then_some(text)
}

/// One audit line per authenticated reply. The task id is logged only when it is well formed.
fn audit_reply(state: &AppState, device: &str, id: &str, len: Option<usize>, result: &'static str) {
    let line = Event {
        name: "reply",
        device: Some(device),
        task: is_task_id(id).then_some(id),
        len,
        result,
    };
    audit::write(&state.data_dir, &line);
}

async fn reply(state: Arc<AppState>, device: String, id: String, body: Option<Value>) -> Answer {
    let Some(text) = reply_text(body.as_ref()) else {
        audit_reply(&state, &device, &id, None, "refused");
        return error_answer(
            StatusCode::BAD_REQUEST,
            "invalid_request",
            "Send text of 1 to 4000 characters, with no control characters.",
        );
    };
    let len = text.chars().count();
    let terminal = match terminal_name(body.as_ref().and_then(|body| body.get("terminal"))) {
        Ok(terminal) => terminal,
        Err(answer) => {
            audit_reply(&state, &device, &id, Some(len), "refused");
            return *answer;
        }
    };
    let seen = body
        .as_ref()
        .and_then(|body| body["question"].as_str())
        .map(str::to_string);
    let sent = tokio::task::spawn_blocking(move || {
        let task = match known_task(&state, &id) {
            Ok(task) => task,
            Err(answer) => {
                audit_reply(&state, &device, &id, Some(len), "refused");
                return Err(answer);
            }
        };
        // paste_prompt wakes a paused agent and refuses a shell: a reply never runs as a command.
        let paste = || paste_prompt(&state, &task.id, &terminal, &text);
        let result = state
            .questions
            .reply_typed(&task, &terminal, seen.as_deref(), paste);
        let word = if matches!(result, Ok(None)) {
            "ok"
        } else {
            "refused"
        };
        // The length only: the text may hold a secret.
        audit_reply(&state, &device, &task.id, Some(len), word);
        match result {
            Ok(None) => Ok(()),
            Ok(Some(_)) => Err(Box::new(error_answer(
                StatusCode::CONFLICT,
                "answered",
                "This question was already answered; nothing sent.",
            ))),
            Err(error) => Err(Box::new(stage_error(&error))),
        }
    })
    .await;
    match sent {
        Ok(Ok(())) => json_answer(StatusCode::OK, &json!({ "ok": true })),
        Ok(Err(answer)) => *answer,
        Err(_) => internal_error(),
    }
}

#[cfg(test)]
#[path = "routes_tests.rs"]
mod tests;
