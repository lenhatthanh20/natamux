//! The fake's projects and GitHub issues of screen 7: Add project with the daemon's path rules,
//! three open issues of `natamux`, and the `gh_missing` switch of the reference state. Repo trust:
//! the seeded projects are approved, an added one waits for approval of the same sample commands.

use std::collections::BTreeSet;

use natamux_client::ClientError;
use natamux_core::workspaces::branch_name::branch_name_for;
use natamux_proto::agents::start::StartAgentInput;
use natamux_proto::projects::issues::GitHubIssue;
use natamux_proto::projects::repo::{AddRepo, Repo};
use natamux_proto::projects::repo_trust::{
    CONFIG_CHANGED_REASON, RepoCommand, RepoTrustView, SetupScript,
};
use natamux_proto::tasks::task::Task;

use super::{Answer, Data, FakeDaemon, not_found};

const GH_MISSING: &str = "GitHub CLI failed: gh is not installed or not on the PATH";
const TITLE_LIMIT: usize = 200;

#[derive(Default)]
pub(super) struct ProjectsState {
    issues: Vec<GitHubIssue>,
    gh_missing: bool,
    /// The projects whose commands wait for approval.
    untrusted: BTreeSet<String>,
    /// The tasks whose worktree the user approved.
    approved_tasks: BTreeSet<String>,
    /// The tasks whose start is refused until their worktree is approved.
    refused_starts: BTreeSet<String>,
    /// What every `start_agent` so far asked for, a refused one too.
    starts: Vec<StartAgentInput>,
    /// The projects whose commands a flow test changed after the dialog read them.
    #[cfg(test)]
    changed: BTreeSet<String>,
}

fn issue(number: u64, title: &str, labels: &[&str], task_id: Option<&str>) -> GitHubIssue {
    GitHubIssue {
        number,
        title: title.into(),
        body: format!("Details of issue {number}."),
        url: format!("https://github.com/natamux/natamux/issues/{number}"),
        labels: labels.iter().map(|label| (*label).into()).collect(),
        task_id: task_id.map(Into::into),
    }
}

impl ProjectsState {
    pub(super) fn seeded() -> ProjectsState {
        ProjectsState {
            issues: vec![
                issue(12, "Show stock levels on product pages", &["feature"], None),
                issue(15, "Coupon total goes negative", &["bug"], Some("T-0141")),
                issue(18, "Speed up the catalog search", &[], None),
            ],
            gh_missing: false,
            untrusted: BTreeSet::new(),
            approved_tasks: BTreeSet::new(),
            refused_starts: BTreeSet::new(),
            starts: Vec::new(),
            #[cfg(test)]
            changed: BTreeSet::new(),
        }
    }
}

fn bad_request(message: String) -> ClientError {
    ClientError::Status {
        status: 400,
        message,
    }
}

/// The daemon's `slugify`: lower case words joined by `-`, at most 40 characters.
fn slugify(text: &str) -> String {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let slug: String = words.join("-").chars().take(40).collect();
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        "task".into()
    } else {
        slug.into()
    }
}

fn folder_name(path: &str) -> &str {
    path.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path)
}

impl Data {
    /// The daemon's own worktree folder, when the seed has none.
    pub(super) fn add_projects_seed(&mut self) {
        if self.worktrees_dir.is_none() {
            self.worktrees_dir = Some("/data/worktrees".into());
        }
    }

    /// The daemon's default branch of `task`, named after the name of the task's project.
    pub(super) fn default_branch(&self, task: &Task) -> String {
        let repo = self
            .repos
            .iter()
            .find(|repo| task.repo.as_ref() == Some(&repo.id));
        let project = repo.map_or("", |repo| repo.name.as_str());
        branch_name_for(project, &task.id, &task.title)
    }

