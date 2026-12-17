//! The HTTP server (`server.ts`): `/api` stripped, the token checked, then the route. Routes not
//! ported yet answer 404 in Fastify's shape.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use serde_json::Value;
use tokio::net::TcpListener;

use super::agent_rules::{Caller, caller, refusal};
use super::body::{DEFAULT_BODY_LIMIT, read_body};
use super::edge_rules;
use super::errors::{Answer, json_answer, not_found, unauthorized};
use super::health::health_body;
use super::routes::stages::Mark;
use super::routes::{
    agent_views, agents, github, launch_check, mobile, projects, review_comments, security, stages,
    support, tasks, terminals, workspace_files, workspace_rights, workspace_search,
    workspace_symbols, workspaces,
};
use super::{event_socket, terminal_socket};
use crate::agents::hook_service::HookService;
use crate::agents::idle_pause::IdlePause;
use crate::agents::runner::AgentRunner;
use crate::agents::usage_service::UsageService;
use crate::github::issue_importer::IssueImporter;
use crate::github::issue_linker::IssueLinker;
use crate::github::pull_request_watcher::PullRequestWatcher;
use crate::projects::repos::Repos;
use crate::security::store::SecurityStore;
use crate::shared::accept::after_accept_error;
use crate::shared::event_bus::EventBus;
use crate::shared::jobs::Jobs;
use crate::shared::scheduler::Scheduler;
use crate::stages::runner::StageRunner;
use crate::tasks::service::TaskService;
use crate::tasks::templates::TemplateService;
use crate::terminals::open_shells::OpenShells;
use crate::terminals::service::TerminalService;
use crate::workspaces::service::WorkspaceService;

/// A text of 1 MB sent as JSON: escapes can make it a few times longer.
const WORKSPACE_FILE_BODY_LIMIT: usize = 4 * 1024 * 1024;

pub struct AppState {
    pub stages: StageRunner,
    pub agents: Arc<AgentRunner>,
    pub hooks: Arc<HookService>,
    pub usage: Arc<UsageService>,
    pub token: String,
    /// S-21: requests with a body limit above the default, read at most 2 at once.
    pub big_bodies: Arc<tokio::sync::Semaphore>,
    pub data_dir: PathBuf,
    /// The home folder of the daemon's environment: where the skills of the agents are read.
    pub home: PathBuf,
    pub terminals: TerminalService,
    pub open_shells: Arc<OpenShells>,
    /// A socket that sent nothing for this long is dropped (`SILENT_CLOSE`; shorter in tests).
    pub silent_close: std::time::Duration,
    /// Host names a request may name (`NATAMUX_ALLOWED_HOSTS`).
    pub allowed_hosts: Vec<String>,
    pub tasks: TaskService,
    pub templates: TemplateService,
    pub repos: Arc<Repos>,
    pub jobs: Arc<Jobs>,
    pub bus: Arc<EventBus>,
    pub scheduler: Arc<Scheduler>,
    pub workspaces: Arc<WorkspaceService>,
    pub pull_requests: Arc<PullRequestWatcher>,
    pub issues: Arc<IssueImporter>,
    pub issue_linker: Arc<IssueLinker>,
    pub idle_pause: Arc<IdlePause>,
    pub security: Arc<SecurityStore>,
    pub mobile: Arc<crate::mobile::listener::MobileState>,
}

/// Serves for ever; a failed accept is logged and waited out. Each connection runs on its own task.
pub async fn serve(listener: TcpListener, state: Arc<AppState>) -> std::io::Result<()> {
    loop {
        let (stream, _) = match listener.accept().await {
            Ok(accepted) => accepted,
            Err(error) => {
                tokio::time::sleep(after_accept_error(&error)).await;
                continue;
            }
        };
        // Terminal output and events are small frames: Nagle's algorithm would hold each one
        // until the frame before it is acked.
        let _ = stream.set_nodelay(true);
        let state = Arc::clone(&state);
        tokio::spawn(async move {
            let service = service_fn(move |request| {
                let state = Arc::clone(&state);
                async move { Ok::<_, Infallible>(handle(request, state).await) }
            });
            let _ = http1::Builder::new()
                .serve_connection(TokioIo::new(stream), service)
                .with_upgrades()
                .await;
        });
    }
}

