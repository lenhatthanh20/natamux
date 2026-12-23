//! `remove` of `workspace-service.ts`.

use std::path::Path;
use std::sync::Arc;

use natamux_agents::hook_files::{WorkspaceHooks, workspace_file};
use natamux_agents::launch::LAUNCHABLE_AGENTS;
use natamux_agents::trust::untrust_workspace;
use natamux_core::security::{CiMode, ci_mode, unpin_git_dirs};
use natamux_git::branches::delete_branch_force;
use natamux_git::changes::list_changes;
use natamux_git::ci_snapshot::unpin_task;
use natamux_git::commit_push::delete_remote_ref;
use natamux_git::ignored::{count, ignored_files};
use natamux_git::worktrees::{WorktreeState, has_submodules, worktree_state};
use natamux_proto::tasks::task::Task;
use natamux_proto::workspaces::workspace::IgnoredFiles;
use natamux_stages::files::{archive_stage_files, not_archived};
use natamux_store::task_files::STAGE_DIR;

use crate::stages::ci_approval::ci_branches_of;
use crate::tasks::records::WorkspaceChange;
use crate::workspaces::branch_name::delete_finished_branch;
use crate::workspaces::errors::{RemoveWorkspaceResult, WorkspaceError, WorkspaceResult};
use crate::workspaces::service::WorkspaceService;

#[derive(Clone, Copy)]
enum BranchRule {
    Keep,
    Finished,
    Force,
}

impl BranchRule {
    fn finished_or_keep(delete_branch: bool) -> Self {
        if delete_branch {
            Self::Finished
        } else {
            Self::Keep
        }
    }
}

/// What a caller checks on top of `remove_unattended`.
pub type UnattendedCheck<'a> = &'a dyn Fn() -> WorkspaceResult<()>;

/// What a worktree must pass before it goes: once before the terminals of the task end, and again
/// right before the removal.
#[derive(Clone, Copy)]
enum Guard<'a> {
    /// The person chose to lose what is not committed.
    Discard,
    Clean,
    Unattended(UnattendedCheck<'a>),
}

impl Guard<'_> {
    /// True when git must be forced: it refuses changes and submodules alike.
    fn check(self, task_id: &str, folder: &Path) -> WorkspaceResult<bool> {
        let extra = match self {
            Guard::Discard => return Ok(true),
            Guard::Clean => return clean_worktree(task_id, folder),
            Guard::Unattended(extra) => extra,
        };
        let refuse = |why: String| Err(WorkspaceError::Conflict(format!("{task_id} {why}")));
        if clean_worktree(task_id, folder)? {
            // The commits and the ignored files inside a submodule go with the folder, and
            // nothing here reads them.
            return refuse("has a submodule checked out".into());
        }
        let ignored = lost_with(folder)?.total;
        if ignored > 0 {
            return refuse(format!("has files that git ignores ({ignored})"));
        }
        extra()?;
        Ok(false)
    }
}

/// While it lives, no terminal and no stage of the task starts.
struct StartsHeld<'a> {
    service: &'a WorkspaceService,
    task_id: &'a str,
}

impl<'a> StartsHeld<'a> {
    fn new(service: &'a WorkspaceService, task_id: &'a str) -> Self {
        (service.hold_starts)(task_id, true);
        Self { service, task_id }
    }
}

impl Drop for StartsHeld<'_> {
    fn drop(&mut self) {
        (self.service.hold_starts)(self.task_id, false);
    }
}

impl WorkspaceService {
    /// Removes the worktree folder. The branch goes too when it is fully merged, otherwise it
    /// stays (with `delete_branch`). A folder that was already deleted outside Natamux is only
    /// cleared from git and the task.
    pub fn remove(
        &self,
        task_id: &str,
        delete_branch: bool,
    ) -> WorkspaceResult<RemoveWorkspaceResult> {
        let rule = BranchRule::finished_or_keep(delete_branch);
        self.remove_with(task_id, rule, Guard::Clean)
    }

    /// `remove` with nobody at the app to read a dialog: files that git ignores and submodules
    /// refuse it too, and so does `check`.
    pub fn remove_unattended(
        &self,
        task_id: &str,
        check: UnattendedCheck<'_>,
    ) -> WorkspaceResult<RemoveWorkspaceResult> {
        self.remove_with(task_id, BranchRule::Finished, Guard::Unattended(check))
    }

    /// `remove`, but changes that are not committed are discarded with the folder.
    pub fn remove_anyway(
        &self,
        task_id: &str,
        delete_branch: bool,
    ) -> WorkspaceResult<RemoveWorkspaceResult> {
        let rule = BranchRule::finished_or_keep(delete_branch);
        self.remove_with(task_id, rule, Guard::Discard)
    }

