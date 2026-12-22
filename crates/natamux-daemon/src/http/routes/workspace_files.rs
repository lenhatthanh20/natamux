//! The routes that read a workspace (`routes/workspaces.ts`): its changes, their diffs and images,
//! its graph, and the files explorer with its editor. Git and file reads run on blocking threads.

use std::sync::Arc;

use hyper::{HeaderMap, StatusCode};
use natamux_core::tasks::inputs::task_id_param;
use natamux_core::zod::{Issues, Rule, ZodError, object, one_of, string};
use natamux_git::changes::change_json;
use natamux_proto::workspaces::changes::{ChangeScope, ImageSide};
use natamux_proto::workspaces::workspace::{GitGraph, GraphCommit, PushStatus};
use serde_json::{Value, json};

use crate::http::body::sandboxed_bytes;
use crate::http::errors::{Answer, internal_error, workspace_error, zod_answer};
use crate::http::routes::workspaces::answer;
use crate::http::server::{AppState, query_value};
use crate::workspaces::errors::WorkspaceError;

fn to_value<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// Runs one query schema: its value, or the 400 answer.
pub(crate) fn parsed<T>(read: impl FnOnce(&mut Issues) -> Option<T>) -> Result<T, Box<Answer>> {
    let mut issues = Issues::default();
    let value = read(&mut issues);
    issues
        .into_result(value)
        .map_err(|error| Box::new(zod_answer(&error)))
}

pub(crate) fn param(id: &str) -> Result<String, Box<Answer>> {
    task_id_param(id).map_err(|error| Box::new(zod_answer(&error)))
}

/// `changedFileQuerySchema`: the path of a file, 1 to 1024 characters.
fn path_query(query: &str, issues: &mut Issues) -> Option<String> {
    string(
        query_value(query, "path").as_ref(),
        &[json!("path")],
        &[Rule::Min(1), Rule::Max(1024)],
        issues,
    )
}

/// `freshQuerySchema`: `?fresh=1` reads git now.
fn fresh_query(query: &str, issues: &mut Issues) -> Option<bool> {
    match query_value(query, "fresh") {
        None => Some(false),
        Some(value) => one_of(Some(&value), &[json!("fresh")], &["1"], issues).map(|_| true),
    }
}

/// `?scope=uncommitted|branch`: what the working tree is compared with; the last commit when it is
/// not there.
fn scope_query(query: &str, issues: &mut Issues) -> Option<ChangeScope> {
    let Some(value) = query_value(query, "scope") else {
        return Some(ChangeScope::Uncommitted);
    };
    let names = ChangeScope::ALL.map(ChangeScope::name);
    let name = one_of(Some(&value), &[json!("scope")], &names, issues)?;
    ChangeScope::ALL
        .into_iter()
        .find(|scope| scope.name() == name)
}

pub async fn changes(state: Arc<AppState>, id: String, query: &str) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    let (scope, fresh) = match parsed(|issues| {
        let scope = scope_query(query, issues);
        let fresh = fresh_query(query, issues);
        scope.zip(fresh)
    }) {
        Ok(found) => found,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        // The shared list, not a copy of it.
        let changes = state.workspaces.change_list(&id, scope, fresh)?;
        let list: Vec<Value> = changes
            .entries
            .iter()
            .map(|entry| change_json(entry, true))
            .collect();
        Ok(json!({ "changes": list }))
    })
    .await
}

pub async fn changed_file(state: Arc<AppState>, id: String, query: &str) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    let (path, scope) = match parsed(|issues| {
        let path = path_query(query, issues);
        let scope = scope_query(query, issues);
        path.zip(scope)
    }) {
        Ok(found) => found,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        let diff = state.workspaces.file_diff_in(&id, scope, &path)?;
        Ok(to_value(&diff))
    })
    .await
}

