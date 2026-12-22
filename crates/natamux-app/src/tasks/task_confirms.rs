//! The Delete task and Cancel task confirms of the row menus (`TaskTable.tsx`, `WorkspaceRow.tsx`),
//! and the board's Delete all done or cancelled (`TaskBoard.tsx`).

use std::borrow::Borrow;

use gpui::Entity;
use natamux_proto::tasks::task::{Task, TaskState};
use ui::prelude::*;

use super::subtask_rules::keeps_working_text;
use super::task_rules::{actions_for, cancel_task_description, delete_task_description};
use super::task_view_rules::{
    DELETE_CHECKOUT_TASK, delete_all_description, delete_all_label, delete_all_title, worktree_ids,
};
use crate::app::dashboard::Dashboard;
use crate::app::source::read_uncommitted;
use crate::components::confirm::{Confirm, ConfirmDialog};

/// Asks before the task, its notes, its history and its worktree are deleted. The confirm and its
/// one button work at once (T-0307, T-0337) and always discard the files of the worktree that are
/// not committed (T-0411): an early click was refused by the daemon. Their count is read
/// meanwhile, and only the text names it.
pub fn confirm_delete_task(
    dashboard: &Entity<Dashboard>,
    task: &Task,
    window: &mut Window,
    cx: &mut App,
) {
    open_confirm_delete_task(dashboard, task, window, cx);
}

pub(crate) fn open_confirm_delete_task(
    dashboard: &Entity<Dashboard>,
    task: &Task,
    window: &mut Window,
    cx: &mut App,
) -> Entity<ConfirmDialog> {
    let title = format!("Delete {}?", task.id);
    // A main checkout task is only detached: its changes stay, so none are read, named or forced.
    if task.main_checkout == Some(true) {
        let run = delete_run(dashboard, &task.id, false);
        return Confirm::new(title, DELETE_CHECKOUT_TASK, "Delete task", run).open_view(window, cx);
    }
    let worktree = task.workspace.is_some();
    let description = delete_task_description(worktree.then_some(0));
    let run = delete_run(dashboard, &task.id, worktree);
    let dialog = Confirm::new(title, description, "Delete task", run).open_view(window, cx);
    let Some(source) = dashboard.read(cx).source().cloned().filter(|_| worktree) else {
        return dialog;
    };
    let changes = source.list_changes(&task.id);
    let weak = dialog.downgrade();
    cx.spawn(async move |cx| {
        // A failed read counts as none read: the general warning stays.
        let count = changes.await.map_or(0, |files| files.len());
        // Closed before the read ended: nothing to update.
        weak.update(cx, |dialog, cx| {
            dialog.resolve(delete_task_description(Some(count)), cx);
        })
        .ok();
    })
    .detach();
    dialog
}

/// The action of the Delete task confirm.
fn delete_run(
    dashboard: &Entity<Dashboard>,
    id: &str,
    force: bool,
) -> impl Fn(&mut Window, &mut App) + 'static {
    let dashboard = dashboard.clone();
    let task_id = id.to_string();
    move |_: &mut Window, cx: &mut App| {
        dashboard.update(cx, |dashboard, cx| {
            dashboard.delete_task(&task_id, force, cx);
        });
    }
}

/// Asks before the task is cancelled. Does nothing for a state that has no Cancel.
pub fn confirm_cancel_task(
    dashboard: &Entity<Dashboard>,
    task: &Task,
    window: &mut Window,
    cx: &mut App,
) {
    open_confirm_cancel_task(dashboard, task, window, cx);
}

pub(crate) fn open_confirm_cancel_task(
    dashboard: &Entity<Dashboard>,
    task: &Task,
    window: &mut Window,
    cx: &mut App,
) -> Option<Entity<ConfirmDialog>> {
    let cancel = actions_for(task.state)
        .into_iter()
        .find(|action| action.confirm)?;
    let subtasks = keeps_working_text(&task.id, &dashboard.read(cx).data.tasks);
    let dashboard = dashboard.clone();
    let id = task.id.clone();
    let dialog = Confirm::new(
        format!("Cancel {}?", task.id),
        cancel_task_description(task.workspace.is_some(), subtasks),
        "Cancel task",
        move |_, cx| {
            dashboard.update(cx, |dashboard, cx| {
                dashboard.send_event(&id, cancel.event_type, cx).detach()
            });
        },
    )
    .cancel_label("Keep working")
    .open_view(window, cx);
    Some(dialog)
}

/// Reads the files that are not committed of the `tasks` with a worktree, then calls `open`
/// with (task id, file count) of those that have any. A bulk confirm names them, and only those
/// are then forced.
pub fn with_uncommitted<T: Borrow<Task>>(
    dashboard: &Entity<Dashboard>,
    tasks: &[T],
    window: &mut Window,
    cx: &mut App,
    open: impl FnOnce(Vec<(String, usize)>, &mut Window, &mut App) + 'static,
) {
    let Some(source) = dashboard.read(cx).source().cloned() else {
        open(Vec::new(), window, cx);
        return;
    };
    let reads = read_uncommitted(&source, &worktree_ids(tasks));
    let main = window.window_handle();
    cx.spawn(async move |cx| {
        let dirty = reads.await;
        main.update(cx, |_, window, cx| open(dirty, window, cx))
            .ok();
    })
    .detach();
}

/// The board's Delete all: the tasks shown in the column when it was clicked, one after the
/// other, then one summary toast.
pub fn confirm_delete_all(
    dashboard: &Entity<Dashboard>,
    state: TaskState,
    tasks: &[Task],
    window: &mut Window,
    cx: &mut App,
) {
    let board = dashboard.clone();
    let ids: Vec<String> = tasks.iter().map(|task| task.id.clone()).collect();
    let rows: Vec<(SharedString, SharedString)> = tasks
        .iter()
        .map(|task| (task.id.clone().into(), task.title.clone().into()))
        .collect();
    let title = delete_all_title(state, tasks.len());
    with_uncommitted(dashboard, tasks, window, cx, move |dirty, window, cx| {
        let force: Vec<String> = dirty.iter().map(|(id, _)| id.clone()).collect();
        Confirm::new(
            title,
            delete_all_description(&dirty),
            delete_all_label(!dirty.is_empty()),
            move |_, cx| {
                let (ids, force) = (ids.clone(), force.clone());
                board.update(cx, |board, cx| board.delete_tasks(ids, force, cx));
            },
        )
        .rows(rows)
        .open(window, cx);
    });
}

/// Keep this try (`CompareTries.tsx`): the other tries that are not finished are cancelled.
pub fn confirm_keep_try(
    dashboard: &Entity<Dashboard>,
    kept: &Task,
    others: Vec<String>,
    window: &mut Window,
    cx: &mut App,
) {
    let dashboard = dashboard.clone();
    Confirm::new(
        format!("Keep {}?", kept.id),
        "The other tries that are not finished are cancelled. Their workspaces and branches are kept.",
        "Keep this try, cancel the others",
        move |_, cx| {
            let others = others.clone();
            dashboard.update(cx, |dashboard, cx| dashboard.keep_try(others, cx));
        },
    )
    .open(window, cx);
}

#[cfg(test)]
#[path = "task_confirms_tests.rs"]
mod tests;
