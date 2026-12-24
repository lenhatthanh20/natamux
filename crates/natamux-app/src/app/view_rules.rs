//! What the app remembers about the user's views, as pure rules (`lib/view-store/helpers.ts` and
//! `togglePin`). Reading and writing the file is `app/view_state.rs`. A remembered map keeps its
//! insertion order, so "the newest" is the last entry.

// Ported with their tests (spec D11); the details and tab rules serve screens 2 and 3.
#![cfg_attr(not(test), allow(dead_code))]

use std::borrow::Borrow;

use natamux_proto::tasks::task::{Task, TaskState};

use crate::tasks::task_changes::task_of;

/// A task id with a remembered value, oldest first.
pub type Entries<T> = Vec<(String, T)>;

// Old tasks do not need a remembered answer forever.
const MAX_REMEMBERED_DETAILS: usize = 200;
const MAX_REMEMBERED_SEEN: usize = 1000;
pub const MAX_RECENT: usize = 20;

pub use crate::app::tab_rules::{DetailsView, WorkspaceTab, details_view_for};

#[path = "seen_results.rs"]
pub mod seen_results;

#[path = "seen_order.rs"]
mod seen_order;
use seen_order::Ordered;

/// The workspaces that were opened, newest first, each once.
pub fn with_recent(current: &[String], task_id: &str) -> Vec<String> {
    std::iter::once(task_id.to_owned())
        .chain(current.iter().filter(|id| id.as_str() != task_id).cloned())
        .take(MAX_RECENT)
        .collect()
}

/// Sets one task's entry, moved to the end. The newest answers stay when there are too many.
fn with_entry<T: Clone>(
    current: &[(String, T)],
    task_id: &str,
    value: T,
    max: usize,
) -> Entries<T> {
    let mut next: Entries<T> = current
        .iter()
        .filter(|(id, _)| id != task_id)
        .cloned()
        .collect();
    next.push((task_id.to_owned(), value));
    let extra = next.len().saturating_sub(max);
    next.drain(..extra);
    next
}

pub fn with_tab(
    current: &[(String, WorkspaceTab)],
    task_id: &str,
    tab: WorkspaceTab,
) -> Entries<WorkspaceTab> {
    with_entry(current, task_id, tab, MAX_REMEMBERED_DETAILS)
}

/// The terminal each task showed last while maximized (T-0304).
pub fn with_terminal(current: &[(String, String)], task_id: &str, name: &str) -> Entries<String> {
    with_entry(current, task_id, name.to_owned(), MAX_REMEMBERED_DETAILS)
}

/// The tasks whose terminals show one at a time, full size (T-0287). The newest last; the oldest
/// go when there are too many.
pub fn with_maximized(current: &[String], task_id: &str, on: bool) -> Vec<String> {
    let mut next: Vec<String> = current
        .iter()
        .filter(|id| id.as_str() != task_id)
        .cloned()
        .collect();
    if on {
        next.push(task_id.to_owned());
    }
    let extra = next.len().saturating_sub(MAX_REMEMBERED_DETAILS);
    next.drain(..extra);
    next
}

fn find<'a, T>(entries: &'a [(String, T)], task_id: &str) -> Option<&'a T> {
    entries
        .iter()
        .find(|(id, _)| id == task_id)
        .map(|(_, value)| value)
}

/// A task is unseen when its state is not the one it had when the user last looked at it. A task
/// that was never recorded counts as seen: the first visit must not mark everything.
pub fn is_unseen(seen: &[(String, TaskState)], id: &str, state: TaskState) -> bool {
    find(seen, id).is_some_and(|recorded| *recorded != state)
}

/// Records the state the user has seen. Tasks that are recorded already keep their entry unless
/// `overwrite` is set (the user opened that task just now).
pub fn with_seen(
    current: &[(String, TaskState)],
    tasks: &[(&str, TaskState)],
    overwrite: bool,
) -> Entries<TaskState> {
    let mut next = Ordered::new(current);
    for &(id, state) in tasks {
        see(&mut next, id, state, overwrite);
    }
    next.into_entries()
}

