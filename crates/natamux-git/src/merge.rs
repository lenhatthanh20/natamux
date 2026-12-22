//! Brings the work of other branches into a worktree: a fast-forward, else a normal merge. Never
//! a rebase, never the stash. A merge that cannot end is undone, so the tree is as it was.

use std::path::Path;
use std::time::{Duration, Instant};

use natamux_core::js::js_trim;

use crate::branches::branch_exists;
use crate::commit_push::{owned, remote};
use crate::egress::RemoteOp;
use crate::exec::{GitError, checked_ref, current_branch, git};
use crate::graph::{has_remote, is_ancestor, no_such_remote_branch};
use crate::repair::with_fetch_lock;

/// A hook or a signing program that waits for a person must not hold the start of an agent.
const MERGE_TIMEOUT: Duration = Duration::from_secs(2 * 60);

/// Git says nothing when it is stopped.
const OUT_OF_TIME: &str =
    "git merge was stopped after 2 minutes: a hook or a signing program may wait for input";

/// Where a branch to bring in is read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkBranch {
    /// The branch as origin has it now: it is fetched first.
    Origin(String),
    /// The branch of this repository.
    Local(String),
}

impl WorkBranch {
    fn full_ref(&self) -> Result<String, GitError> {
        Ok(match self {
            Self::Origin(name) => format!("refs/remotes/origin/{}", checked_ref(name)?),
            Self::Local(name) => format!("refs/heads/{}", checked_ref(name)?),
        })
    }
}

/// The short name, as a person gives it to `git merge`.
impl std::fmt::Display for WorkBranch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Origin(name) => write!(f, "origin/{name}"),
            Self::Local(name) => f.write_str(name),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotMergedCause {
    Conflict,
    /// Files with changes that are not committed are in the way.
    Dirty,
    /// A merge that Natamux did not start, or could not undo, is open in the tree.
    UnfinishedMerge,
    Fetch,
    Git,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotMerged {
    pub cause: NotMergedCause,
    /// The files with conflicts.
    pub files: Vec<String>,
    /// Git's message, in full. Empty when git was not asked to merge.
    pub detail: String,
}

impl NotMerged {
    fn new(cause: NotMergedCause, detail: impl Into<String>) -> Self {
        Self {
            cause,
            files: Vec::new(),
            detail: detail.into(),
        }
    }
}

impl From<GitError> for NotMerged {
    fn from(error: GitError) -> Self {
        Self::new(NotMergedCause::Git, error.0)
    }
}

/// What happened to one branch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MergeOutcome {
    AlreadyIn,
    FastForwarded,
    /// With a merge commit.
    Merged,
    /// There is no origin, or origin does not have the branch: nothing to bring in.
    NotOnOrigin,
    NotMerged(NotMerged),
    /// A branch before this one could not be merged.
    NotTried,
}

/// Brings `branches` into the branch of `worktree`, in this order. Gives one outcome for each.
/// The first branch that cannot be merged stops the list; a fetch that fails skips only its own
/// branch.
pub fn merge_branches(worktree: &Path, branches: &[WorkBranch]) -> Vec<MergeOutcome> {
    merge_within(worktree, branches, MERGE_TIMEOUT)
}

fn merge_within(worktree: &Path, branches: &[WorkBranch], timeout: Duration) -> Vec<MergeOutcome> {
    let mut stopped = false;
    let mut outcomes = Vec::new();
    for branch in branches {
        if stopped {
            outcomes.push(MergeOutcome::NotTried);
            continue;
        }
        let outcome = merge_one(worktree, branch, timeout).unwrap_or_else(MergeOutcome::NotMerged);
        if let MergeOutcome::NotMerged(failure) = &outcome
            && failure.cause != NotMergedCause::Fetch
        {
            stopped = true;
        }
        outcomes.push(outcome);
    }
    outcomes
}

fn run(cwd: &Path, args: &[&str]) -> Result<String, GitError> {
    git(cwd, args, None, &[])
}

