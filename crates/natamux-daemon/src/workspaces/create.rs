//! `create` of `workspace-service.ts`: makes the worktree of a task, and tells the steps it is at
//! (`workspace.preparing`).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;

use natamux_git::branches::{delete_branch_force, list_branches};
use natamux_git::graph::{
    fetch_origin_branch_report, fetch_upstream, has_remote, is_ancestor, no_such_remote_branch,
    start_ref, upstream_parts,
};
use natamux_git::repair::tree_readable;
use natamux_git::worktrees::{WorktreeBranch, remove_worktree, worktree_of_branch};
use natamux_proto::projects::repo::{BranchList, ORIGIN_PREFIX};
use natamux_proto::tasks::task::Task;

use crate::shared::event_bus::DaemonMessage;
use crate::tasks::records::WorkspaceChange;
use crate::workspaces::branch_name::{branch_name_for, branch_name_from, is_branch_name};
use crate::workspaces::create_repair::{Add, Source};
use crate::workspaces::errors::{WorkspaceError, WorkspaceResult};
use crate::workspaces::fetch_share::shared_fetch;
use crate::workspaces::service::WorkspaceService;

/// How long each step of a new workspace took, in ms, in the order the steps ended.
pub(crate) type StepTimes = Vec<(&'static str, i64)>;

/// The job label of a new worktree.
pub const CREATING: &str = "Creating worktree";

struct Made {
    repo_dir: PathBuf,
    worktree_path: PathBuf,
    branch: String,
}

impl WorkspaceService {
    /// Makes the worktree from `base` when given (a local branch, or `origin/<name>` fetched now),
    /// or else from the parent's branch for a subtask, or else from the default branch, as its
    /// remote has it now. The local branch when it has commits that are not pushed, or has no
    /// remote. HEAD when the repository has no branch to start from.
    ///
    /// The branch is `branch` when given, else the project's `git.branchName`, else
    /// `natamux/<id>-<slug>`. A named branch that exists is checked out instead: a local one as it
    /// is, one only on origin as a local branch that follows it.
    pub fn create(
        &self,
        task_id: &str,
        base: Option<&str>,
        branch: Option<&str>,
    ) -> WorkspaceResult<Task> {
        self.exclusive(task_id, CREATING, || {
            let task = self.begin_create(task_id)?;
            self.finish_create(&task, base, branch)
        })
    }

    /// The part of `create` that runs before Node's first `await`: the checks and the `fetch`
    /// step. A new workspace runs it before its answer, under a `claim` of the task.
    pub fn begin_create(&self, task_id: &str) -> WorkspaceResult<Task> {
        let task = self.tasks.get_task(task_id)?;
        // Its work is in the project folder; a worktree would start without it.
        if task.main_checkout == Some(true) && task.workspace.is_none() {
            return Err(WorkspaceError::Conflict(format!(
                "{task_id} was detached from the main checkout. Start a new task"
            )));
        }
        if let Some(workspace) = &task.workspace {
            return Err(WorkspaceError::Conflict(format!(
                "{task_id} already has a workspace at {workspace}"
            )));
        }
        if task.state.is_finished() {
            return Err(WorkspaceError::Conflict(format!(
                "{task_id} is {}, so it gets no workspace",
                task.state.name()
            )));
        }
        // Told at once, so a dashboard that opens the task right after the answer sees it.
        self.set_step(task_id, "fetch");
        Ok(task)
    }

    /// The rest of `create`: git, the record, the setup script.
    pub fn finish_create(
        &self,
        task: &Task,
        base: Option<&str>,
        branch: Option<&str>,
    ) -> WorkspaceResult<Task> {
        let task_id = task.id.as_str();
        let mut times = StepTimes::new();
        let made = match self.add_task_worktree(task, base, branch, &mut times) {
            Ok(made) => made,
            Err(error) => {
                self.end_steps(task_id, &times, Some(&error));
                return Err(error);
            }
        };
        if let Some(before_created) = &self.before_created {
            before_created(task, &made.worktree_path);
        }
        let recorded = self.tasks.record_workspace(
            task_id,
            WorkspaceChange {
                workspace: Some(made.worktree_path.to_string_lossy().into_owned()),
                branch: Some(made.branch),
            },
        );
        let created = match recorded {
            Ok(created) => created,
            Err(error) => {
                let _ = remove_worktree(&made.repo_dir, &made.worktree_path, false);
                let error = WorkspaceError::from(error);
                self.end_steps(task_id, &times, Some(&error));
                return Err(error);
            }
        };
        self.end_steps(task_id, &times, None);
        // The workspace is made either way; a failing setup shows up in its terminal.
        if let Some(on_created) = &self.on_created {
            let _ = catch_unwind(AssertUnwindSafe(|| on_created(&created)));
        }
        self.index_task(&created);
        Ok(created)
    }

    // The git part of create. `times` gets how long each step took.
    fn add_task_worktree(
        &self,
        task: &Task,
        base: Option<&str>,
        branch: Option<&str>,
        times: &mut StepTimes,
    ) -> WorkspaceResult<Made> {
        let repo = self.repos.get(task.repo.as_deref())?;
        let repo_dir = PathBuf::from(&repo.path);
        let mut listed = list_branches(&repo_dir)?;
        let worktree_path = self.worktree_path_for(task);
        let add = Add {
            task_id: &task.id,
            repo_dir: &repo_dir,
            worktree: &worktree_path,
        };
        let made = |branch: String| Made {
            repo_dir: repo_dir.clone(),
            worktree_path: worktree_path.clone(),
            branch,
        };
        // A workspace removed with its branch kept leaves the task's work there: go on with it.
        if let Some(kept) = task
            .branch
            .as_ref()
            .filter(|kept| listed.branches.contains(kept))
        {
            self.add_checked(&add, kept, WorktreeBranch::Existing, None, times)?;
            return Ok(made(kept.clone()));
        }
        let named = match branch {
            Some(branch) => Some(branch.to_string()),
            None => self.pattern_name(task, &repo.name),
        };
        let name = named
            .clone()
            .unwrap_or_else(|| branch_name_for(&repo.name, &task.id, &task.title));
        if branch.is_none()
            && task.branch.is_none()
            && self.drop_left_over(&add, task, base, &listed, &name)?
        {
            listed.branches.retain(|known| *known != name);
        }
        // A named branch that exists, here or on origin, is checked out with its work; the base
        // does not count then.
        if let Some(named) = &named
            && self.add_named_worktree(&add, &listed.branches, named, times)?
        {
            return Ok(made(named.clone()));
        }
        let (start, source) = self.start_of(&add, task, base, &listed, times)?;
        let how = WorktreeBranch::New(start.as_deref());
        self.add_checked(&add, &name, how, source.as_ref(), times)?;
        Ok(made(name))
    }

    /// The name the project's `git.branchName` gives the task, if the project has one.
    pub(crate) fn pattern_name(&self, task: &Task, project: &str) -> Option<String> {
        let settings = self.repos.settings_of(task.repo.as_deref());
        let pattern = settings.git.branch_name?;
        Some(branch_name_from(
            Some(&pattern),
            project,
            &task.id,
            &task.title,
        ))
    }

    /// Deletes branch `name` when a create that failed left it: no worktree holds it, it is not
    /// where the task starts, and it has no commit of its own (it is in the history of a start,
    /// or git cannot read its files). The base counts again then. Says whether it deleted it.
    pub(crate) fn drop_left_over(
        &self,
        add: &Add,
        task: &Task,
        base: Option<&str>,
        listed: &BranchList,
        name: &str,
    ) -> WorkspaceResult<bool> {
        let is_local = listed.branches.iter().any(|known| known == name);
        if !is_local || listed.default_branch.as_deref() == Some(name) {
            return Ok(false);
        }
        let Some(from) = self.local_start(task, base, listed)? else {
            return Ok(false);
        };
        if from == name || worktree_of_branch(add.repo_dir, name)?.is_some() {
            return Ok(false);
        }
        let local = format!("refs/heads/{name}");
        let starts = [format!("{from}@{{upstream}}"), from];
        // A branch git cannot read holds no work git could check out either.
        let no_own_commits = !tree_readable(add.repo_dir, &local)
            || starts
                .iter()
                .any(|start| is_ancestor(add.repo_dir, &local, start));
        if !no_own_commits || !delete_branch_force(add.repo_dir, name) {
            return Ok(false);
        }
        (self.log)(&format!(
            "{} workspace: deleted the branch {name} that a failed create left",
            add.task_id
        ));
        Ok(true)
    }

    // Where a new branch starts (None: HEAD), and the remote branch that can repair that start.
    fn start_of(
        &self,
        add: &Add,
        task: &Task,
        base: Option<&str>,
        listed: &BranchList,
        times: &mut StepTimes,
    ) -> WorkspaceResult<(Option<String>, Option<Source>)> {
        // A base that is not a local branch can be a branch of origin, perhaps never fetched.
        if let Some(base) = base.filter(|base| !listed.branches.iter().any(|known| known == base)) {
            let Some(name) = base.strip_prefix(ORIGIN_PREFIX) else {
                return Err(WorkspaceError::Conflict(format!(
                    "There is no local branch named {base}"
                )));
            };
            let start = self.origin_start(add, name, times)?;
            return Ok((Some(start), Some(("origin".to_string(), name.to_string()))));
        }
        let Some(from) = self.local_start(task, base, listed)? else {
            return Ok((None, None));
        };
        let fetched = self.timed(add.task_id, "fetch", times, || {
            // Creates at the same time share the one fetch that runs.
            Ok::<_, WorkspaceError>(shared_fetch(add.repo_dir, &from, || {
                fetch_upstream(add.repo_dir, &from)
            }))
        })?;
        if let Err(error) = fetched {
            (self.log)(&format!(
                "{} workspace: the fetch of {from} failed, so it starts from the commits known \
                 here: {error}",
                add.task_id
            ));
        }
        let source = upstream_parts(add.repo_dir, &from).map(|(remote, merge)| {
            let name = merge
                .strip_prefix("refs/heads/")
                .unwrap_or(&merge)
                .to_string();
            (remote, name)
        });
        let start = start_ref(add.repo_dir, &from).unwrap_or(from);
        Ok((Some(start), source))
    }

    // The branch a new branch starts from: the base, else the parent's branch for a subtask (its
    // work is merged there), else the default branch.
    fn local_start(
        &self,
        task: &Task,
        base: Option<&str>,
        listed: &BranchList,
    ) -> WorkspaceResult<Option<String>> {
        let parent = match &task.parent_id {
            Some(parent_id) => self.tasks.get_task(parent_id)?.branch,
            None => None,
        };
        Ok(base
            .map(str::to_string)
            .or_else(|| parent.filter(|parent| listed.branches.contains(parent)))
            .or(listed.default_branch.clone()))
    }

    // Checks out `name` when it is a local branch or one of origin, and says whether it did.
    fn add_named_worktree(
        &self,
        add: &Add,
        branches: &[String],
        name: &str,
        times: &mut StepTimes,
    ) -> WorkspaceResult<bool> {
        if !is_branch_name(name) {
            return Err(WorkspaceError::Conflict(format!(
                "Branch name {name} is not valid"
            )));
        }
        if branches.iter().any(|known| known == name) {
            if let Some(path) = worktree_of_branch(add.repo_dir, name)? {
                return Err(WorkspaceError::Conflict(format!(
                    "Branch {name} is checked out in {path}"
                )));
            }
            self.add_checked(add, name, WorktreeBranch::Existing, None, times)?;
            return Ok(true);
        }
        let fetched = self.timed(add.task_id, "fetch", times, || {
            Ok::<_, WorkspaceError>(fetch_origin_branch_report(add.repo_dir, name))
        })?;
        // A broken copy is still origin's branch: `add_checked` downloads its files again.
        if !fetched.known && !fetched.broken {
            return Ok(false);
        }
        // The full name: a tag called `origin/<name>` would win over the short one.
        let remote_ref = format!("refs/remotes/origin/{name}");
        let source = ("origin".to_string(), name.to_string());
        let how = WorktreeBranch::Track(&remote_ref);
        self.add_checked(add, name, how, Some(&source), times)?;
        Ok(true)
    }

    // Fetches branch `name` of origin, and gives where the worktree starts: its remote copy.
    fn origin_start(
        &self,
        add: &Add,
        name: &str,
        times: &mut StepTimes,
    ) -> WorkspaceResult<String> {
        let fetched = self.timed(add.task_id, "fetch", times, || {
            Ok::<_, WorkspaceError>(fetch_origin_branch_report(add.repo_dir, name))
        })?;
        if !fetched.known && !fetched.broken {
            // A fetch that failed for another reason than a missing branch says why.
            let why = fetched.error.filter(|error| {
                !no_such_remote_branch(error) && has_remote(add.repo_dir, "origin")
            });
            return Err(WorkspaceError::Conflict(match why {
                Some(error) => {
                    let reason = error.0.lines().next().unwrap_or_default().to_string();
                    format!("Could not reach origin ({reason})")
                }
                None => format!("There is no branch {name} on origin"),
            }));
        }
        // The full name: a tag called `origin/<name>` would win over the short one.
        Ok(format!("refs/remotes/origin/{name}"))
    }

    // Runs one step: tells it, and writes down how long it took, also when it fails.
    pub(crate) fn timed<T, E>(
        &self,
        task_id: &str,
        name: &'static str,
        times: &mut StepTimes,
        work: impl FnOnce() -> Result<T, E>,
    ) -> Result<T, E> {
        self.set_step(task_id, name);
        let started = (self.now)();
        let result = work();
        times.push((name, (self.now)() - started));
        result
    }

    // create tells `fetch` before it reads the branches, and again when the fetch starts.
    fn set_step(&self, task_id: &str, step: &'static str) {
        {
            let mut steps = self.lock_steps();
            match steps.iter_mut().find(|(id, _)| id == task_id) {
                Some((_, known)) if *known == step => return,
                Some((_, known)) => *known = step,
                None => steps.push((task_id.to_string(), step)),
            }
        }
        self.bus.publish(DaemonMessage::WorkspacePreparing {
            task_id: task_id.to_string(),
            step: Some(step.to_string()),
            error: None,
        });
    }

    // Tells that the steps of a new workspace ended, and writes down how long each one took.
    pub(crate) fn end_steps(
        &self,
        task_id: &str,
        times: &[(&'static str, i64)],
        error: Option<&WorkspaceError>,
    ) {
        {
            let mut steps = self.lock_steps();
            let Some(at) = steps.iter().position(|(id, _)| id == task_id) else {
                return;
            };
            steps.remove(at);
        }
        self.bus.publish(DaemonMessage::WorkspacePreparing {
            task_id: task_id.to_string(),
            step: None,
            error: error.map(ToString::to_string),
        });
        let mut parts: Vec<String> = times
            .iter()
            .map(|(name, ms)| format!("{name} {ms} ms"))
            .collect();
        parts.push(if error.is_none() { "ok" } else { "failed" }.to_string());
        (self.log)(&format!("{task_id} workspace: {}", parts.join(", ")));
    }
}
