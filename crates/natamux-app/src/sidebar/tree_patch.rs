//! The tree after a task switch or an event of one task, without the grouping (T-0438 B-S1,
//! B-S2). The grouping sorts and buckets every task; a switch changes only folds and the open
//! task, and most events change one task that keeps its place. Anything else is a full build.

use std::collections::HashMap;
use std::sync::Arc;

use natamux_proto::tasks::task::Task;

use super::{TreeInput, TreeModel};
use crate::sidebar::sidebar_sort::{SidebarSort, same_key};
use crate::sidebar::workspace_groups::WorkspaceGroups;
use crate::tasks::label_filter_rules::LabelFilter;
use crate::tasks::task_attention::filter_task_refs;

impl TreeModel {
    /// The tree for `input`, made from this one when the grouping cannot have changed: the same
    /// projects, filter, pins and held task, and the same tasks but at most one, which keeps its
    /// place. None: run `build`.
    pub fn patch(&self, input: &TreeInput) -> Option<TreeModel> {
        let kept = &self.kept;
        let held = kept.held.as_deref();
        let hold_moved = held != input.held_id
            && !(holds_nothing(held, input) && holds_nothing(input.held_id, input));
        if hold_moved
            || kept.filter != input.filter
            || kept.pinned.as_slice() != input.pinned
            || kept.repos.as_slice() != input.repos
            || kept.sort != input.sort
        {
            return None;
        }
        let groups = patched_groups(&self.groups, &kept.tasks, input)?;
        Some(TreeModel::from_groups(
            input,
            groups,
            self.workspaces.clone(),
        ))
    }
}

/// A held task keeps its place only once it finished: before that it sits where it would anyway.
/// A switch moves the hold from one open task to another, which changes nothing.
fn holds_nothing(held: Option<&str>, input: &TreeInput) -> bool {
    held.is_none_or(|id| {
        let mut tasks = input.tasks.iter().filter(|task| task.id == id);
        tasks.all(|task| !task.state.is_finished())
    })
}

/// The groups with the one changed task put in place of the old one. None when more than one
/// task changed, or the one that did may sit somewhere else now.
fn patched_groups(
    groups: &WorkspaceGroups,
    old: &[Arc<Task>],
    input: &TreeInput,
) -> Option<WorkspaceGroups> {
    match diff(old, input.tasks) {
        Diff::Same => Some(groups.clone()),
        Diff::One(was, now) if keeps_place(was, now, input.filter, input.sort) => {
            let mut groups = groups.clone();
            swap_task(&mut groups, was, now);
            Some(groups)
        }
        Diff::One(..) | Diff::Other => None,
    }
}

enum Diff<'a> {
    Same,
    /// One task is another pointer: the old one, then the new one.
    One(&'a Arc<Task>, &'a Arc<Task>),
    Other,
}

/// Which tasks are other pointers now. The grouping sorts the tasks, so their order in the list
/// counts only while an id shows twice.
fn diff<'a>(old: &'a [Arc<Task>], new: &'a [Arc<Task>]) -> Diff<'a> {
    if old.len() != new.len() {
        return Diff::Other;
    }
    let mut changed = old
        .iter()
        .zip(new)
        .filter(|(was, now)| !Arc::ptr_eq(was, now));
    let Some((was, now)) = changed.next() else {
        return Diff::Same;
    };
    if changed.next().is_none() {
        return Diff::One(was, now);
    }
    // The feed moves a task that changed to its new place in the list: match by id.
    diff_by_id(old, new)
}

fn diff_by_id<'a>(old: &'a [Arc<Task>], new: &'a [Arc<Task>]) -> Diff<'a> {
    let mut held: HashMap<&str, &Arc<Task>> = HashMap::with_capacity(old.len());
    for task in old {
        if held.insert(task.id.as_str(), task).is_some() {
            return Diff::Other;
        }
    }
    let mut found = None;
    for now in new {
        // Each id once: the new list is the old one in another order.
        let Some(was) = held.remove(now.id.as_str()) else {
            return Diff::Other;
        };
        if Arc::ptr_eq(was, now) {
            continue;
        }
        if found.is_some() {
            return Diff::Other;
        }
        found = Some((was, now));
    }
    match found {
        Some((was, now)) => Diff::One(was, now),
        None => Diff::Same,
    }
}

/// What the grouping reads of a task: its project, parent, pin (by id), workspace, age, whether it
/// finished, whether the filter matches it, and its value under the sort.
fn keeps_place(was: &Task, now: &Task, filter: &str, sort: SidebarSort) -> bool {
    was.id == now.id
        && was.repo == now.repo
        && was.parent_id == now.parent_id
        && was.workspace.is_some() == now.workspace.is_some()
        && was.created_at == now.created_at
        && was.state.is_finished() == now.state.is_finished()
        && matches(was, filter) == matches(now, filter)
        && same_key(was, now, sort)
}

fn matches(task: &Task, filter: &str) -> bool {
    let no_labels = LabelFilter::default();
    let found = filter_task_refs(std::slice::from_ref(task), None, filter, &no_labels);
    filter.trim().is_empty() || !found.is_empty()
}

/// Puts `now` wherever the groups hold `was`.
fn swap_task(groups: &mut WorkspaceGroups, was: &Arc<Task>, now: &Arc<Task>) {
    let put = |list: &mut Vec<Arc<Task>>| {
        for task in list.iter_mut().filter(|task| Arc::ptr_eq(task, was)) {
            *task = Arc::clone(now);
        }
    };
    put(&mut groups.pinned);
    for group in &mut groups.groups {
        put(&mut group.open);
        put(&mut group.finished);
        put(&mut group.nested);
    }
    for list in groups.children.values_mut() {
        put(list);
    }
}

#[cfg(test)]
#[path = "tree_patch_tests.rs"]
mod tests;
