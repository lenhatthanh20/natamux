//! Pure rules of the All tasks label filter (T-0466): which tasks it keeps, the rows of its menu
//! and the text of its header chip.

use std::borrow::Borrow;
use std::collections::BTreeSet;

use natamux_proto::tasks::task::Task;

use super::task_changes::task_of;
use super::task_rules::all_labels;
use crate::components::label_colors::{is_neutral_label, label_key};

/// The labels picked in the filter menu. Empty: no filter. Not saved across restarts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LabelFilter {
    /// Normalised names (`label_key`).
    pub labels: BTreeSet<String>,
    /// Also keep the tasks without a label.
    pub no_label: bool,
}

impl LabelFilter {
    pub fn is_empty(&self) -> bool {
        self.labels.is_empty() && !self.no_label
    }

    /// OR: a task with any picked label, or without labels when `no_label` is picked.
    pub fn keeps(&self, task: &Task) -> bool {
        if self.is_empty() {
            return true;
        }
        let picked = task
            .labels
            .iter()
            .any(|name| self.labels.contains(&label_key(name)));
        picked || (self.no_label && !has_menu_label(task))
    }

    pub fn toggle(&mut self, name: &str) {
        let key = label_key(name);
        if !self.labels.remove(&key) {
            self.labels.insert(key);
        }
    }

    pub fn toggle_no_label(&mut self) {
        self.no_label = !self.no_label;
    }
}

/// A label the menu offers. Fan-out `tries-*` labels are made by the app, so a task with only
/// those counts as one without a label.
fn has_menu_label(task: &Task) -> bool {
    task.labels.iter().any(|name| {
        let key = label_key(name);
        !key.is_empty() && !is_neutral_label(&key)
    })
}

/// The label rows of the menu: every label of `tasks` with its count, then a picked label that
/// no task has any more, with 0, so it can still be unpicked.
pub fn menu_labels<T: Borrow<Task>>(tasks: &[T], active: &LabelFilter) -> Vec<(String, usize)> {
    let mut rows = all_labels(tasks);
    let gone: Vec<String> = active
        .labels
        .iter()
        .filter(|name| !rows.iter().any(|(known, _)| known == *name))
        .cloned()
        .collect();
    rows.extend(gone.into_iter().map(|name| (name, 0)));
    rows
}

/// The count of the "No label" row.
pub fn no_label_count<T: Borrow<Task>>(tasks: &[T]) -> usize {
    tasks
        .iter()
        .filter(|task| !has_menu_label(task_of(*task)))
        .count()
}

/// "Label: bug, ui" for the header chip of an active filter; None without one.
pub fn chip_text(filter: &LabelFilter) -> Option<String> {
    if filter.is_empty() {
        return None;
    }
    let mut names: Vec<&str> = filter.labels.iter().map(String::as_str).collect();
    if filter.no_label {
        names.push("no label");
    }
    Some(format!("Label: {}", names.join(", ")))
}

/// The title of the empty list when only the label filter hides every task.
pub const LABEL_MISS: &str = "No tasks have these labels";

#[cfg(test)]
#[path = "label_filter_rules_tests.rs"]
mod tests;
