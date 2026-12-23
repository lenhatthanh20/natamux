//! Removes the workspaces of merged tasks (`removeMergedWorkspacesDays`): at start and every 24 h,
//! a done task whose pull request GitHub called merged, and that did not change for N days, loses
//! its worktree through `remove_unattended`. The task, its stage files and its history stay. A
//! workspace with anything to lose or with an open terminal is kept and logged. 0 (the default)
//! removes nothing.

use std::path::Path;
use std::sync::Arc;

use natamux_core::privacy::redact::redact_text;
use natamux_core::security::data_in;
use natamux_proto::tasks::task::{PullRequestStatus, Task, TaskState};

use crate::http::server::AppState;
use crate::privacy::audit;
use crate::privacy::retention::{self, every_day, has_unique_commits, now_ms};
use crate::workspaces::errors::{WorkspaceError, WorkspaceResult};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MergedReport {
    pub removed: Vec<String>,
    /// The task and why its workspace stays.
    pub kept: Vec<(String, String)>,
}

fn merged(task: &Task) -> Option<&PullRequestStatus> {
    let status = task.pr_status.as_ref()?;
    let ours = task.state == TaskState::Done && task.main_checkout != Some(true);
    (ours && status.state == "merged").then_some(status)
}

fn is_due(task: &Task, now_ms: i64, days: u32) -> bool {
    let folder = task.workspace.as_deref().map(Path::new);
    retention::is_due(task, now_ms, days)
        && merged(task).is_some()
        && folder.is_some_and(Path::is_dir)
}

/// The newest commit of a merged pull request, which GitHub keeps after the branch is deleted
/// there. A squash merge leaves the commits of the branch on no other ref. None for a text that
/// is no commit id: it goes to git as an argument.
fn merged_head(status: &PullRequestStatus) -> Option<&str> {
    let head = status.head.as_deref()?;
    let is_id = !head.is_empty() && head.bytes().all(|byte| byte.is_ascii_hexdigit());
    is_id.then_some(head)
}

/// What `remove` does not look at. The task is read again: a person may have reopened it.
fn check(state: &AppState, id: &str) -> WorkspaceResult<()> {
    let refuse = |why: &str| Err(WorkspaceError::Conflict(format!("{id} {why}")));
    let task = state.tasks.get_task(id)?;
    let Some(status) = merged(&task) else {
        return refuse("is no longer done with a merged pull request");
    };
    let only_here = has_unique_commits(state, &task, None)
        && merged_head(status).is_none_or(|head| has_unique_commits(state, &task, Some(head)));
    if only_here {
        return refuse("has commits that only its branch holds");
    }
    // Last, right before the removal. The shells of a task end when it is done, so an open one is
    // a person's, or runs a program such as a dev server.
    if !state.terminals.list(id).is_empty() {
        return refuse("has an open terminal");
    }
    Ok(())
}

/// One run. Safe to run again: a task without a workspace is not due.
pub fn run_once(state: &AppState, days: u32, now_ms: i64) -> MergedReport {
    let mut report = MergedReport::default();
    let tasks = state.tasks.list_tasks(None).unwrap_or_default();
    for task in tasks.iter().filter(|task| is_due(task, now_ms, days)) {
        let id = task.id.clone();
        let removed = state
            .workspaces
            .remove_unattended(&id, &|| check(state, &id));
        let result = if removed.is_ok() { "ok" } else { "refused" };
        audit::write(&state.data_dir, "workspace.auto-remove", &id, result);
        match removed {
            Ok(_) => report.removed.push(id),
            Err(error) => report.kept.push((id, error.to_string())),
        }
    }
    report
}

/// Only the first line of the reason: the output of a cleanup script follows it, and a support
/// bundle holds this log.
fn kept_line(id: &str, reason: &str) -> String {
    let reason = redact_text(reason.lines().next().unwrap_or_default());
    format!("Kept the workspace of {id}, whose pull request is merged: {reason}")
}

pub fn start(state: &Arc<AppState>) {
    every_day(state, "remove-merged", |state| {
        let days = data_in(&state.data_dir).remove_merged_days;
        let report = run_once(state, days, now_ms());
        for id in &report.removed {
            eprintln!("Removed the workspace of {id}: merged and not changed for {days} days.");
        }
        for (id, reason) in &report.kept {
            eprintln!("{}", kept_line(id, reason));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_line_of_a_kept_workspace_leaves_out_the_output_of_the_script() {
        let refused = "The cleanup script of T-0001 failed with exit code 3. The workspace stays \
                       for now.\n/Users/me/secret-host.test\nno docker";
        assert_eq!(
            kept_line("T-0001", refused),
            "Kept the workspace of T-0001, whose pull request is merged: The cleanup script of \
             T-0001 failed with exit code 3. The workspace stays for now."
        );
    }
}
