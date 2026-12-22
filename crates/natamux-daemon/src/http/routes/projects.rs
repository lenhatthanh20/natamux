//! The project routes (`routes/projects.ts`): the list, add, remove, name and order of projects,
//! their settings and skills, and the branches of a repository, which a new workspace can start
//! from.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use http_body_util::Full;
use hyper::body::Bytes;
use hyper::{HeaderMap, Method, StatusCode};
use natamux_core::formats::REPO_ID;
use natamux_core::zod::Issues;
use natamux_core::zod::string;
use natamux_git::branches::branch_list_json;
use serde_json::{Value, json};

use crate::http::errors::{
    Answer, forbidden, internal_error, json_answer, not_found, repo_error_answer, zod_answer,
};
use crate::http::routes::workspace_files::if_match;
use crate::http::routes::workspaces::answer;
use crate::http::server::{AppState, query_value};
use crate::projects::errors::RepoError;
use crate::projects::repos::DEFAULT_REPO;
use crate::shared::event_bus::DaemonMessage;

/// `repoQuerySchema`: the project, by id; none is the default one.
pub fn repo_query(query: &str) -> Result<Option<String>, natamux_core::zod::ZodError> {
    let mut issues = Issues::default();
    let repo = match query_value(query, "repo") {
        None => Some(None),
        Some(value) => string(Some(&value), &[json!("repo")], &REPO_ID, &mut issues).map(Some),
    };
    issues.into_result(repo)
}

pub async fn branches(state: Arc<AppState>, query: &str) -> Answer {
    let repo = match repo_query(query) {
        Ok(repo) => repo,
        Err(error) => return zod_answer(&error),
    };
    answer(StatusCode::OK, move || {
        Ok(branch_list_json(
            &state.workspaces.branches(repo.as_deref())?,
        ))
    })
    .await
}

/// The branches of origin, also the ones never fetched, for the remote part of **Branch from**.
pub async fn remote_branches(state: Arc<AppState>, query: &str) -> Answer {
    let repo = match repo_query(query) {
        Ok(repo) => repo,
        Err(error) => return zod_answer(&error),
    };
    answer(StatusCode::OK, move || {
        let branches = state.workspaces.remote_branches(repo.as_deref())?;
        Ok(json!({ "branches": branches }))
    })
    .await
}

/// `repoParamsSchema`: the id of a project in the address.
fn repo_param(id: &str) -> Result<String, RepoError> {
    let mut issues = Issues::default();
    let id = string(
        Some(&Value::String(id.to_string())),
        &[json!("id")],
        &REPO_ID,
        &mut issues,
    );
    Ok(issues.into_result(id)?)
}

/// Runs project work on a blocking thread (it reads and writes files, and runs git). `None` is
/// an answer with no body.
async fn run(
    status: StatusCode,
    work: impl FnOnce() -> Result<Option<Value>, RepoError> + Send + 'static,
) -> Answer {
    // A test that forced a security mode sees it on the blocking thread too.
    let forced = natamux_core::security::forced();
    let work = move || {
        let _mode = forced.map(natamux_core::security::force);
        work()
    };
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(Some(body))) => json_answer(status, &body),
        Ok(Ok(None)) => {
            let mut empty = Answer::new(Full::new(Bytes::new()));
            *empty.status_mut() = status;
            empty
        }
        Ok(Err(error)) => repo_error_answer(&error),
        Err(_) => internal_error(),
    }
}

pub async fn list_repos(state: Arc<AppState>) -> Answer {
    run(StatusCode::OK, move || {
        let repos: Vec<Value> = state
            .repos
            .list()?
            .into_iter()
            .map(|repo| {
                let mut entry = json!(repo);
                entry["trusted"] = json!(state.repos.is_trusted(Some(&repo.id)));
                entry
            })
            .collect();
        let mut body = json!({ "repos": repos });
        // `JSON.stringify` leaves out `undefined`.
        if let Some(dir) = state.repos.worktrees_dir() {
            body["worktreesDir"] = json!(dir.display().to_string());
        }
        let failures = state.pull_requests.github_failures();
        if !failures.is_empty() {
            body["githubFailures"] = json!(failures);
        }
        Ok(Some(body))
    })
    .await
}

pub async fn add_repo(state: Arc<AppState>, body: Option<Value>) -> Answer {
    let answer = run(StatusCode::CREATED, {
        let state = Arc::clone(&state);
        move || {
            let repo = state.repos.add(&body.unwrap_or(Value::Null))?;
            // The answer does not wait for the build.
            state.workspaces.index_repo_main(&repo);
            Ok(Some(json!({ "repo": repo })))
        }
    })
    .await;
    if answer.status() == StatusCode::CREATED {
        state.bus.publish(DaemonMessage::ReposChanged);
    }
    answer
}

pub async fn remove_repo(state: Arc<AppState>, id: String) -> Answer {
    let answer = run(StatusCode::NO_CONTENT, {
        let state = Arc::clone(&state);
        move || {
            let id = repo_param(&id)?;
            state.repos.remove(&id)?;
            state.workspaces.forget_repo_index(&id);
            Ok(None)
        }
    })
    .await;
    if answer.status() == StatusCode::NO_CONTENT {
        state.bus.publish(DaemonMessage::ReposChanged);
    }
    answer
}

/// `PUT /repos/order` with `{ ids }`: the projects in a new order. Agents may not call it.
pub async fn reorder_repos(state: Arc<AppState>, body: Option<Value>, by_agent: bool) -> Answer {
    if by_agent {
        return forbidden("reorder projects");
    }
    let answer = run(StatusCode::NO_CONTENT, {
        let state = Arc::clone(&state);
        move || {
            state.repos.reorder(&body.unwrap_or(Value::Null))?;
            Ok(None)
        }
    })
    .await;
    if answer.status() == StatusCode::NO_CONTENT {
        state.bus.publish(DaemonMessage::ReposChanged);
    }
    answer
}

