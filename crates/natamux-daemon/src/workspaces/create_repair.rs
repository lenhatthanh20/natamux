//! The checkout of a new worktree in a repository that may have lost git objects (a lost pack, a
//! cut fetch). The start is checked before the checkout and downloaded again once from its remote
//! branch; a failed add leaves no branch, folder or worktree entry behind; what git cannot repair
//! gets one error that says how to repair it by hand.

use std::path::{Path, PathBuf};

use natamux_git::branches::{branch_exists, delete_branch_force, list_branches};
use natamux_git::exec::{GitError, lazy_fetch_blocked};
use natamux_git::repair::{is_partial_clone, missing_objects, refetch_branch, tree_readable};
use natamux_git::worktrees::{
    WorktreeBranch, WorktreeState, add_worktree, prune_worktrees, remove_worktree, worktree_state,
};
use natamux_proto::tasks::task::Task;

use crate::workspaces::branch_name::branch_name_for;
use crate::workspaces::create::StepTimes;
use crate::workspaces::errors::{WorkspaceError, WorkspaceResult};
use crate::workspaces::service::WorkspaceService;

/// The worktree a create makes, in which repository, for which task.
pub struct Add<'a> {
    pub task_id: &'a str,
    pub repo_dir: &'a Path,
    pub worktree: &'a Path,
}

/// A remote and a branch of it: where a start that lost objects is downloaded again.
pub type Source = (String, String);

// Why git objects of a start could not be brought back.
enum Why {
    NoSource,
    Refused(GitError),
    StillLost,
}

impl WorkspaceService {
    /// `add_worktree`, with the files of the start checked first. When objects of the start are
    /// lost, the branch of `source` is downloaded again once (step `repair`) and the add runs
    /// again. Gives one error that says how to repair the repository when that does not work.
    pub(crate) fn add_checked(
        &self,
        add: &Add,
        branch: &str,
        how: WorktreeBranch<'_>,
        source: Option<&Source>,
        times: &mut StepTimes,
    ) -> WorkspaceResult<()> {
        let existing = format!("refs/heads/{branch}");
        let start = match how {
            WorktreeBranch::Existing => Some(existing.as_str()),
            WorktreeBranch::New(start) => start,
            WorktreeBranch::Track(remote_ref) => Some(remote_ref),
        };
        let Some(lost) = self.try_add(add, branch, how, start, times)? else {
            return Ok(());
        };
        let Some((remote, name)) = source else {
            return Err(lost_objects(
                add.repo_dir,
                start,
                source,
                &lost,
                Why::NoSource,
            ));
        };
        let repaired = self.timed(add.task_id, "repair", times, || {
            refetch_branch(add.repo_dir, remote, name)
        });
        if let Err(error) = repaired {
            let why = Why::Refused(error);
            return Err(lost_objects(add.repo_dir, start, source, &lost, why));
        }
        match self.try_add(add, branch, how, start, times)? {
            None => Ok(()),
            Some(still) => Err(lost_objects(
                add.repo_dir,
                start,
                source,
                &still,
                Why::StillLost,
            )),
        }
    }

    // One add. Ok(Some) with what git said when objects of the start are lost.
    fn try_add(
        &self,
        add: &Add,
        branch: &str,
        how: WorktreeBranch<'_>,
        start: Option<&str>,
        times: &mut StepTimes,
    ) -> WorkspaceResult<Option<GitError>> {
        if let Some(start) = start.filter(|start| !tree_readable(add.repo_dir, start)) {
            let text = format!("git cannot read the files of {start}");
            return Ok(Some(GitError(text)));
        }
        match self.add_once(add, branch, how, times) {
            Ok(()) => Ok(None),
            Err(error) if missing_objects(&error.0) => Ok(Some(error)),
            Err(error) => Err(error.into()),
        }
    }

