//! The Remove finished workspaces confirm of a project (`ClearFinishedDialog.tsx`). The removal
//! runs one workspace after the other and ends with one summary toast
//! (`Dashboard::remove_workspaces`, rules in `remove_finished_rules.rs`). Workspaces with files
//! that are not committed are named first, then removed anyway.

use std::sync::Arc;

use gpui::Entity;
use natamux_proto::tasks::task::Task;
use ui::prelude::*;

use super::remove_dialog_rules::{
    remove_finished_description, remove_finished_label, remove_finished_title,
};
use crate::app::dashboard::Dashboard;
use crate::components::confirm::Confirm;
use crate::tasks::task_confirms::with_uncommitted;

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
    let board = dashboard.clone();
    with_uncommitted(dashboard, finished, window, cx, move |dirty, window, cx| {
        let force: Vec<String> = dirty.iter().map(|(id, _)| id.clone()).collect();
        Confirm::new(
            title,
            remove_finished_description(&repo_name, &dirty),
            remove_finished_label(!dirty.is_empty()),
            move |_, cx| {
                let (ids, force) = (ids.clone(), force.clone());
                board.update(cx, |board, cx| board.remove_workspaces(ids, force, cx));
            },
        )
        .rows(rows)
        .open(window, cx);
    });
}
