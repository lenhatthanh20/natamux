//! The sidebar tree as lines on screen, worked out from the dashboard data with no gpui
//! (`WorkspaceList.tsx`): the groups, which task is open, the rows under it, which tasks have their
//! terminals read, and the keyboard entries. The tree view draws the lines in order.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use natamux_proto::projects::repo::Repo;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_proto::terminals::list::TerminalList;

use crate::sidebar::shell_rows::ShellRow;
use crate::sidebar::sidebar_sort::SidebarSort;
use crate::sidebar::sidebar_tree::{RowTier, is_fold_open, row_tier, with_parents};
use crate::sidebar::tree_entries::{Entry, TreeSource, tree_entries};
use crate::sidebar::workspace_groups::{
    DEFAULT_REPO_ID, RepoGroup, RepoRef, WorkspaceGroups, next_hint_change_ms, workspace_groups_of,
};
use crate::tasks::label_filter_rules::LabelFilter;
use crate::tasks::task_attention::{Attention, filter_task_refs, next_row_change_ms};
use crate::tasks::task_changes::task_of;

// How often `next_label_change_ms` ran on this thread, for the tests of the clock.
#[cfg(test)]
thread_local! {
    pub static NEXT_LABEL_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// What the tree reads from the dashboard and the saved view.
pub struct TreeInput<'a> {
    pub repos: &'a [Repo],
    /// Every task, shared with the dashboard: the filter is applied here.
    pub tasks: &'a [Arc<Task>],
    pub filter: &'a str,
    /// The task open in main.
    pub current_id: Option<&'a str>,
    /// A task that finished while it was open keeps its place (`workspace_groups::Hold`).
    pub held_id: Option<&'a str>,
    /// Its last open state, which it sorts by under State.
    pub held_state: Option<TaskState>,
    pub pinned: &'a [String],
    /// The order of the open rows of each project (`view.json` `sidebarSort`).
    pub sort: SidebarSort,
    pub folds: &'a [(String, bool)],
    pub terminals: &'a BTreeMap<String, TerminalList>,
}

/// The numbers and flags of one project group.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GroupInfo {
    /// The badge: open workspaces, with their subtasks.
    pub count: usize,
    /// Every workspace of the project, also the ones the filter hides.
    pub workspaces: usize,
    /// Workspaces the filter hides.
    pub hidden: usize,
    /// The filter hides every workspace of the group: "No matches in <project> (N hidden)".
    pub all_hidden: bool,
    /// The daemon no longer has the project; it takes no new tasks.
    pub gone: bool,
    pub open: bool,
    pub finished_shown: bool,
}

/// How a task line is drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum TaskLook {
    /// A closed card (also a nested waiting subtask card under a closed parent).
    Closed,
    /// An open card: its terminal rows and its subtasks, drawn inside it.
    Open {
        rows: Vec<ShellRow>,
        children: Vec<Arc<Task>>,
    },
    /// A one-line row under "N finished".
    Finished,
}

/// One line of the tree, in the order they are shown. `group` is the index of the project card
/// the line sits in; pinned lines sit in none. A task line shares its task with the dashboard, so
/// a line of a task that did not change is found equal by the address of the task.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    PinnedHeader {
        count: usize,
    },
    GroupHeader {
        group: usize,
    },
    Task {
        task: Arc<Task>,
        group: Option<usize>,
        /// Under its parent, behind the guide line.
        nested: bool,
        /// A pinned row names its project.
        pinned_row: bool,
        look: TaskLook,
    },
    /// "No workspaces. Start a task"
    NoWorkspaces {
        group: usize,
    },
    /// "No matches in <project> (N hidden)"
    NoMatches {
        group: usize,
    },
    /// "N finished"
    Finished {
        group: usize,
    },
}

impl Line {
    /// The key of a line the keyboard can reach, as the entries name it.
    pub fn key(&self, groups: &[RepoGroup]) -> Option<String> {
        let repo = |group: &usize| groups.get(*group).map(|group| group.repo.id.as_str());
        match self {
            Line::GroupHeader { group } => repo(group).map(|id| format!("repo:{id}")),
            Line::Task { task, .. } => Some(format!("task:{}", task.id)),
            Line::Finished { group } => repo(group).map(|id| format!("finished:{id}")),
            _ => None,
        }
    }

    /// The project group a line belongs to; the pinned header and pinned rows have none.
    #[cfg(test)]
    pub fn group(&self) -> Option<usize> {
        match self {
            Line::PinnedHeader { .. } => None,
            Line::GroupHeader { group }
            | Line::NoWorkspaces { group }
            | Line::NoMatches { group }
            | Line::Finished { group } => Some(*group),
            Line::Task { group, .. } => *group,
        }
    }
}