/// The files a person marked as viewed, and which of them changed since.
pub async fn viewed_files(state: Arc<AppState>, id: String) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        let files = state.workspaces.viewed_files(&id)?;
        Ok(json!({ "files": to_value(&files) }))
    })
    .await
}

/// A path and the `contentId` of the diff the person read; null takes the mark away.
fn mark_body(body: Option<&Value>, issues: &mut Issues) -> Option<(String, Option<String>)> {
    let map = object(body, &[], issues)?;
    let rules = [Rule::Min(1), Rule::Max(1024)];
    let path = string(map.get("path"), &[json!("path")], &rules, issues);
    let content_id = match map.get("contentId") {
        Some(Value::Null) => Some(None),
        id => {
            let rules = [Rule::Min(1), Rule::Max(100)];
            string(id, &[json!("contentId")], &rules, issues).map(Some)
        }
    };
    path.zip(content_id)
}

/// Marks one file as viewed, or takes its mark away. Answers every mark, as the read does.
pub async fn mark_viewed(state: Arc<AppState>, id: String, body: Option<Value>) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    let (path, content_id) = match parsed(|issues| mark_body(body.as_ref(), issues)) {
        Ok(mark) => mark,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        let files = state.workspaces.mark_viewed(&id, &path, content_id)?;
        Ok(json!({ "files": to_value(&files) }))
    })
    .await
}

/// What git ignores in the worktree and a removal deletes with it, for the Remove dialogs.
pub async fn ignored_files(state: Arc<AppState>, id: String) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        Ok(to_value(&state.workspaces.ignored_files(&id)?))
    })
    .await
}

fn side_of(name: &str) -> ImageSide {
    if name == "original" {
        ImageSide::Original
    } else {
        ImageSide::Modified
    }
}

/// `?side=original|modified`; the working tree when it is not there.
fn side_query(query: &str, issues: &mut Issues) -> Option<ImageSide> {
    match query_value(query, "side") {
        None => Some(ImageSide::Modified),
        Some(value) => one_of(
            Some(&value),
            &[json!("side")],
            &["original", "modified"],
            issues,
        )
        .map(|name| side_of(&name)),
    }
}

/// Who last changed each line of a file.
pub async fn blame(state: Arc<AppState>, id: String, query: &str) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    let ((path, side), scope) = match parsed(|issues| {
        let path = path_query(query, issues);
        let side = side_query(query, issues);
        let scope = scope_query(query, issues);
        path.zip(side).zip(scope)
    }) {
        Ok(found) => found,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        let blame = state.workspaces.blame(&id, scope, &path, side)?;
        Ok(to_value(&blame))
    })
    .await
}

/// The bytes of one side of a changed image.
pub async fn changed_image(state: Arc<AppState>, id: String, query: &str) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    let (path, side, scope) = match parsed(|issues| {
        let path = path_query(query, issues);
        let scope = scope_query(query, issues);
        let side = one_of(
            query_value(query, "side").as_ref(),
            &[json!("side")],
            &["original", "modified"],
            issues,
        );
        path.zip(side).zip(scope)
    }) {
        Ok(((path, side), scope)) => (path, side_of(&side), scope),
        Err(answer) => return *answer,
    };
    let read =
        tokio::task::spawn_blocking(move || state.workspaces.file_image(&id, scope, &path, side));
    match read.await {
        Ok(Ok((kind, bytes))) => sandboxed_bytes(&kind, bytes),
        Ok(Err(error)) => workspace_error(&error),
        Err(_) => internal_error(),
    }
}

/// `treeQuerySchema`: one folder; the worktree root is the empty path.
pub async fn tree(state: Arc<AppState>, id: String, query: &str) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    let path = match parsed(|issues| match query_value(query, "path") {
        None => Some(String::new()),
        Some(value) => string(Some(&value), &[json!("path")], &[Rule::Max(1024)], issues),
    }) {
        Ok(path) => path,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        Ok(json!({ "entries": to_value(&state.workspaces.tree(&id, &path)?) }))
    })
    .await
}

