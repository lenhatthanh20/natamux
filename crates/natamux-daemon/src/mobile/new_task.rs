//! Start a task from the phone (T-0492): the data the New task form needs, and the start itself.
//! The start shares the body checks and the work of the desktop `POST /workspaces`.

use std::collections::HashMap;
use std::sync::Arc;

use hyper::body::Incoming;
use hyper::{HeaderMap, StatusCode};
use natamux_agents::custom::{custom_agents, known_agents};
use natamux_proto::agents::custom::CustomAgent;
use natamux_proto::agents::model::takes_model;
use natamux_proto::agents::start::{LAUNCHABLE_AGENTS, agent_label};
use natamux_proto::tasks::task::Task;
use serde_json::{Value, json};

use super::audit::{self, Event};
use crate::http::body::read_body;
use crate::http::errors::{
    Answer, error_answer, internal_error, json_answer, workspace_error, zod_answer,
};
use crate::http::routes::tasks::new_task_body_limit;
use crate::http::routes::workspaces::{new_workspace_body, start_new};
use crate::http::server::AppState;

const DEFAULT_AGENT: &str = "claude-code";
const UNTRUSTED: &str = "Approve this project on the Mac first.";

/// The labels of these tasks, most used first; a tie goes by name.
fn labels_by_use<'a>(lists: impl IntoIterator<Item = &'a [String]>) -> Vec<String> {
    let mut count: HashMap<&str, usize> = HashMap::new();
    for list in lists {
        for name in list {
            *count.entry(name.as_str()).or_default() += 1;
        }
    }
    let mut names: Vec<(&str, usize)> = count.into_iter().collect();
    names.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    names
        .into_iter()
        .map(|(name, _)| name.to_string())
        .collect()
}

/// The agents the daemon can start, as the desktop picker names them. `base` gives the model
/// hint; `model` says whether the agent takes `--model`, as the desktop `takes_model`.
fn agent_entries(ids: &[String], custom: &[CustomAgent]) -> Vec<Value> {
    ids.iter()
        .map(|id| {
            let built_in = LAUNCHABLE_AGENTS.contains(&id.as_str());
            let base = match custom.iter().find(|agent| agent.id == *id) {
                Some(agent) if !built_in => agent.base.as_str(),
                _ => id.as_str(),
            };
            let model = LAUNCHABLE_AGENTS.contains(&base) && takes_model(base);
            json!({ "id": id, "name": agent_label(id), "base": base, "model": model })
        })
        .collect()
}

fn form_body(state: &AppState) -> Result<Value, String> {
    let repos: Vec<Value> = state
        .repos
        .list()
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|repo| {
            let trusted = state.repos.is_trusted(Some(&repo.id));
            json!({ "id": repo.id, "name": repo.name, "trusted": trusted })
        })
        .collect();
    let lists = state
        .tasks
        .scan(|task| Some(task.labels.clone()))
        .map_err(|error| error.to_string())?;
    Ok(json!({
        "repos": repos,
        "agents": agent_entries(&known_agents(), &custom_agents()),
        "defaultAgent": DEFAULT_AGENT,
        "labels": labels_by_use(lists.iter().map(Vec::as_slice)),
    }))
}

/// `GET /new-task`: projects with their trust, agents with their names, labels by use.
pub(super) async fn form(state: Arc<AppState>) -> Answer {
    // A test that forced a security mode sees it on the blocking thread too.
    let forced = natamux_core::security::forced();
    let read = tokio::task::spawn_blocking(move || {
        let _mode = forced.map(natamux_core::security::force);
        form_body(&state)
    })
    .await;
    match read {
        Ok(Ok(body)) => json_answer(StatusCode::OK, &body),
        _ => internal_error(),
    }
}

/// One audit line per authenticated start. Never the title, notes, reference or file names.
fn audit_create(state: &AppState, device: &str, task: Option<&str>, result: &'static str) {
    let line = Event {
        name: "create",
        device: Some(device),
        task,
        len: None,
        result,
    };
    audit::write(&state.data_dir, &line);
}

/// `POST /workspaces` with the desktop body limit, as attachments come inside the JSON. A body
/// that could not be read still leaves its one line.
pub(super) async fn post(
    state: Arc<AppState>,
    device: String,
    headers: &HeaderMap,
    body: Incoming,
) -> Answer {
    match read_body(headers, body, new_task_body_limit()).await {
        Ok(body) => create(state, device, body).await,
        Err(error) => {
            audit_create(&state, &device, None, "refused");
            error.answer()
        }
    }
}

fn result_of(answer: &Answer) -> &'static str {
    if answer.status().is_server_error() {
        "error"
    } else {
        "refused"
    }
}

/// `POST /workspaces`: the desktop start, but an untrusted project is refused. The phone never
/// shows the trust dialog: approving a project's commands is a review on the Mac.
async fn create(state: Arc<AppState>, device: String, body: Option<Value>) -> Answer {
    let (fields, uploads) = match new_workspace_body(body.as_ref()) {
        Ok(parsed) => parsed,
        Err(error) => {
            audit_create(&state, &device, None, "refused");
            return zod_answer(&error);
        }
    };
    let forced = natamux_core::security::forced();
    let made = tokio::task::spawn_blocking(move || -> Result<Task, Box<Answer>> {
        let _mode = forced.map(natamux_core::security::force);
        let log = |task: Option<&str>, result| audit_create(&state, &device, task, result);
        let repo = fields.repo.clone();
        // An unknown project is left to `start_new`, which answers 404.
        if state.repos.get(repo.as_deref()).is_ok() && !state.repos.is_trusted(repo.as_deref()) {
            log(None, "refused");
            let answer = error_answer(StatusCode::CONFLICT, "untrusted", UNTRUSTED);
            return Err(Box::new(answer));
        }
        match start_new(&state, fields, uploads) {
            Ok(task) => {
                log(Some(&task.id), "ok");
                Ok(task)
            }
            Err(error) => {
                let answer = workspace_error(&error);
                log(None, result_of(&answer));
                Err(Box::new(answer))
            }
        }
    })
    .await;
    match made {
        Ok(Ok(task)) => {
            let task = serde_json::to_value(&task).unwrap_or(Value::Null);
            json_answer(StatusCode::ACCEPTED, &json!({ "task": task }))
        }
        Ok(Err(answer)) => *answer,
        Err(_) => internal_error(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn labels_go_most_used_first_then_by_name() {
        let tasks = [
            list(&["ui", "bug"]),
            list(&["bug"]),
            list(&["docs", "ui", "bug"]),
        ];
        let got = labels_by_use(tasks.iter().map(Vec::as_slice));
        assert_eq!(got, ["bug", "ui", "docs"]);
        assert!(labels_by_use(std::iter::empty::<&[String]>()).is_empty());
    }

    #[test]
    fn agents_carry_the_desktop_names_and_the_model_rule() {
        let custom = [CustomAgent {
            id: "review-bot".into(),
            base: "codex".into(),
            command: "codex --fast".into(),
        }];
        let ids = list(&["claude-code", "amp", "review-bot"]);
        let got = agent_entries(&ids, &custom);
        let claude = json!({
            "id": "claude-code", "name": "Claude Code", "base": "claude-code", "model": true,
        });
        let amp = json!({ "id": "amp", "name": "Amp", "base": "amp", "model": false });
        let own = json!({
            "id": "review-bot", "name": "review-bot", "base": "codex", "model": true,
        });
        assert_eq!(got, [claude, amp, own]);
    }
}