/// `PATCH /repos/:id` with `{ name }`: a new name, same id and folder. Agents may not call it.
pub async fn rename_repo(
    state: Arc<AppState>,
    id: String,
    body: Option<Value>,
    by_agent: bool,
) -> Answer {
    if by_agent {
        return forbidden("rename projects");
    }
    let answer = run(StatusCode::OK, {
        let state = Arc::clone(&state);
        move || {
            let id = repo_param(&id)?;
            let repo = state.repos.rename(&id, &body.unwrap_or(Value::Null))?;
            Ok(Some(json!({ "repo": repo })))
        }
    })
    .await;
    if answer.status() == StatusCode::OK {
        state.bus.publish(DaemonMessage::ReposChanged);
    }
    answer
}

/// The `/repos` routes that read a JSON body. `request` is the query, the headers and the body.
pub async fn repo_body_route(
    method: &Method,
    parts: &[&str],
    state: Arc<AppState>,
    request: (String, HeaderMap, Option<Value>),
    by_agent: bool,
) -> Answer {
    let (query, headers, body) = request;
    match (method, parts) {
        (&Method::POST, ["repos"]) => add_repo(state, body).await,
        (&Method::PUT, ["repos", "order"]) => reorder_repos(state, body, by_agent).await,
        (&Method::PATCH, ["repos", id]) => rename_repo(state, id.to_string(), body, by_agent).await,
        (&Method::PUT, ["repos", id, "settings"]) => {
            put_settings(state, id.to_string(), headers, body, by_agent).await
        }
        (&Method::POST, ["repos", id, "trust"]) => {
            post_trust(state, id.to_string(), (body, query), by_agent).await
        }
        _ => not_found(method.as_str(), &format!("/{}", parts.join("/"))),
    }
}

pub async fn get_settings(state: Arc<AppState>, id: String) -> Answer {
    run(StatusCode::OK, move || {
        Ok(Some(state.repos.load(&repo_param(&id)?)?))
    })
    .await
}

/// `If-Match` holds the version the editor read; a file that changed since is not replaced.
pub async fn put_settings(
    state: Arc<AppState>,
    id: String,
    headers: HeaderMap,
    body: Option<Value>,
    by_agent: bool,
) -> Answer {
    if by_agent {
        return forbidden("change project settings");
    }
    let version = if_match(&headers);
    run(StatusCode::OK, move || {
        let id = repo_param(&id)?;
        let body = body.unwrap_or(Value::Null);
        let (settings, version) = state.repos.save(&id, &body, version.as_deref())?;
        // The user wrote these commands, so they need no second approval.
        if let Err(error) = state.repos.approve_saved(&id, &body) {
            eprintln!("The saved commands of {id} are not approved: {error}");
        }
        Ok(Some(json!({ "settings": settings, "version": version })))
    })
    .await
}

/// `?task=<id>`: the worktree of a task of project `id`, where its agent reads its config.
fn task_folder(state: &AppState, id: &str, query: &str) -> Result<Option<PathBuf>, RepoError> {
    let task = query_value(query, "task");
    let Some(task_id) = task.as_ref().and_then(Value::as_str) else {
        return Ok(None);
    };
    let task = state.tasks.get_task(task_id);
    let task = task.map_err(|_| RepoError::NotFound(format!("Task {task_id} not found")))?;
    if task.repo.as_deref().unwrap_or(DEFAULT_REPO) != id {
        return Err(RepoError::Input(format!("{task_id} is not a task of {id}")));
    }
    let workspace = task
        .workspace
        .ok_or_else(|| RepoError::Input(format!("{task_id} has no worktree yet")))?;
    Ok(Some(PathBuf::from(workspace)))
}

/// `GET /repos/:id/trust[?task=<id>]`: the commands of a project, for the user to review, read
/// in the task's worktree when one is named.
pub async fn get_trust(state: Arc<AppState>, id: String, query: String, by_agent: bool) -> Answer {
    if by_agent {
        return forbidden("review project commands");
    }
    run(StatusCode::OK, move || {
        let id = repo_param(&id)?;
        let folder = task_folder(&state, &id, &query)?;
        let view = state.repos.trust_view_in(&id, folder.as_deref())?;
        Ok(Some(json!(view)))
    })
    .await
}

/// `POST /repos/:id/trust[?task=<id>]` with `{hash}`: approves the commands the user saw, or
/// the digest of the task's worktree. 409 when they changed since.
pub async fn post_trust(
    state: Arc<AppState>,
    id: String,
    (body, query): (Option<Value>, String),
    by_agent: bool,
) -> Answer {
    if by_agent {
        return forbidden("approve project commands");
    }
    let hash = body
        .as_ref()
        .and_then(|body| body.get("hash"))
        .and_then(Value::as_str)
        .map(str::to_string);
    let Some(hash) = hash else {
        return repo_error_answer(&RepoError::Input(
            "Give the hash of the commands you approve".into(),
        ));
    };
    run(StatusCode::OK, move || {
        let id = repo_param(&id)?;
        let folder = task_folder(&state, &id, &query)?;
        let view = state.repos.approve_in(&id, folder.as_deref(), &hash)?;
        Ok(Some(json!(view)))
    })
    .await
}

/// The skills of every agent for a project, for the skill picker of the settings page.
pub async fn list_skills(state: Arc<AppState>, id: String) -> Answer {
    run(StatusCode::OK, move || {
        let path = state.repos.path_of(Some(&repo_param(&id)?))?;
        Ok(Some(
            natamux_agents::skill_list::list_skills(Path::new(&path), &state.home).to_json(),
        ))
    })
    .await
}
