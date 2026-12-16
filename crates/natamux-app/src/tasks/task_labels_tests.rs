use std::sync::Arc;

use super::*;

fn task(labels: &[&str]) -> Task {
    Task {
        labels: labels.iter().map(|name| (*name).to_owned()).collect(),
        ..Task::default()
    }
}

fn owned(pairs: &[(&str, usize)]) -> Vec<(String, usize)> {
    pairs
        .iter()
        .map(|(name, count)| ((*name).to_owned(), *count))
        .collect()
}

#[test]
fn labels_are_counted_once_per_task_most_used_first() {
    let tasks = [
        task(&["ui", "Bug"]),
        task(&["bug", " BUG "]),
        task(&["docs", "bug"]),
        task(&[]),
    ];
    let expected = owned(&[("bug", 3), ("docs", 1), ("ui", 1)]);
    assert_eq!(all_labels(&tasks), expected);
}

#[test]
fn fan_out_and_empty_labels_are_left_out() {
    let tasks = [task(&["tries-2", "  ", "implement"])];
    assert_eq!(all_labels(&tasks), owned(&[("implement", 1)]));
}

#[test]
fn the_dashboard_s_shared_tasks_work_too() {
    let tasks = [Arc::new(task(&["review"])), Arc::new(task(&["review"]))];
    assert_eq!(all_labels(&tasks), owned(&[("review", 2)]));
}
