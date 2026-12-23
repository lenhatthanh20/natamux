//! The phone routes (Scope part 3). A phone reads, answers, and starts a task (T-0492); it never
//! deletes or edits one.

use std::sync::Arc;

use hyper::body::Incoming;
use hyper::header::{HeaderValue, SET_COOKIE};
use hyper::{HeaderMap, Method, Request, StatusCode};
use natamux_proto::tasks::task::{Task, is_task_id};
use natamux_stages::files::{list_stage_files, read_stage_file};
use serde_json::{Value, json};

use super::answers::answer;
use super::approve::{approve_view, audit_action, refused_read, stage_action};
use super::audit::{self, Event};
use super::changes::changes;
use super::edge::{
    allowed_hosts, check_request, clear_cookie, cookie_token, device_cookie, security_headers,
};
use super::list::{pr_view, tasks, view};
use super::new_task;
use super::page_files::static_file;
use super::pairing::PairError;
use super::push;
use super::screen::{SCREEN_ROWS, screen_body, screen_query, terminal_name, terminals};
use super::stop;
use crate::agents::question_rules::Reply;
use crate::http::body::read_body;
use crate::http::errors::{
    Answer, error_answer, internal_error, json_answer, not_found, stage_error, unauthorized,
};
use crate::http::routes::agents::paste_prompt;
use crate::http::routes::projects::{branches, get_settings, list_skills, remote_branches};
use crate::http::server::AppState;

pub(super) const BODY_LIMIT: usize = 64 * 1024;
const MAX_FILE_BYTES: usize = 512 * 1024;
const MAX_REPLY: usize = 4000;

pub async fn handle(request: Request<Incoming>, state: Arc<AppState>) -> Answer {
    security_headers(route(request, state).await)
}

/// The answer to a request no route may see: any one in Strict mode, or a foreign host or origin.
fn refusal(request: &Request<Incoming>, state: &AppState) -> Option<Answer> {
    // A request that is already in flight when Strict switches on gets no data.
    if super::listener::strict(state) {
        state.mobile.stop();
        let message = "Strict mode keeps task data on the Mac.";
        return Some(error_answer(StatusCode::FORBIDDEN, "forbidden", message));
    }
    let hosts = allowed_hosts(&state.mobile.settings().hosts);
    check_request(request.method(), request.headers(), &hosts)
}

async fn route(request: Request<Incoming>, state: Arc<AppState>) -> Answer {
    if let Some(refused) = refusal(&request, &state) {
        return refused;
    }
    let mobile = &state.mobile;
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
        return pair(&state, &head.headers, body).await;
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
        (&Method::GET, ["tasks", id, "changes"]) => changes(state, id.to_string()).await,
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
        (&Method::POST, ["tasks", id, "interrupt"]) => {
            stop::interrupt(state, device, id, &head.headers, body).await
        }
        // `id` is the parent: the owner answers a question of a subtask in its place.
        (&Method::POST, ["tasks", id, "answers"]) => {
            match read_body(&head.headers, body, BODY_LIMIT).await {
                Ok(body) => answer(state, device, id.to_string(), body).await,
                Err(error) => {
                    audit_action(&state, "answer", &device, id, None, "refused");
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
        (&Method::GET, ["push"]) => push::show(&state, &device),
        (&Method::POST, ["push"]) => push::set(&state, &device, &head.headers, body).await,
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

async fn pair(state: &AppState, headers: &HeaderMap, body: Incoming) -> Answer {
    let body = match read_body(headers, body, BODY_LIMIT).await {
        Ok(body) => body.unwrap_or(Value::Null),
        Err(error) => return error.answer(),
    };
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
        if let Some(pr) = pr_view(&task) {
            body["pr"] = pr;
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
pub(super) fn reply_text(body: Option<&Value>) -> Option<String> {
    let text = body?.get("text")?.as_str()?.to_string();
    let count = text.chars().count();
    let clean = text.chars().all(|c| !c.is_control() || c == '\n');
    ((1..=MAX_REPLY).contains(&count) && clean && !text.trim().is_empty()).then_some(text)
}

/// One audit line per authenticated reply. The task id is logged only when it is well formed.
fn audit_reply(state: &AppState, device: &str, id: &str, len: Option<usize>, result: &'static str) {
    audit_action(state, "reply", device, id, len, result);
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
        let reply = Reply {
            terminal: &terminal,
            seen: seen.as_deref(),
            text: &text,
        };
        let result = state.questions.reply_typed(&task, reply, paste);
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