pub struct TreeModel {
    pub groups: WorkspaceGroups,
    pub infos: Vec<GroupInfo>,
    #[cfg_attr(not(test), allow(dead_code))]
    pub filtered: bool,
    /// The rows under each task.
    rows: BTreeMap<String, Vec<ShellRow>>,
    open: BTreeSet<String>,
    pub entries: Vec<Entry>,
    pub lines: Vec<Line>,
    /// The tasks whose terminals are read: their agents work or wait, or their card is open.
    pub reads_terminals: Vec<String>,
    /// The workspaces of each project, also the ones the filter hides.
    workspaces: HashMap<String, usize>,
    /// What the groups were made from, for `patch` (`tree_patch.rs`).
    kept: Kept,
    /// The first line and the first entry of each key: a key move looks up, not scans.
    line_index: HashMap<String, usize>,
    entry_index: HashMap<String, usize>,
}

/// The inputs of the grouping, kept so the next change can tell whether it may skip it.
struct Kept {
    repos: Vec<Repo>,
    tasks: Vec<Arc<Task>>,
    filter: String,
    held: Option<String>,
    pinned: Vec<String>,
    sort: SidebarSort,
}

impl Kept {
    fn of(input: &TreeInput) -> Kept {
        Kept {
            repos: input.repos.to_vec(),
            tasks: input.tasks.to_vec(),
            filter: input.filter.to_owned(),
            held: input.held_id.map(str::to_owned),
            pinned: input.pinned.to_vec(),
            sort: input.sort,
        }
    }
}

fn is_finished(task: &Task) -> bool {
    matches!(task.state, TaskState::Done | TaskState::Cancelled)
}

fn repo_of(task: &Task) -> &str {
    task.repo.as_deref().unwrap_or(DEFAULT_REPO_ID)
}

impl TreeModel {
    pub fn build(input: &TreeInput) -> TreeModel {
        let filtered = !input.filter.trim().is_empty();
        // Borrowed: the tasks that end up in a group are shared, not copied.
        let searched: Vec<&Arc<Task>> = if filtered {
            filter_task_refs(input.tasks, None, input.filter, &LabelFilter::default())
        } else {
            input.tasks.iter().collect()
        };
        let repos: Vec<RepoRef> = input
            .repos
            .iter()
            .map(|repo| RepoRef {
                id: repo.id.clone(),
                name: repo.name.clone(),
            })
            .collect();
        let groups = workspace_groups_of(
            &repos,
            &with_parents(&searched, input.tasks),
            input.pinned,
            input.held_id,
            input.held_state,
            input.sort,
        );
        TreeModel::from_groups(input, groups, workspaces_by_repo(input.tasks))
    }

    /// Everything after the grouping: the open cards, the rows, the group numbers, the entries
    /// and the lines. A patch keeps the groups and runs only this.
    fn from_groups(
        input: &TreeInput,
        groups: WorkspaceGroups,
        workspaces: HashMap<String, usize>,
    ) -> TreeModel {
        let filtered = !input.filter.trim().is_empty();
        let repo_open = |id: &str| is_fold_open(input.folds, &format!("repo:{id}"), true);
        let finished_shown = |id: &str| is_fold_open(input.folds, &format!("finished:{id}"), false);
        let open = open_cards(&groups, input, filtered, &repo_open);
        let reads_terminals = terminal_readers(&groups, &open, &repo_open);
        let rows = rows_under(&groups, &reads_terminals, input.terminals);
        let infos = groups
            .groups
            .iter()
            .map(|group| {
                let count = workspaces.get(&group.repo.id).copied().unwrap_or(0);
                group_info(group, input, count, filtered, &repo_open, &finished_shown)
            })
            .collect();
        let mut model = TreeModel {
            groups,
            infos,
            filtered,
            rows,
            open,
            entries: Vec::new(),
            lines: Vec::new(),
            reads_terminals,
            workspaces,
            kept: Kept::of(input),
            line_index: HashMap::new(),
            entry_index: HashMap::new(),
        };
        model.entries = model.make_entries(&repo_open, &finished_shown);
        model.lines = model.make_lines();
        (model.line_index, model.entry_index) = model.make_index();
        model
    }

    /// The first line and the first entry of each key.
    fn make_index(&self) -> (HashMap<String, usize>, HashMap<String, usize>) {
        let groups = &self.groups.groups;
        let mut lines = HashMap::with_capacity(self.lines.len());
        for (at, line) in self.lines.iter().enumerate() {
            if let Some(key) = line.key(groups) {
                lines.entry(key).or_insert(at);
            }
        }
        let mut entries = HashMap::with_capacity(self.entries.len());
        for (at, entry) in self.entries.iter().enumerate() {
            entries.entry(entry.key.clone()).or_insert(at);
        }
        (lines, entries)
    }

    /// Where the entry of `key` is among the entries.
    pub fn entry_position(&self, key: &str) -> Option<usize> {
        self.entry_index.get(key).copied()
    }

    pub fn rows_of(&self, task_id: &str) -> &[ShellRow] {
        self.rows.get(task_id).map_or(&[], Vec::as_slice)
    }

