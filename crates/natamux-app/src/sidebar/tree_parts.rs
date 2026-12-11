//! The parts of `TreeModel::build` after the grouping: which cards open, whose terminals are
//! read, the rows under each task and the numbers of each group.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use natamux_proto::tasks::task::Task;
use natamux_proto::terminals::list::TerminalList;

use super::{GroupInfo, TreeInput, is_finished, repo_of};
use crate::sidebar::card_rules::is_card_open;
use crate::sidebar::shell_rows::{ShellRow, shell_rows};
use crate::sidebar::workspace_groups::{RepoGroup, WorkspaceGroups};
use crate::tasks::task_changes::task_of;

/// The cards in sight: the pinned ones, then the open rows of each open group.
fn card_tasks<'a>(groups: &'a WorkspaceGroups, repo_open: &dyn Fn(&str) -> bool) -> Vec<&'a Task> {
    let mut shown: Vec<&Task> = groups.pinned.iter().map(task_of).collect();
    for group in groups
        .groups
        .iter()
        .filter(|group| repo_open(&group.repo.id))
    {
        shown.extend(group.open.iter().map(task_of));
    }
    shown
}

/// The cards that are unfolded. Only the open workspace shows what works under it, or its parent
/// when it is a subtask. A filter shows the subtasks it matched.
pub(super) fn open_cards(
    groups: &WorkspaceGroups,
    input: &TreeInput,
    filtered: bool,
    repo_open: &dyn Fn(&str) -> bool,
) -> BTreeSet<String> {
    let holds_current = |task: &Task| {
        Some(task.id.as_str()) == input.current_id
            || groups.children.get(&task.id).is_some_and(|children| {
                children
                    .iter()
                    .any(|child| filtered || Some(child.id.as_str()) == input.current_id)
            })
    };
    card_tasks(groups, repo_open)
        .into_iter()
        .filter(|task| is_card_open(input.folds, &task.id, holds_current(task)))
        .map(|task| task.id.clone())
        .collect()
}

/// The cards whose terminals are read, each once, in the order of the cards. A finished task, or
/// one without a workspace, has no terminals left.
pub(super) fn terminal_readers(
    groups: &WorkspaceGroups,
    open: &BTreeSet<String>,
    repo_open: &dyn Fn(&str) -> bool,
) -> Vec<String> {
    let mut listed: HashSet<&str> = HashSet::new();
    let mut readers = Vec::new();
    for task in card_tasks(groups, repo_open) {
        let reads = !is_finished(task)
            && task.workspace.is_some()
            && (open.contains(&task.id) || task.state.has_live_agent());
        if reads && listed.insert(task.id.as_str()) {
            readers.push(task.id.clone());
        }
    }
    readers
}

/// The rows under every task. Terminal rows come only for the tasks whose terminals are read.
pub(super) fn rows_under(
    groups: &WorkspaceGroups,
    reads_terminals: &[String],
    terminals: &BTreeMap<String, TerminalList>,
) -> BTreeMap<String, Vec<ShellRow>> {
    let reads: HashSet<&str> = reads_terminals.iter().map(String::as_str).collect();
    let every = groups
        .pinned
        .iter()
        .chain(groups.groups.iter().flat_map(|group| {
            group
                .open
                .iter()
                .chain(&group.finished)
                .chain(&group.nested)
        }));
    every
        .map(|task| {
            let list = reads
                .contains(task.id.as_str())
                .then(|| terminals.get(&task.id))
                .flatten();
            (task.id.clone(), shell_rows(task, list))
        })
        .collect()
}

/// The workspaces of each project, also the ones the filter hides.
pub(super) fn workspaces_by_repo(tasks: &[Arc<Task>]) -> HashMap<String, usize> {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for task in tasks.iter().filter(|task| task.workspace.is_some()) {
        match counts.get_mut(repo_of(task)) {
            Some(count) => *count += 1,
            None => {
                counts.insert(repo_of(task).to_owned(), 1);
            }
        }
    }
    counts
}

pub(super) fn group_info(
    group: &RepoGroup,
    input: &TreeInput,
    workspaces: usize,
    filtered: bool,
    repo_open: &dyn Fn(&str) -> bool,
    finished_shown: &dyn Fn(&str) -> bool,
) -> GroupInfo {
    let id = group.repo.id.as_str();
    let listed = group.open.len() + group.finished.len();
    let hidden = workspaces.saturating_sub(listed + group.nested.len());
    GroupInfo {
        count: group.open.len() + group.nested.len(),
        workspaces,
        hidden,
        all_hidden: filtered && listed == 0 && hidden > 0,
        gone: !input.repos.iter().any(|repo| repo.id == id),
        open: repo_open(id),
        finished_shown: finished_shown(id),
    }
}