/// Every file of the worktree that git tracks or would add, for Open a file by name.
pub async fn file_names(state: Arc<AppState>, id: String) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        Ok(to_value(&*state.workspaces.file_names(&id)?))
    })
    .await
}

pub async fn read_file(state: Arc<AppState>, id: String, query: &str) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    let path = match parsed(|issues| path_query(query, issues)) {
        Ok(path) => path,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        Ok(to_value(&state.workspaces.read_file(&id, &path)?))
    })
    .await
}

/// The text a save sends: `{ text: z.string() }`.
fn text_body(body: Option<&Value>) -> Result<String, ZodError> {
    let mut issues = Issues::default();
    let text = object(body, &[], &mut issues)
        .and_then(|map| string(map.get("text"), &[json!("text")], &[], &mut issues));
    issues.into_result(text)
}

/// The one `If-Match` value of a request (`singleHeader`): a header sent twice is as good as none.
pub fn if_match(headers: &HeaderMap) -> Option<String> {
    headers
        .get("if-match")
        .filter(|_| headers.get_all("if-match").iter().count() == 1)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string)
}

/// `If-Match` holds the version the editor read; a file that changed since is not replaced.
pub async fn write_file(
    state: Arc<AppState>,
    id: String,
    query: String,
    headers: HeaderMap,
    body: Option<Value>,
) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    let path = match parsed(|issues| path_query(&query, issues)) {
        Ok(path) => path,
        Err(answer) => return *answer,
    };
    let text = match text_body(body.as_ref()) {
        Ok(text) => text,
        Err(error) => return zod_answer(&error),
    };
    let Some(version) = if_match(&headers) else {
        return workspace_error(&WorkspaceError::BadRequest("If-Match is missing".into()));
    };
    answer(StatusCode::OK, move || {
        Ok(to_value(
            &state.workspaces.write_file(&id, &path, &text, &version)?,
        ))
    })
    .await
}

pub async fn graph(state: Arc<AppState>, id: String, query: &str) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    let fresh = match parsed(|issues| fresh_query(query, issues)) {
        Ok(fresh) => fresh,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        Ok(graph_json(&state.workspaces.graph(&id, fresh)?))
    })
    .await
}

/// What one commit of the graph changed.
pub async fn commit_patch(state: Arc<AppState>, id: String, hash: String) -> Answer {
    let id = match param(&id) {
        Ok(id) => id,
        Err(answer) => return *answer,
    };
    answer(StatusCode::OK, move || {
        Ok(to_value(&state.workspaces.commit_patch(&id, &hash)?))
    })
    .await
}

/// A graph as Node sends it, in its key order (`GitGraph` only reads JSON).
fn graph_json(graph: &GitGraph) -> Value {
    let push = match graph.push {
        None => Value::Null,
        Some(PushStatus::None) => json!({ "remote": "none" }),
        Some(PushStatus::New { unpushed }) => json!({ "remote": "new", "unpushed": unpushed }),
        Some(PushStatus::Tracked { unpushed, unpulled }) => {
            json!({ "remote": "tracked", "unpushed": unpushed, "unpulled": unpulled })
        }
        // A kind of a later daemon is never made here.
        Some(PushStatus::Unknown) => Value::Null,
    };
    let commits: Vec<Value> = graph.commits.iter().map(commit_json).collect();
    json!({
        "branch": graph.branch,
        "head": graph.head,
        "base": graph.base,
        "ahead": graph.ahead,
        "behind": graph.behind,
        "push": push,
        "commits": commits,
        "truncated": graph.truncated,
    })
}

fn commit_json(commit: &GraphCommit) -> Value {
    json!({
        "hash": commit.hash,
        "parents": commit.parents,
        "author": commit.author,
        "date": commit.date,
        "subject": commit.subject,
        "refs": commit.refs,
        "onBranch": commit.on_branch,
    })
}