pub async fn bind(host: &str, port: u16) -> std::io::Result<TcpListener> {
    let address: SocketAddr = format!("{host}:{port}")
        .parse()
        .map_err(std::io::Error::other)?;
    TcpListener::bind(address).await
}

/// Clients may call the API under /api, as the old dashboard did through nginx.
pub fn strip_api_prefix(url: &str) -> String {
    if url == "/api" || url.starts_with("/api?") {
        return format!("/{}", &url[4..]);
    }
    match url.strip_prefix("/api/") {
        Some(rest) => format!("/{rest}"),
        None => url.to_string(),
    }
}

/// A path segment as the router reads it: percent-decoded.
fn segment(raw: &str) -> String {
    // decodeURIComponent: a `+` stays a `+` in a path.
    natamux_proto::terminals::query::decode(&raw.replace('+', "%2B"))
}

/// A query value as Fastify's parser gives it: text, or a list when the key comes more than once.
pub fn query_value(query: &str, key: &str) -> Option<Value> {
    let values: Vec<Value> = query
        .split('&')
        .filter_map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (decode(name) == key).then(|| Value::String(decode(value)))
        })
        .collect();
    match values.len() {
        0 => None,
        1 => values.into_iter().next(),
        _ => Some(Value::Array(values)),
    }
}

fn decode(text: &str) -> String {
    natamux_proto::terminals::query::decode(text)
}

