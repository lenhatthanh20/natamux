//! The labels the app knows (T-0466): every label on every task, for the picker's type-ahead and
//! the label filter. There is no store of its own, so a label is gone once no task has it.

use std::borrow::Borrow;
use std::collections::{BTreeMap, BTreeSet};

use natamux_proto::tasks::task::Task;

use crate::components::label_colors::{is_neutral_label, label_key};

/// Each normalised label with the number of tasks that have it, most used first, then by name.
/// Fan-out labels (`tries-*`) are left out: the app makes them.
pub fn all_labels<T: Borrow<Task>>(tasks: &[T]) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for task in tasks {
        let task: &Task = task.borrow();
        let keys: BTreeSet<String> = task.labels.iter().map(|name| label_key(name)).collect();
        for key in keys {
            if !key.is_empty() && !is_neutral_label(&key) {
                *counts.entry(key).or_default() += 1;
            }
        }
    }
    let mut labels: Vec<(String, usize)> = counts.into_iter().collect();
    // Stable sort: equal counts keep the name order of the map.
    labels.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    labels
}

#[cfg(test)]
#[path = "task_labels_tests.rs"]
mod tests;