    /// Removes the worktree of a task that is being deleted. The branch goes too, merged or not.
    /// `discard` also removes a worktree with changes that are not committed.
    pub fn remove_for_delete(
        &self,
        task_id: &str,
        discard: bool,
    ) -> WorkspaceResult<RemoveWorkspaceResult> {
        let guard = if discard {
            Guard::Discard
        } else {
            Guard::Clean
        };
        self.remove_with(task_id, BranchRule::Force, guard)
    }

    /// What git ignores in the worktree of the task, which a removal deletes with the folder.
    /// Nothing for a main checkout, which stays, and for a folder that is gone.
    pub fn ignored_files(&self, task_id: &str) -> WorkspaceResult<IgnoredFiles> {
        let folder = self.workspace_of(task_id)?;
        let stays = self.tasks.get_task(task_id)?.main_checkout == Some(true);
        if stays || !folder.is_dir() {
            return Ok(IgnoredFiles::default());
        }
        lost_with(&folder)
    }

    /// Deletes the branch of a task that has no workspace any more, and its CI branch on origin.
    /// A branch that is gone already is fine. The default branch and the main checkout's one stay.
    /// `task` is as it was before the worktree went (after `sync_branch`), since that clears its
    /// branch.
    pub fn delete_branches_of(&self, task: &Task) -> WorkspaceResult<()> {
        let task_id = task.id.as_str();
        // A removed project must not block the delete of the task.
        let repo_dir = match self.repo_dir_of(task.repo.as_deref()) {
            Ok(dir) => dir,
            // With no branch nothing was to be deleted, so nothing failed.
            Err(_) if task.branch.is_none() => return Ok(()),
            Err(error) => {
                (self.log)(&format!(
                    "Could not delete the branch of {task_id}: {error}"
                ));
                return Ok(());
            }
        };
        self.delete_ci_refs_of(task, &repo_dir);
        let Some(branch) = &task.branch else {
            return Ok(());
        };
        // The branch of the main checkout is the user's.
        if task.main_checkout == Some(true) {
            return Ok(());
        }
        // An old record may hold a main branch.
        if self.is_main_branch(task, branch) {
            return Ok(());
        }
        delete_branch_force(&repo_dir, branch);
        Ok(())
    }

    /// The pins are Natamux's own refs, so they go whatever the task used; a task that is not
    /// finished may hold them too. The CI branches of origin go when the task ran a CI round,
    /// whatever its CI setting is now; a task that never did makes no remote call.
    fn delete_ci_refs_of(&self, task: &Task, repo_dir: &Path) {
        let task_id = task.id.as_str();
        if let Err(error) = unpin_task(repo_dir, task_id) {
            (self.log)(&format!(
                "Could not remove the CI pins of {task_id}: {error}"
            ));
        }
        // Under `ciPush: forbid` Natamux makes no remote call for CI at all.
        if ci_mode() == CiMode::Forbid {
            return;
        }
        let events = self.tasks.list_events(task_id).unwrap_or_default();
        let refs = ci_branches_of(&events, task.branch.as_deref());
        if refs.is_empty() {
            return;
        }
        // The network does not hold up the delete; a failure is logged.
        let (log, repo_dir, task_id) = (
            Arc::clone(&self.log),
            repo_dir.to_path_buf(),
            task_id.to_string(),
        );
        self.background(move || {
            for ref_name in refs {
                if let Err(error) = delete_remote_ref(&repo_dir, &ref_name) {
                    log(&format!(
                        "Could not delete the CI branch {ref_name} of {task_id}: {error}"
                    ));
                }
            }
        });
    }

