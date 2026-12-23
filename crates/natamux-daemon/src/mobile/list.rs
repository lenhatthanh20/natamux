//! `GET /tasks` of the phone: the tasks the desktop sidebar lists, each parent with its subtasks.

use std::collections::HashMap;
use std::sync::Arc;

use hyper::StatusCode;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_stages::subtasks_section::pr_number;
use serde_json::{Value, json};

use super::subtasks::{Sub, add_subtasks, failure_note, sub_of};
use crate::http::errors::{Answer, internal_error, json_answer};
use crate::http::server::AppState;
use crate::projects::repos::DEFAULT_REPO;
use crate::tasks::service::TaskService;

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
    parent_id: Option<String>,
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
        parent_id: task.parent_id.clone(),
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
        "parentId": row.parent_id,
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

/// The pull request of the single task view. The page makes a link of the address, so only an https
/// one is sent. `state` and `checks` are null until GitHub was asked.
pub(super) fn pr_view(task: &Task) -> Option<Value> {
    let url = task.pr.as_deref()?;
    let status = task.pr_status.as_ref();
    Some(json!({
        "number": pr_number(url).and_then(|digits| digits.parse::<u64>().ok()),
        "url": url.starts_with("https://").then_some(url),
        "state": status.map(|status| status.state.as_str()),
        "checks": status.map(|status| status.checks.as_str()),
    }))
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

/// Adds to each failed row why it failed.
fn add_reasons(tasks: &TaskService, body: &mut Value) {
    for row in body["tasks"].as_array_mut().into_iter().flatten() {
        if row["state"] == TaskState::Failed.name() {
            let reason = row["id"].as_str().and_then(|id| failure_note(tasks, id));
            row["reason"] = json!(reason);
        }
    }
}

/// The tasks the desktop sidebar lists (`workspace_groups_of` in natamux-app): a workspace, not
/// finished. Repeated here because the daemon must not depend on the app.
pub(super) fn listed(task: &Task) -> bool {
    task.workspace.is_some() && !task.state.is_finished()
}

pub(super) async fn tasks(state: Arc<AppState>) -> Answer {
    let read = tokio::task::spawn_blocking(move || {
        // `scan` copies only what the page shows, and only for tasks the sidebar shows and their
        // subtasks.
        let found = state
            .tasks
            .scan(|task| {
                let (row, sub) = (listed(task).then(|| row_of(task)), sub_of(task));
                (row.is_some() || sub.is_some()).then_some((row, sub))
            })
            .map_err(|error| error.to_string())?;
        let (rows, subs): (Vec<Option<Row>>, Vec<Option<Sub>>) = found.into_iter().unzip();
        let rows: Vec<Row> = rows.into_iter().flatten().collect();
        // An unknown project gives an empty name, as `view` does.
        let names: HashMap<String, String> = state
            .repos
            .list()
            .unwrap_or_default()
            .into_iter()
            .map(|repo| (repo.id, repo.name))
            .collect();
        let mut body = list_body(rows, &names);
        add_reasons(&state.tasks, &mut body);
        add_subtasks(
            &state.tasks,
            &mut body,
            subs.into_iter().flatten().collect(),
        );
        Ok::<_, String>(body)
    })
    .await;
    match read {
        Ok(Ok(body)) => json_answer(StatusCode::OK, &body),
        _ => internal_error(),
    }
}

#[cfg(test)]
#[path = "list_tests.rs"]
mod tests;