    fn add_repo(&mut self, input: &AddRepo) -> Answer<Repo> {
        let path = input.path.trim_end_matches('/');
        if !path.starts_with('/') {
            return Err(bad_request(format!(
                "{} is not an absolute path to a folder",
                input.path
            )));
        }
        if self.repos.iter().any(|repo| repo.path == path) {
            return Err(bad_request(format!("{path} is added already")));
        }
        let worktrees_dir = input.worktrees_dir.as_deref().map(str::trim);
        if let Some(dir) = worktrees_dir.filter(|dir| !dir.starts_with('/')) {
            return Err(bad_request(format!(
                "The worktree folder {dir} is not an absolute path"
            )));
        }
        let name = input
            .name
            .clone()
            .unwrap_or_else(|| folder_name(path).into());
        let base = slugify(&name);
        let mut id = base.clone();
        let mut number = 2;
        while self.repos.iter().any(|repo| repo.id == id) {
            id = format!("{base}-{number}");
            number += 1;
        }
        let repo = Repo {
            id,
            name,
            path: path.into(),
            worktrees_dir: worktrees_dir.map(Into::into),
        };
        self.repos.push(repo.clone());
        self.projects.untrusted.insert(repo.id.clone());
        let event = self.repos_event();
        self.send(event);
        Ok(repo)
    }

    /// Every project has the same sample commands, so the hash is the id's. A task's worktree
    /// has a changed agent config file of its own.
    fn repo_trust(&self, repo_id: &str, task: Option<&str>) -> Answer<RepoTrustView> {
        if !self.repos.iter().any(|repo| repo.id == repo_id) {
            return Err(not_found("Project", repo_id));
        }
        let command = |place: &str, text: &str| RepoCommand {
            place: place.into(),
            text: text.into(),
        };
        #[cfg_attr(not(test), allow(unused_mut))]
        let mut view = RepoTrustView {
            trusted: !self.projects.untrusted.contains(repo_id),
            covered: !self.projects.untrusted.contains(repo_id),
            hash: format!("fake-{repo_id}"),
            commands: vec![
                command("Stage implement: check", "cargo xtask ci"),
                command("Stage review: command", "scripts/review.sh --strict"),
                command("Stage review: args", "--model opus"),
            ],
            setup: vec![SetupScript {
                file: ".natamux-setup".into(),
                text: "pnpm install --frozen-lockfile\ncp .env.example .env\n".into(),
            }],
            agent_files: Vec::new(),
            changed: Vec::new(),
            unverifiable: None,
        };
        #[cfg(test)]
        if self.projects.changed.contains(repo_id) {
            view.hash = format!("fake-{repo_id}-changed");
            view.commands
                .push(command("Stage test: check", "cargo test --locked"));
        }
        if let Some(task) = task {
            view.trusted = view.trusted && self.projects.approved_tasks.contains(task);
            view.hash = format!("fake-{repo_id}-{task}");
            view.changed = vec![".mcp.json".into()];
        }
        Ok(view)
    }

    /// The daemon's 409 for a start whose worktree agent config changed since its approval.
    pub(super) fn start_refused(&mut self, task_id: &str, input: &StartAgentInput) -> Answer<()> {
        self.projects.starts.push(input.clone());
        let refused = self.projects.refused_starts.contains(task_id);
        if refused && !self.projects.approved_tasks.contains(task_id) {
            return Err(ClientError::Status {
                status: 409,
                message: CONFIG_CHANGED_REASON.into(),
            });
        }
        Ok(())
    }

    /// The daemon's 409 when the hash is not the one of the commands now.
    fn approve_repo(
        &mut self,
        repo_id: &str,
        hash: &str,
        task: Option<&str>,
    ) -> Answer<RepoTrustView> {
        if self.repo_trust(repo_id, task)?.hash != hash {
            return Err(ClientError::Status {
                status: 409,
                message: format!("The commands of {repo_id} changed. Review them again."),
            });
        }
        if let Some(task) = task {
            self.projects.approved_tasks.insert(task.into());
        } else if self.projects.untrusted.remove(repo_id) {
            let event = self.repos_event();
            self.send(event);
        }
        self.repo_trust(repo_id, task)
    }

    fn gh(&self) -> Answer<()> {
        if self.projects.gh_missing {
            return Err(ClientError::Status {
                status: 409,
                message: GH_MISSING.into(),
            });
        }
        Ok(())
    }