    /// The card is unfolded and shows the rows and subtasks under it.
    pub fn is_open(&self, task_id: &str) -> bool {
        self.open.contains(task_id)
    }

    /// The line that shows `key`: its own line, or the card line of its parent entry (a terminal
    /// row or a subtask inside an open card).
    pub fn line_of(&self, key: &str) -> Option<usize> {
        self.line_index.get(key).copied().or_else(|| {
            let entry = self.entries.get(self.entry_position(key)?)?;
            self.line_index.get(entry.parent.as_deref()?).copied()
        })
    }

    /// A folded row still shows the subtasks that wait on the user: no other part of the sidebar
    /// does.
    pub fn waiting_children(&self, task_id: &str) -> Vec<Arc<Task>> {
        self.groups
            .children
            .get(task_id)
            .map(|children| {
                children
                    .iter()
                    .filter(|child| row_tier(child.state) == RowTier::Attention)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The wait until a label of the tree changes by the clock alone: the age or the quiet mark of
    /// a task row, or the hint of a folded group. None with nothing to follow.
    pub fn next_label_change_ms(&self, at: impl Into<Attention>) -> Option<i64> {
        #[cfg(test)]
        NEXT_LABEL_CALLS.with(|calls| calls.set(calls.get() + 1));
        let at = at.into();
        let rows = self.lines.iter().flat_map(|line| match line {
            Line::Task { task, look, .. } => {
                let inside: &[Arc<Task>] = match look {
                    TaskLook::Open { children, .. } => children,
                    _ => &[],
                };
                std::iter::once(task)
                    .chain(inside)
                    .map(task_of)
                    .collect::<Vec<&Task>>()
            }
            _ => Vec::<&Task>::new(),
        });
        let folded = self
            .groups
            .groups
            .iter()
            .zip(&self.infos)
            .filter(|(_, info)| !info.open)
            .filter_map(|(group, _)| next_hint_change_ms(group, at));
        next_row_change_ms(rows, at).into_iter().chain(folded).min()
    }

    fn make_entries(
        &self,
        repo_open: &dyn Fn(&str) -> bool,
        finished_shown: &dyn Fn(&str) -> bool,
    ) -> Vec<Entry> {
        tree_entries(&TreeSource {
            pinned: &self.groups.pinned,
            groups: &self.groups.groups,
            children: &self.groups.children,
            repo_open,
            finished_shown,
            task_open: &|task: &Task| self.is_open(&task.id),
            rows_of: &|task: &Task| self.rows_of(&task.id).to_vec(),
            waiting_children: &|task: &Task| self.waiting_children(&task.id),
        })
    }

    fn push_task(
        &self,
        lines: &mut Vec<Line>,
        task: &Arc<Task>,
        group: Option<usize>,
        pinned: bool,
    ) {
        let open = self.is_open(&task.id);
        let look = if open {
            let children = self.groups.children.get(&task.id);
            TaskLook::Open {
                rows: self.rows_of(&task.id).to_vec(),
                children: children.cloned().unwrap_or_default(),
            }
        } else {
            TaskLook::Closed
        };
        lines.push(Line::Task {
            task: Arc::clone(task),
            group,
            nested: false,
            pinned_row: pinned,
            look,
        });
        if !open {
            // A closed card still shows the subtasks that wait on the user.
            let waiting = self.waiting_children(&task.id);
            lines.extend(waiting.into_iter().map(|child| Line::Task {
                task: child,
                group,
                nested: true,
                pinned_row: false,
                look: TaskLook::Closed,
            }));
        }
    }

    fn make_lines(&self) -> Vec<Line> {
        let mut lines = Vec::new();
        if !self.groups.pinned.is_empty() {
            lines.push(Line::PinnedHeader {
                count: self.groups.pinned.len(),
            });
            for task in &self.groups.pinned {
                self.push_task(&mut lines, task, None, true);
            }
        }
        for (index, (group, info)) in self.groups.groups.iter().zip(&self.infos).enumerate() {
            lines.push(Line::GroupHeader { group: index });
            if !info.open {
                continue;
            }
            for task in &group.open {
                self.push_task(&mut lines, task, Some(index), false);
            }
            if group.open.is_empty() && !info.all_hidden {
                lines.push(Line::NoWorkspaces { group: index });
            }
            if info.all_hidden {
                lines.push(Line::NoMatches { group: index });
            }
            if !group.finished.is_empty() {
                lines.push(Line::Finished { group: index });
                if info.finished_shown {
                    for task in &group.finished {
                        lines.push(Line::Task {
                            task: Arc::clone(task),
                            group: Some(index),
                            nested: false,
                            pinned_row: false,
                            look: TaskLook::Finished,
                        });
                    }
                }
            }
        }
        lines
    }
}

#[path = "tree_parts.rs"]
mod parts;
use parts::{group_info, open_cards, rows_under, terminal_readers, workspaces_by_repo};

#[path = "tree_patch.rs"]
mod patch;

#[cfg(test)]
#[path = "tree_model_tests.rs"]
mod tests;