pub async fn handle(request: Request<Incoming>, state: Arc<AppState>) -> Answer {
    let raw = request
        .uri()
        .path_and_query()
        .map_or("/", |path| path.as_str());
    // Before auth: a rebinding page must not reach the API.
    if let Some(refused) = edge_rules::check_host(request.headers(), &state.allowed_hosts) {
        return refused;
    }
    let url = strip_api_prefix(raw);
    let (path, query) = url.split_once('?').unwrap_or((url.as_str(), ""));
    let segments: Vec<String> = path.split('/').skip(1).map(segment).collect();
    let parts: Vec<&str> = segments.iter().map(String::as_str).collect();
    let method = request.method().clone();
    let Some(who) = caller(&request, &state, &method, &parts, query) else {
        return unauthorized();
    };
    if let Caller::Agent(own) = &who {
        if let Some(refused) = refusal(&state, &method, &parts, own).await {
            return refused;
        }
        if let Some(scoped) = agent_views::scoped_read(&method, &parts, query, &state, own).await {
            return scoped;
        }
    }
    if let Some(answer) = workspace_rights::route(&method, &parts, Arc::clone(&state), &who).await {
        return answer;
    }
    let by_agent = who.is_agent();
    let route = (
        method.clone(),
        parts
            .iter()
            .map(|part| part.to_string())
            .collect::<Vec<_>>(),
    );
    if let Some(answer) = stage_route(&method, &parts, Arc::clone(&state)).await {
        return answer;
    }
    if let Some(answer) = workspace_route(&method, &parts, query, Arc::clone(&state)).await {
        return answer;
    }
    match (&method, parts.as_slice()) {
        (&Method::GET, ["health"]) => {
            json_answer(StatusCode::OK, &health_body(query, &state.token))
        }
        (&Method::GET, ["events"]) => event_socket::upgrade(request, state, &who),
        (&Method::GET, ["tasks", id, "terminal"]) => {
            let id = id.to_string();
            terminal_socket::upgrade(request, state, id, query.to_string())
        }
        (&Method::GET, ["tasks", id, "ended-shells"]) => terminals::ended_shells(&state, id),
        (&Method::GET, ["repos", id, "trust"]) => {
            projects::get_trust(state, id.to_string(), query.to_string(), by_agent).await
        }
        (&Method::GET, ["tasks", id, "terminals"]) => {
            terminals::list_terminals(state, id.to_string()).await
        }
        (&Method::DELETE, ["tasks", id, "terminals", terminal]) => {
            terminals::close_terminal(&state, id, terminal)
        }
        (&Method::POST, ["tasks", id, "terminal", "ticket"]) => terminals::ticket(&state, id, &who),
        (&Method::GET, ["jobs"]) => tasks::list_jobs(&state),
        (&Method::GET, ["activity"]) => agents::activity(&state),
        (&Method::GET, ["usage"]) => agents::usage(&state),
        (&Method::GET, ["limits"]) => agents::limits(&state),
        (&Method::GET, ["custom-agents"]) => agents::custom_agents(),
        (&Method::GET, ["security"]) => security::get_security(state).await,
        (&Method::GET, ["mobile"]) => mobile::get_status(&state),
        (&Method::GET, ["mobile", "devices"]) => mobile::list_devices(&state),
        (&Method::DELETE, ["mobile", "devices", id]) => mobile::revoke_device(&state, id),
        (&Method::GET, ["support-bundle"]) => support::get_support_bundle(state, by_agent).await,
        (&Method::POST, ["hooks", agent]) => {
            agents::post_hook(request, state, who, agent.to_string(), query.to_string()).await
        }
        (&Method::GET, ["tasks"]) => tasks::list_tasks(state, query_value(query, "state")).await,
        (&Method::GET, ["templates"]) => tasks::list_templates(state).await,
        (&Method::GET, ["tasks", id]) => tasks::get_task(state, id.to_string()).await,
        (&Method::DELETE, ["tasks", id]) => tasks::delete_task(state, id.to_string(), query).await,
        (&Method::GET, ["tasks", id, "events"]) => tasks::list_events(state, id.to_string()).await,
        (&Method::GET, ["tasks", id, "attachments"]) => {
            tasks::list_task_attachments(state, id.to_string()).await
        }
        (&Method::GET, ["tasks", id, "attachments", name]) => {
            tasks::get_attachment(state, id.to_string(), name.to_string()).await
        }
        (&Method::GET, ["tasks", id, "review-comments"]) => {
            let (id, query) = (id.to_string(), query.to_string());
            review_comments::list(state, id, query, by_agent).await
        }
        (&Method::DELETE, ["tasks", id, "review-comments", cid]) => {
            review_comments::delete(state, id.to_string(), cid.to_string(), by_agent).await
        }
        (&Method::POST, ["tasks", id, "review-comments", "send"]) => {
            review_comments::send(state, id.to_string(), by_agent).await
        }
        (&Method::POST, ["tasks"])
        | (&Method::POST, ["tasks", _, "review-comments"])
        | (&Method::PATCH, ["tasks", _, "review-comments", _])
        | (&Method::POST, ["templates"])
        | (&Method::POST, ["templates", _, "tasks"])
        | (&Method::PATCH, ["tasks", _])
        | (&Method::POST, ["tasks", _, "events"])
        | (&Method::PUT, ["tasks", _, "issue"])
        | (&Method::POST, ["tasks", _, "stage"])
        | (&Method::PUT, ["tasks", _, "workflow" | "ci" | "skip"])
        | (&Method::PUT, ["tasks", _, "files", _])
        | (&Method::POST, ["tasks", _, "agent"])
        | (&Method::POST, ["tasks", _, "agent", "message"])
        | (&Method::POST, ["limits", _])
        | (&Method::PUT, ["custom-agents"])
        | (&Method::PUT, ["security"])
        | (&Method::PUT, ["mobile"])
        | (&Method::POST, ["mobile", "pairing"])
        | (&Method::POST, ["tasks", _, "workspace" | "commit" | "rollback" | "fan-out"])
        | (&Method::POST, ["tasks", _, "search" | "replace"])
        | (&Method::POST, ["workspaces"])
        | (&Method::POST, ["repos"])
        | (&Method::PUT, ["repos", "order"])
        | (&Method::PATCH, ["repos", _])
        | (&Method::PUT, ["repos", _, "settings"])
        | (&Method::POST, ["repos", _, "trust"])
        | (&Method::POST, ["tasks", _, "launch-check"])
        | (&Method::POST, ["tasks", _, "stages", _, "ci-approve"])
        | (&Method::POST, ["github", "issues", "import"])
        | (&Method::PUT, ["tasks", _, "file"]) => {
            with_body(request, state, route, query.to_string(), who).await
        }
        _ => not_found(method.as_str(), &url),
    }
}

/// The stage routes that read no body (part 3).
async fn stage_route(method: &Method, parts: &[&str], state: Arc<AppState>) -> Option<Answer> {
    Some(match (method, parts) {
        (&Method::GET, ["tasks", id, "files"]) => stages::list_files(state, id.to_string()).await,
        (&Method::GET, ["tasks", id, "files", name]) => {
            stages::read_file(state, id.to_string(), name.to_string()).await
        }
        (&Method::GET, ["tasks", id, "files", name, "raw"]) => {
            stages::read_file_raw(state, id.to_string(), name.to_string()).await
        }
        (&Method::POST, ["tasks", id, "agent", "reopen"]) => {
            agents::reopen_agent(state, id.to_string()).await
        }
        _ => return None,
    })
}