    /// Only the `natamux` project has issues; any other lists none.
    fn import_issues(&mut self, numbers: &[u64], repo: Option<&str>) -> Answer<Vec<Task>> {
        self.gh()?;
        let wanted: Vec<GitHubIssue> = if repo.is_none_or(|id| id == "natamux") {
            self.projects
                .issues
                .iter()
                .filter(|item| numbers.contains(&item.number) && item.task_id.is_none())
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        let mut made = Vec::new();
        for item in wanted {
            let title = item.title.trim();
            let title = if title.is_empty() {
                format!("Issue #{}", item.number)
            } else {
                title.chars().take(TITLE_LIMIT).collect()
            };
            let mut task = self.new_task(&title, repo.map(Into::into));
            let body = item.body.trim();
            let line = format!("Imported from {}", item.url);
            task.description = if body.is_empty() {
                line
            } else {
                format!("{body}\n\n{line}")
            };
            task.labels = item.labels.clone();
            self.tasks.insert(0, task.clone());
            if let Some(known) = self
                .projects
                .issues
                .iter_mut()
                .find(|known| known.number == item.number)
            {
                known.task_id = Some(task.id.clone());
            }
            made.push(task);
        }
        self.tasks_changed();
        Ok(made)
    }
}

impl FakeDaemon {
    pub fn add_repo(&self, input: &AddRepo) -> Answer<Repo> {
        self.data().add_repo(input)
    }

    /// `PATCH /repos/:id`: the daemon's name rules (trimmed, 1 to 100), same id, place and folder.
    pub fn rename_repo(&self, repo_id: &str, name: &str) -> Answer<Repo> {
        let name = name.trim();
        if name.is_empty() || name.encode_utf16().count() > 100 {
            return Err(bad_request("The name must have 1 to 100 characters".into()));
        }
        let mut data = self.data();
        #[cfg(test)]
        data.hooks.failure("rename_repo")?;
        let Some(repo) = data.repos.iter_mut().find(|repo| repo.id == repo_id) else {
            return Err(not_found("Repository", repo_id));
        };
        repo.name = name.into();
        let renamed = repo.clone();
        let event = data.repos_event();
        data.send(event);
        Ok(renamed)
    }

    /// `PUT /repos/order`: 409 unless `ids` names each project once, as the daemon.
    pub fn reorder_repos(&self, ids: &[String]) -> Answer<()> {
        let mut data = self.data();
        let mut ordered = Vec::with_capacity(ids.len());
        for id in ids {
            let found = data.repos.iter().find(|repo| &repo.id == id);
            match found {
                Some(repo) if !ordered.iter().any(|kept: &Repo| &kept.id == id) => {
                    ordered.push(repo.clone());
                }
                _ => break,
            }
        }
        if ordered.len() != ids.len() || ids.len() != data.repos.len() {
            return Err(ClientError::Status {
                status: 409,
                message: "The project list changed. Try again".into(),
            });
        }
        data.repos = ordered;
        let event = data.repos_event();
        data.send(event);
        Ok(())
    }

    pub fn list_issues(&self, repo: Option<&str>) -> Answer<Vec<GitHubIssue>> {
        let data = self.data();
        data.gh()?;
        let own = repo.is_none_or(|id| id == "natamux");
        Ok(if own {
            data.projects.issues.clone()
        } else {
            Vec::new()
        })
    }

    pub fn import_issues(&self, numbers: &[u64], repo: Option<&str>) -> Answer<Vec<Task>> {
        self.data().import_issues(numbers, repo)
    }

    pub fn repo_trust(&self, repo_id: &str, task: Option<&str>) -> Answer<RepoTrustView> {
        self.data().repo_trust(repo_id, task)
    }

    pub fn approve_repo(
        &self,
        repo_id: &str,
        hash: &str,
        task: Option<&str>,
    ) -> Answer<RepoTrustView> {
        self.data().approve_repo(repo_id, hash, task)
    }

    /// For the `repo-trust-dialog` shot: the project's commands wait for approval.
    pub fn distrust_repo(&self, repo_id: &str) {
        self.data().projects.untrusted.insert(repo_id.into());
    }

    /// For the `review-config-toast` shot: the task's start is refused until its worktree is
    /// approved.
    pub fn refuse_start(&self, task_id: &str) {
        self.data().projects.refused_starts.insert(task_id.into());
    }

    #[cfg(test)]
    pub fn starts(&self) -> Vec<StartAgentInput> {
        self.data().projects.starts.clone()
    }

    /// The project's commands change: a dialog that read the old ones gets a 409 on Approve.
    #[cfg(test)]
    pub fn change_repo_commands(&self, repo_id: &str) {
        self.data().projects.changed.insert(repo_id.into());
    }

    /// For the reference shot: the GitHub CLI is not installed.
    pub fn set_gh_missing(&self, missing: bool) {
        self.data().projects.gh_missing = missing;
    }
}

#[cfg(test)]
#[path = "fake_projects_tests.rs"]
mod tests;
