//! The Remove finished workspaces confirm of a project (`ClearFinishedDialog.tsx`). The removal
//! runs one workspace after the other and ends with one summary toast
//! (`Dashboard::remove_workspaces`, rules in `remove_finished_rules.rs`). Workspaces with files
//! that are not committed are named first, then removed anyway. The files git ignores are read
//! while the confirm is open.

use std::sync::Arc;

use gpui::Entity;
use natamux_proto::tasks::task::Task;
use ui::prelude::*;

use super::remove_dialog_rules::{
    ignored_sentence, remove_finished_description, remove_finished_label, remove_finished_title,
};
use crate::app::dashboard::Dashboard;
use crate::components::confirm::Confirm;
use crate::tasks::task_confirms::with_uncommitted;
use crate::tasks::task_view_rules::worktree_ids;

/// Asks before the workspaces of `finished` are removed: the tasks the sidebar shows as
/// "N finished" in the project, so the ones its filter hides stay (M527). Does nothing when there
/// are none. It reads their files that are not committed first, names them, and removes those
/// anyway.
pub fn open(
    dashboard: &Entity<Dashboard>,
    repo_name: String,
    finished: &[Arc<Task>],
    window: &mut Window,
    cx: &mut App,
) {
    if finished.is_empty() {
        return;
    }
    let ids: Vec<String> = finished.iter().map(|task| task.id.clone()).collect();
    let rows: Vec<(SharedString, SharedString)> = finished
        .iter()
        .map(|task| (task.id.clone().into(), task.title.clone().into()))
        .collect();
    let title = remove_finished_title(ids.len());
    let worktrees = worktree_ids(finished);
    let board = dashboard.clone();
    with_uncommitted(dashboard, finished, window, cx, move |dirty, window, cx| {
        let force: Vec<String> = dirty.iter().map(|(id, _)| id.clone()).collect();
        let description = remove_finished_description(&repo_name, &dirty);
        let source = board.read(cx).source().cloned();
        let dialog = Confirm::new(
            title,
            description.clone(),
            remove_finished_label(!dirty.is_empty()),
            move |_, cx| {
                let (ids, force) = (ids.clone(), force.clone());
                board.update(cx, |board, cx| board.remove_workspaces(ids, force, cx));
            },
        )
        .rows(rows)
        .open_view(window, cx)
        .downgrade();
        let Some(source) = source else {
            return;
        };
        let reads = source.ignored_files_of(&worktrees);
        cx.spawn(async move |cx| {
            if let Some(text) = ignored_sentence(&reads.await) {
                // Closed before the read ended: nothing to update.
                dialog
                    .update(cx, |dialog, cx| {
                        dialog.resolve(format!("{description} {text}"), cx);
                    })
                    .ok();
            }
        })
        .detach();
    });
}