/// `with_seen` of one task, as `with_entry` would set it.
fn see(next: &mut Ordered<TaskState>, id: &str, state: TaskState, overwrite: bool) {
    let recorded = next.get(id).copied();
    // An overwrite with the same value still moves the entry to the end, so only a task that is
    // last already can skip it.
    let in_place = recorded == Some(state) && next.last_id() == Some(id);
    if !in_place && (overwrite || recorded.is_none()) {
        next.put(id, state);
        next.trim(MAX_REMEMBERED_SEEN);
    }
}

/// The seen states after a new task list (the two `markSeen` effects of `Dashboard.tsx`). A task
/// with a workspace seen for the first time is the baseline, so nothing starts out unseen; a
/// backlog task is not recorded, or it would start unseen once it runs. The open task is being
/// looked at, so its new state is seen whatever it does. A running task counts as seen running,
/// so the next turn end shows as unseen even when the user had seen the last one.
pub fn seen_after_list<T: Borrow<Task>>(
    current: &[(String, TaskState)],
    tasks: &[T],
    open: Option<&str>,
) -> Entries<TaskState> {
    let baseline: Vec<(&str, TaskState)> = tasks
        .iter()
        .map(task_of)
        .filter(|task| task.workspace.is_some())
        .map(|task| (task.id.as_str(), task.state))
        .collect();
    // One pass over one map: a scan of the remembered list per task cost O(tasks x 1,000).
    let mut next = Ordered::new(current);
    for &(id, state) in &baseline {
        see(&mut next, id, state, false);
    }
    let running: Vec<(&str, TaskState)> = baseline
        .iter()
        .filter(|&&(id, state)| {
            state == TaskState::Running && next.get(id).is_some_and(|seen| *seen != state)
        })
        .copied()
        .collect();
    for &(id, state) in &running {
        see(&mut next, id, state, true);
    }
    let open = open.and_then(|id| tasks.iter().map(task_of).find(|task| task.id == id));
    if let Some(task) = open {
        see(&mut next, &task.id, task.state, true);
    }
    next.into_entries()
}

/// The terminal a workspace should show and focus once its terminals are read (`shellRequest`).
/// `name` None: the first agent terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShellRequest {
    pub task_id: String,
    pub name: Option<String>,
    /// The terminal takes the focus too.
    pub focus: bool,
}

/// `openChanges(taskId, 'terminal')`: another task asks for its first agent terminal; the same
/// task keeps the request it has, so a terminal row's ask is not lost.
pub fn request_on_open(
    open: Option<&str>,
    pending: Option<&ShellRequest>,
    task_id: &str,
) -> Option<ShellRequest> {
    if open == Some(task_id) {
        return pending.cloned();
    }
    Some(ShellRequest {
        task_id: task_id.to_owned(),
        name: None,
        focus: true,
    })
}

/// Pins the task, or unpins it when it is pinned.
pub fn toggle_pin(pinned: &[String], id: &str) -> Vec<String> {
    if pinned.iter().any(|item| item == id) {
        pinned
            .iter()
            .filter(|item| item.as_str() != id)
            .cloned()
            .collect()
    } else {
        pinned
            .iter()
            .cloned()
            .chain(std::iter::once(id.to_owned()))
            .collect()
    }
}

/// The saved pinned ids: strings of a JSON array; anything else is nothing pinned.
pub fn parse_pinned(raw: Option<&str>) -> Vec<String> {
    let value: serde_json::Value = serde_json::from_str(raw.unwrap_or("[]")).unwrap_or_default();
    match value {
        serde_json::Value::Array(items) => items
            .into_iter()
            .filter_map(|item| item.as_str().map(str::to_owned))
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
#[path = "view_rules_tests.rs"]
mod tests;
