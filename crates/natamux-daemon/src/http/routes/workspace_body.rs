//! The workspace and GitHub routes that read a JSON body.

use std::sync::Arc;

use hyper::Method;
use serde_json::Value;

use super::{github, workspace_files, workspace_search, workspaces};
use crate::http::errors::{Answer, not_found};
use crate::http::server::AppState;

/// The workspace and GitHub routes that read a JSON body.
pub async fn workspace_body_route(
    method: &Method,
    parts: &[&str],
    state: Arc<AppState>,
    query: String,
    headers: hyper::HeaderMap,
    body: Option<Value>,
) -> Answer {
    match (method, parts) {
        (&Method::POST, ["tasks", id, "workspace"]) => {
            workspaces::create(state, id.to_string(), body).await
        }
        (&Method::POST, ["tasks", id, "commit"]) => {
            workspaces::commit(state, id.to_string(), body).await
        }
        (&Method::POST, ["tasks", id, "rollback"]) => {
            workspaces::rollback(state, id.to_string(), body).await
        }
        (&Method::POST, ["tasks", id, "fan-out"]) => {
            workspaces::fan_out_tries(state, id.to_string(), body).await
        }
        (&Method::POST, ["workspaces"]) => workspaces::start_workspace(state, body).await,
        (&Method::POST, ["tasks", id, "search"]) => {
            workspace_search::search(state, id.to_string(), body).await
        }
        (&Method::POST, ["tasks", id, "replace"]) => {
            workspace_search::replace(state, id.to_string(), body).await
        }
        (&Method::PUT, ["tasks", id, "file"]) => {
            workspace_files::write_file(state, id.to_string(), query, headers, body).await
        }
        (&Method::PUT, ["tasks", id, "viewed-files"]) => {
            workspace_files::mark_viewed(state, id.to_string(), body).await
        }
        (&Method::POST, ["github", "issues", "import"]) => github::import_issues(state, body).await,
        _ => not_found(method.as_str(), &parts.join("/")),
    }
}