    fn remove_with(
        &self,
        task_id: &str,
        rule: BranchRule,
        guard: Guard<'_>,
    ) -> WorkspaceResult<RemoveWorkspaceResult> {
        self.exclusive(task_id, "Removing worktree", || {
            // The terminals end once, and the cleanup script and git may take minutes after that.
            let _held = StartsHeld::new(self, task_id);
            // Before the folder goes: the branch the agent switched to is the one to delete.
            let task = self.sync_branch(task_id)?;
            let Some(workspace) = task.workspace.clone() else {
                return Err(WorkspaceError::Conflict(format!(
                    "{task_id} has no workspace"
                )));
            };
            if task.main_checkout == Some(true) {
                return self.detach_main_checkout(&task, &workspace);
            }
            let folder = Path::new(&workspace);
            let repo_dir = self.repo_dir_of(task.repo.as_deref())?;
            let state = worktree_state(&repo_dir, folder)?;
            // The folder may hold someone's own files, so it is never deleted.
            if state == WorktreeState::NotAWorktree {
                return Err(WorkspaceError::Conflict(format!(
                    "{workspace} is not a git worktree of this repository, so it is not removed"
                )));
            }
            // `git worktree remove --force` drops the changes and the submodules alike.
            let force = match state {
                WorktreeState::Present => guard.check(task_id, folder)?,
                _ => false,
            };
            // A terminal that runs in the folder would keep files open while git removes it.
            (self.close_terminals)(task_id);
            // The agent may have written a file between the check and its end, or the cleanup
            // script, and the trash takes the folder with no check of its own (`git worktree
            // remove` had one).
            if state == WorktreeState::Present
                && let Err(error) = self
                    .run_cleanup(&task, folder)
                    .and_then(|()| guard.check(task_id, folder))
            {
                let _ = self.tasks.stop_agents(task_id);
                return Err(error);
            }
            // A stale entry keeps git from deleting the branch or adding the worktree again.
            if state != WorktreeState::Missing {
                // After the terminals ended, so the agent writes no stage file after the copy.
                let removed = archive_stage_files(&self.data_dir, task_id, Some(&workspace))
                    .map_err(|error| WorkspaceError::Io(error.to_string()))
                    .and_then(|()| {
                        self.drop_worktree(&task, &repo_dir, folder, force)
                            .map_err(Into::into)
                    });
                if let Err(error) = removed {
                    // The agent ended with its terminal. Left running, the task would wait for it
                    // forever.
                    let _ = self.tasks.stop_agents(task_id);
                    return Err(error);
                }
            }
            if let Some(paths) = &self.trust_paths {
                untrust_workspace(&workspace, paths);
            }
            // A worktree made again at this path must not keep the old pin, refused or not.
            unpin_git_dirs(folder);

            let branch_deleted = match (&task.branch, rule) {
                // An old record may hold a main branch.
                (Some(branch), _) if self.is_main_branch(&task, branch) => false,
                (Some(branch), BranchRule::Finished) => {
                    delete_finished_branch(&repo_dir, branch, task.pr_status.as_ref())
                }
                (Some(branch), BranchRule::Force) => delete_branch_force(&repo_dir, branch),
                _ => false,
            };
            self.drop_rollback(task_id);
            self.tasks.record_workspace(
                task_id,
                WorkspaceChange {
                    workspace: None,
                    branch: if branch_deleted {
                        None
                    } else {
                        task.branch.clone()
                    },
                },
            )?;
            // Else the index of the folder stays in memory, and its blobs stay live for ever.
            self.forget_index(&workspace);
            // After the workspace is cleared: a hook of the ending agent may have moved the task
            // while git worked, and later hooks are ignored (see AgentHookService).
            Ok(RemoveWorkspaceResult {
                task: self.tasks.stop_agents(task_id)?,
                branch_deleted,
            })
        })
    }
}

/// What git ignores in the worktree and nothing else keeps. In the stage folder that is what the
/// archive leaves out.
fn lost_with(folder: &Path) -> WorkspaceResult<IgnoredFiles> {
    let mut found = ignored_files(folder, &own_paths())?;
    let left = not_archived(folder).map_err(|error| WorkspaceError::Io(error.to_string()))?;
    for name in left {
        count(&format!("{STAGE_DIR}/{name}"), &mut found);
    }
    Ok(found)
}

/// What Natamux itself writes into a worktree: the stage folder, which `lost_with` looks at on its
/// own, and the hook files of the agents.
fn own_paths() -> Vec<&'static str> {
    let hooks = WorkspaceHooks {
        claude_code: true,
        ..WorkspaceHooks::default()
    };
    let hook_files = LAUNCHABLE_AGENTS
        .into_iter()
        .filter_map(|agent| workspace_file(agent, hooks))
        .map(|file| file.path);
    std::iter::once(STAGE_DIR).chain(hook_files).collect()
}

/// Refuses a worktree with changes that are not committed (git would), before the agent and the
/// terminals of the task are ended for nothing. A status that git cannot read proves nothing, so
/// its error stops the removal too. `remove_anyway` skips it. True when submodules are checked
/// out: git refuses those too, and the status counts changes inside them, so forcing loses no
/// work git knows of. Ignored files do not count: the Remove dialogs name them (`ignored_files`).
fn clean_worktree(task_id: &str, folder: &Path) -> WorkspaceResult<bool> {
    let changes = list_changes(folder, false)?.len();
    if changes > 0 {
        let count = if changes == 1 {
            "1 change that is not committed. Commit or discard it".to_string()
        } else {
            format!("{changes} changes that are not committed. Commit or discard them")
        };
        return Err(WorkspaceError::Conflict(format!(
            "{task_id} has {count} first"
        )));
    }
    Ok(has_submodules(folder)?)
}