/// The workspace, git and GitHub routes that read no body (part 5).
async fn workspace_route(
    method: &Method,
    parts: &[&str],
    query: &str,
    state: Arc<AppState>,
) -> Option<Answer> {
    Some(match (method, parts) {
        (&Method::GET, ["diffstats"]) => workspaces::diff_stats(state).await,
        (&Method::GET, ["workspaces", "preparing"]) => workspaces::preparing(&state),
        (&Method::DELETE, ["tasks", id, "workspace"]) => {
            workspaces::remove(state, id.to_string(), query).await
        }
        (&Method::GET, ["tasks", id, "changes"]) => {
            workspace_files::changes(state, id.to_string(), query).await
        }
        (&Method::GET, ["tasks", id, "changes", "file"]) => {
            workspace_files::changed_file(state, id.to_string(), query).await
        }
        (&Method::GET, ["tasks", id, "changes", "image"]) => {
            workspace_files::changed_image(state, id.to_string(), query).await
        }
        (&Method::GET, ["tasks", id, "blame"]) => {
            workspace_files::blame(state, id.to_string(), query).await
        }
        (&Method::GET, ["tasks", id, "tree"]) => {
            workspace_files::tree(state, id.to_string(), query).await
        }
        (&Method::GET, ["tasks", id, "tree", "files"]) => {
            workspace_files::file_names(state, id.to_string()).await
        }
        (&Method::GET, ["tasks", id, "file"]) => {
            workspace_files::read_file(state, id.to_string(), query).await
        }
        (&Method::GET, ["tasks", id, "symbols"]) => {
            workspace_symbols::search(state, id.to_string(), query).await
        }
        (&Method::GET, ["tasks", id, "symbols", "definitions"]) => {
            workspace_symbols::definitions(state, id.to_string(), query).await
        }
        (&Method::GET, ["tasks", id, "symbols", "usages"]) => {
            workspace_symbols::usages(state, id.to_string(), query).await
        }
        (&Method::GET, ["tasks", id, "symbols", "state"]) => {
            workspace_symbols::state(state, id.to_string()).await
        }
        (&Method::PUT, ["symbols", what @ ("types" | "enabled")]) => {
            workspace_symbols::put(state, what, query).await
        }
        (&Method::GET, ["tasks", id, "graph"]) => {
            workspace_files::graph(state, id.to_string(), query).await
        }
        (&Method::POST, ["tasks", id, "rollback", "undo"]) => {
            workspaces::undo_rollback(state, id.to_string()).await
        }
        (&Method::POST, ["tasks", id, "commit-message"]) => {
            workspaces::commit_message(state, id.to_string()).await
        }
        (&Method::POST, ["tasks", id, "pull-request", "refresh"]) => {
            workspaces::refresh_pull_request(state, id.to_string()).await
        }
        (&Method::GET, ["repos"]) => projects::list_repos(state).await,
        (&Method::DELETE, ["repos", id]) => projects::remove_repo(state, id.to_string()).await,
        (&Method::GET, ["repos", id, "settings"]) => {
            projects::get_settings(state, id.to_string()).await
        }
        (&Method::GET, ["repos", id, "skills"]) => {
            projects::list_skills(state, id.to_string()).await
        }
        (&Method::GET, ["git", "branches"]) => projects::branches(state, query).await,
        (&Method::GET, ["git", "remote-branches"]) => projects::remote_branches(state, query).await,
        (&Method::GET, ["github", "issues"]) => github::list_issues(state, query).await,
        _ => return None,
    })
}

