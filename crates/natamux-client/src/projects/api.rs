//! The routes of `packages/daemon/src/http/routes/projects.ts` that the app calls.

use hyper::Method;
use natamux_proto::projects::repo::{
    AddRepo, AddedRepo, BranchList, LoadedSettings, RemoteBranchList, RenameRepo, ReorderRepos,
    Repo, RepoList, SavedSettings, SkillList,
};
use natamux_proto::projects::repo_trust::{ApproveRepo, RepoTrustView};
use natamux_proto::terminals::query::encode;

use crate::config::Config;
use crate::error::ClientError;
use crate::http::{call, call_with, send, send_with_headers};

pub async fn list_repos(config: &Config) -> Result<RepoList, ClientError> {
    call(config, Method::GET, "/repos").await
}

/// Adds a project. The daemon answers 201, or 400 / 409 with its reason.
pub async fn add_repo(config: &Config, input: &AddRepo) -> Result<Repo, ClientError> {
    let added: AddedRepo = call_with(config, Method::POST, "/repos", input).await?;
    Ok(added.repo)
}

/// Forgets a project. Its files and worktrees stay.
pub async fn remove_repo(config: &Config, repo_id: &str) -> Result<(), ClientError> {
    let path = format!("/repos/{}", encode(repo_id));
    send(config, Method::DELETE, &path, None).await.map(|_| ())
}

/// Gives a project a new name. Its id and folder stay. 400 for a bad name, 404 for no project.
pub async fn rename_repo(config: &Config, repo_id: &str, name: &str) -> Result<Repo, ClientError> {
    let path = format!("/repos/{}", encode(repo_id));
    let body = RenameRepo { name: name.into() };
    let renamed: AddedRepo = call_with(config, Method::PATCH, &path, &body).await?;
    Ok(renamed.repo)
}

/// Saves the order of the projects. 409 when the list changed since it was read.
pub async fn reorder_repos(config: &Config, ids: &[String]) -> Result<(), ClientError> {
    let body = serde_json::to_vec(&ReorderRepos { ids: ids.to_vec() })
        .map_err(|error| ClientError::BadAnswer(error.to_string()))?;
    send(config, Method::PUT, "/repos/order", Some(body))
        .await
        .map(|_| ())
}

/// The branches of a project. None: the daemon's default project.
pub async fn list_branches(config: &Config, repo: Option<&str>) -> Result<BranchList, ClientError> {
    let path = match repo {
        Some(repo) => format!("/git/branches?repo={}", encode(repo)),
        None => "/git/branches".to_string(),
    };
    call(config, Method::GET, &path).await
}

/// The branches of origin of a project. The daemon asks origin, so it can take seconds.
pub async fn list_remote_branches(
    config: &Config,
    repo: &str,
) -> Result<RemoteBranchList, ClientError> {
    let path = format!("/git/remote-branches?repo={}", encode(repo));
    call(config, Method::GET, &path).await
}

pub async fn load_settings(config: &Config, repo_id: &str) -> Result<LoadedSettings, ClientError> {
    let path = format!("/repos/{}/settings", encode(repo_id));
    call(config, Method::GET, &path).await
}

/// Saves the settings. `raw` is the file as a JSON object, its key order kept. `version` is the
/// one `load_settings` gave: the daemon answers 409 when the file changed since. Without one the
/// file is written whatever is on disk (Overwrite).
pub async fn save_settings(
    config: &Config,
    repo_id: &str,
    raw: &serde_json::Map<String, serde_json::Value>,
    version: Option<&str>,
) -> Result<SavedSettings, ClientError> {
    let path = format!("/repos/{}/settings", encode(repo_id));
    let body =
        serde_json::to_vec(raw).map_err(|error| ClientError::BadAnswer(error.to_string()))?;
    let headers: Vec<(&str, &str)> = version
        .map(|version| ("if-match", version))
        .into_iter()
        .collect();
    let answer = send_with_headers(config, Method::PUT, &path, &headers, Some(body)).await?;
    serde_json::from_slice(&answer).map_err(|error| ClientError::BadAnswer(error.to_string()))
}

pub async fn list_skills(config: &Config, repo_id: &str) -> Result<SkillList, ClientError> {
    let path = format!("/repos/{}/skills", encode(repo_id));
    call(config, Method::GET, &path).await
}

/// `?task=<id>`: the trust of that task's worktree, where its agent reads its config.
fn trust_path(repo_id: &str, task: Option<&str>) -> String {
    let path = format!("/repos/{}/trust", encode(repo_id));
    match task {
        Some(task) => format!("{path}?task={}", encode(task)),
        None => path,
    }
}

/// The commands of a project that run on this machine, and whether the user approved them. With
/// `task`, the agent config is read in that task's worktree.
pub async fn repo_trust(
    config: &Config,
    repo_id: &str,
    task: Option<&str>,
) -> Result<RepoTrustView, ClientError> {
    call(config, Method::GET, &trust_path(repo_id, task)).await
}

/// Approves the commands the user saw. The daemon answers 409 when they changed since. With
/// `task`, the digest of that task's worktree is approved.
pub async fn approve_repo(
    config: &Config,
    repo_id: &str,
    hash: &str,
    task: Option<&str>,
) -> Result<RepoTrustView, ClientError> {
    let body = ApproveRepo { hash: hash.into() };
    call_with(config, Method::POST, &trust_path(repo_id, task), &body).await
}

#[cfg(test)]
mod tests {
    use super::trust_path;

    #[test]
    fn a_task_call_names_the_task() {
        assert_eq!(trust_path("web", None), "/repos/web/trust");
        let task = trust_path("web", Some("T-0007"));
        assert_eq!(task, "/repos/web/trust?task=T-0007");
    }
}