fn merge_one(
    worktree: &Path,
    branch: &WorkBranch,
    timeout: Duration,
) -> Result<MergeOutcome, NotMerged> {
    let work = branch.full_ref()?;
    match branch {
        WorkBranch::Origin(name) => {
            if !has_remote(worktree, "origin") {
                return Ok(MergeOutcome::NotOnOrigin);
            }
            match fetch(worktree, name, &work) {
                Err(error) if no_such_remote_branch(&error) => {
                    return Ok(MergeOutcome::NotOnOrigin);
                }
                Err(error) => return Err(NotMerged::new(NotMergedCause::Fetch, error.0)),
                Ok(()) => {}
            }
        }
        WorkBranch::Local(name) => {
            if !branch_exists(worktree, name) {
                let gone = format!("The branch {name} is gone");
                return Err(NotMerged::new(NotMergedCause::Git, gone));
            }
        }
    }
    if current_branch(worktree).is_none() {
        let detached = "HEAD is not on a branch";
        return Err(NotMerged::new(NotMergedCause::Git, detached));
    }
    // It may be a person's merge: never touched.
    if merge_is_open(worktree) {
        return Err(NotMerged::new(NotMergedCause::UnfinishedMerge, ""));
    }
    if is_ancestor(worktree, &work, "HEAD") {
        return Ok(MergeOutcome::AlreadyIn);
    }
    let Err(refused) = merge(worktree, &["--ff-only"], &work, timeout) else {
        return Ok(MergeOutcome::FastForwarded);
    };
    if is_ancestor(worktree, "HEAD", &work) {
        return Err(NotMerged::new(NotMergedCause::Dirty, refused.0));
    }
    // `merge --abort` cannot always bring back changes that are not committed.
    if has_tracked_changes(worktree)? {
        return Err(NotMerged::new(NotMergedCause::Dirty, ""));
    }
    let started = Instant::now();
    match merge(worktree, &["--ff", "--no-edit"], &work, timeout) {
        Ok(()) => Ok(MergeOutcome::Merged),
        Err(error) => Err(undo(worktree, error, started.elapsed() >= timeout)),
    }
}

fn fetch(worktree: &Path, name: &str, tracking: &str) -> Result<(), GitError> {
    let refspec = format!("+refs/heads/{name}:{tracking}");
    with_fetch_lock(worktree, || {
        remote(worktree, RemoteOp::Fetch, &|to, _| {
            owned(&["fetch", "--quiet", "--no-tags", to, &refspec])
        })
    })
}

fn merge_is_open(worktree: &Path) -> bool {
    let args = ["rev-parse", "--quiet", "--verify", "MERGE_HEAD"];
    run(worktree, &args).is_ok()
}

fn has_tracked_changes(worktree: &Path) -> Result<bool, GitError> {
    let args = ["status", "--porcelain", "--untracked-files=no"];
    let changes = run(worktree, &args)?;
    Ok(!js_trim(&changes).is_empty())
}

fn merge(worktree: &Path, how: &[&str], work: &str, timeout: Duration) -> Result<(), GitError> {
    let mut args = vec!["merge"];
    args.extend(how);
    // Without it, `merge.autoStash` of the user puts local changes on the shared stash.
    args.extend(["--no-autostash", "--quiet", work]);
    let Err(error) = git(worktree, &args, Some(timeout), &[]) else {
        return Ok(());
    };
    if !is_ancestor(worktree, work, "HEAD") {
        return Err(error);
    }
    // The work is in: only the post-merge hook ran too long. Git may not have closed the merge.
    if merge_is_open(worktree) {
        run(worktree, &["merge", "--quit"])?;
    }
    Ok(())
}

/// Puts the tree back after a merge that failed. `killed`: the merge ran out of time.
fn undo(worktree: &Path, error: GitError, killed: bool) -> NotMerged {
    let unmerged = ["diff", "--name-only", "--diff-filter=U", "-z"];
    let files: Vec<String> = run(worktree, &unmerged)
        .unwrap_or_default()
        .split('\0')
        .filter(|file| !file.is_empty())
        .map(str::to_string)
        .collect();
    let undone = if merge_is_open(worktree) {
        run(worktree, &["merge", "--abort"])
    } else if killed {
        // Git writes MERGE_HEAD after the pre-merge-commit hook, so a hook that hangs leaves the
        // merged files without it, and `--abort` refuses. This is what `--abort` runs.
        run(worktree, &["reset", "--merge"])
    } else {
        Ok(String::new())
    };
    let (cause, detail) = match undone {
        Err(left) => (NotMergedCause::UnfinishedMerge, left.0),
        Ok(_) if !files.is_empty() => (NotMergedCause::Conflict, error.0),
        Ok(_) if killed => (NotMergedCause::Git, OUT_OF_TIME.to_string()),
        Ok(_) => (NotMergedCause::Git, error.0),
    };
    NotMerged {
        cause,
        files,
        detail,
    }
}

#[cfg(test)]
#[path = "merge_tests.rs"]
mod tests;