/// The routes that read a JSON body.
async fn with_body(
    request: Request<Incoming>,
    state: Arc<AppState>,
    route: (Method, Vec<String>),
    query: String,
    who: Caller,
) -> Answer {
    let by_agent = who.is_agent();
    let (method, parts) = route;
    let parts: Vec<&str> = parts.iter().map(String::as_str).collect();
    let limit = match (&method, parts.as_slice()) {
        (&Method::POST, ["tasks"] | ["workspaces"]) => tasks::new_task_body_limit(),
        (&Method::PUT, ["tasks", _, "file"]) => WORKSPACE_FILE_BODY_LIMIT,
        _ => DEFAULT_BODY_LIMIT,
    };
    // Held to the end of the request: its body stays in memory until then.
    let _big = if limit > DEFAULT_BODY_LIMIT {
        Arc::clone(&state.big_bodies).acquire_owned().await.ok()
    } else {
        None
    };
    let (head, body) = request.into_parts();
    let body = match read_body(&head.headers, body, limit).await {
        Ok(body) => body,
        Err(error) => return error.answer(),
    };
    match (&method, parts.as_slice()) {
        (&Method::POST, ["tasks"]) => tasks::create_task(state, body, &who).await,
        (&Method::POST, ["templates"]) => tasks::save_template(state, body).await,
        (&Method::POST, ["templates", id, "tasks"]) => {
            tasks::task_from_template(state, id.to_string(), body).await
        }
        (&Method::PATCH, ["tasks", id]) => {
            tasks::update_task(state, id.to_string(), body, &who).await
        }
        (&Method::POST, ["tasks", id, "events"]) => {
            tasks::post_event(state, id.to_string(), body, by_agent).await
        }
        (&Method::PUT, ["tasks", id, "issue"]) => {
            tasks::link_issue(state, id.to_string(), body).await
        }
        (&Method::POST, ["tasks", id, "stage"]) => {
            let ticket = stages::ticket_of(&head.headers);
            stages::act(state, id.to_string(), body, &who, ticket).await
        }
        (&Method::PUT, ["tasks", id, mark @ ("workflow" | "ci" | "skip")]) => {
            let mark = match *mark {
                "workflow" => Mark::Workflow,
                "ci" => Mark::Ci,
                _ => Mark::Skip,
            };
            stages::set_mark(state, id.to_string(), body, by_agent, mark).await
        }
        (&Method::PUT, ["tasks", id, "files", name]) => {
            stages::write_file(state, id.to_string(), name.to_string(), body).await
        }
        (&Method::POST, ["tasks", id, "stages", stage, "ci-approve"]) => {
            stages::ci_approve(state, id.to_string(), stage.to_string(), body, by_agent).await
        }
        (&Method::POST, ["tasks", id, "agent"]) => {
            agents::start_agent(state, id.to_string(), body).await
        }
        (&Method::POST, ["tasks", id, "agent", "message"]) => {
            agents::message(state, id.to_string(), body).await
        }
        (&Method::POST, ["tasks", id, "launch-check"]) => {
            launch_check::launch_check(state, id.to_string(), body).await
        }
        (&Method::POST, ["limits", agent]) => agents::post_limits(&state, agent, body),
        (&Method::PUT, ["custom-agents"]) => agents::put_custom_agents(state, body).await,
        (&Method::PUT, ["security"]) => security::put_security(state, body, by_agent).await,
        (&Method::PUT, ["mobile"]) => mobile::put_settings(state, body).await,
        (&Method::POST, ["mobile", "pairing"]) => mobile::new_pairing(&state),
        (&Method::POST, ["tasks", id, "review-comments"]) => {
            review_comments::add(state, id.to_string(), body, by_agent).await
        }
        (&Method::PATCH, ["tasks", id, "review-comments", cid]) => {
            let (id, cid) = (id.to_string(), cid.to_string());
            review_comments::update(state, id, cid, body, by_agent).await
        }
        (_, ["repos", ..]) => {
            let request = (query, head.headers, body);
            projects::repo_body_route(&method, &parts, state, request, by_agent).await
        }
        _ => workspace_body_route(&method, &parts, state, query, head.headers, body).await,
    }
}

/// The workspace and GitHub routes that read a JSON body.
async fn workspace_body_route(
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
        (&Method::POST, ["github", "issues", "import"]) => github::import_issues(state, body).await,
        _ => not_found(method.as_str(), &parts.join("/")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_the_api_prefix_as_the_node_daemon() {
        assert_eq!(strip_api_prefix("/api/tasks"), "/tasks");
        assert_eq!(strip_api_prefix("/api"), "/");
        assert_eq!(strip_api_prefix("/api?x=1"), "/?x=1");
        assert_eq!(strip_api_prefix("/apix"), "/apix");
        assert_eq!(strip_api_prefix("/health"), "/health");
    }
}