    // `add_worktree`, and on a failure the clean-up of what it made. Git keeps the branch of a
    // failed `worktree add -b`: a retry would then take it as the task's work and ignore the base.
    fn add_once(
        &self,
        add: &Add,
        branch: &str,
        how: WorktreeBranch<'_>,
        times: &mut StepTimes,
    ) -> Result<(), GitError> {
        let branch_was_there = branch_exists(add.repo_dir, branch);
        let folder_was_there = add.worktree.exists();
        let added = self.timed(add.task_id, "checkout", times, || {
            add_worktree(add.repo_dir, add.worktree, branch, how)
        });
        if let Err(error) = &added {
            if !folder_was_there {
                let _ = remove_worktree(add.repo_dir, add.worktree, true);
            }
            let _ = prune_worktrees(add.repo_dir);
            if how != WorktreeBranch::Existing && made_the_branch(branch_was_there, error) {
                delete_branch_force(add.repo_dir, branch);
            }
        }
        added
    }

    /// Removes what a failed create of `task` left: its worktree entry and folder, and the branch
    /// it would get when that branch has no commit of its own. For a task with no workspace and
    /// no branch, before the task is deleted.
    pub(crate) fn remove_failed_create(&self, task: &Task) {
        if task.main_checkout == Some(true) {
            return;
        }
        let Ok(repo) = self.repos.get(task.repo.as_deref()) else {
            return;
        };
        let repo_dir = PathBuf::from(&repo.path);
        let worktree = self.worktree_path_for(task);
        // Only a folder git lists as a worktree: never one git does not know.
        let state = worktree_state(&repo_dir, &worktree);
        if matches!(state, Ok(WorktreeState::Present | WorktreeState::Stale)) {
            let _ = remove_worktree(&repo_dir, &worktree, true);
            let _ = prune_worktrees(&repo_dir);
        }
        let Ok(listed) = list_branches(&repo_dir) else {
            return;
        };
        let name = self
            .pattern_name(task, &repo.name)
            .unwrap_or_else(|| branch_name_for(&repo.name, &task.id, &task.title));
        let add = Add {
            task_id: &task.id,
            repo_dir: &repo_dir,
            worktree: &worktree,
        };
        let _ = self.drop_left_over(&add, task, None, &listed, &name);
    }
}

// True when the failed add made the branch, so the clean-up deletes it. "already exists": another
// create made it in the meantime; it is not ours.
fn made_the_branch(was_there: bool, error: &GitError) -> bool {
    !was_there && !error.0.contains("already exists")
}

// The error of a start whose objects are lost: git's text, and how to repair the repository.
fn lost_objects(
    repo_dir: &Path,
    start: Option<&str>,
    source: Option<&Source>,
    lost: &GitError,
    why: Why,
) -> WorkspaceError {
    let repo = repo_dir.display();
    let start = start.unwrap_or("HEAD");
    let remote = source.map_or("origin", |(remote, _)| remote.as_str());
    let reason = reason_of(repo_dir, why);
    WorkspaceError::Git(GitError(format!(
        "{lost}\nThe repository at {repo} is missing git objects of {start}. Natamux could not \
         download them again: {reason}. To repair it, run `git -C \"{repo}\" fetch --refetch \
         {remote}`, and `git -C \"{repo}\" fsck --connectivity-only` to find other broken refs. \
         Then create the workspace again."
    )))
}

fn reason_of(repo_dir: &Path, why: Why) -> String {
    if is_partial_clone(repo_dir) && lazy_fetch_blocked(repo_dir) {
        return "the repository is a partial clone, and the network setting does not let git \
                fetch the missing objects"
            .to_string();
    }
    match why {
        Why::NoSource => "the start has no remote branch to download it from".to_string(),
        Why::StillLost => "downloading the branch again did not bring them back".to_string(),
        Why::Refused(error) => {
            let text = error.0;
            let first = text.lines().next().unwrap_or_default();
            if text.contains("egress policy") || text.contains("offline mode") {
                format!("the network is closed ({first})")
            } else if text.contains("refetch") {
                "this git has no `fetch --refetch`; git 2.36 or later is needed".to_string()
            } else {
                first.to_string()
            }
        }
    }
}

#[cfg(test)]
#[path = "create_repair_tests.rs"]
mod tests;
