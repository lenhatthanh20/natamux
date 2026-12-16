use natamux_proto::tasks::task::TaskState;

use super::*;
use crate::tasks::task_attention::{count_by_state, filter_task_refs};

fn task(id: &str, labels: &[&str]) -> Task {
    Task {
        id: id.into(),
        title: format!("Fix {id}"),
        labels: labels.iter().map(|name| (*name).to_owned()).collect(),
        ..Task::default()
    }
}

fn tasks() -> Vec<Task> {
    vec![
        task("T-0001", &["bug", "terminal"]),
        task("T-0002", &["UI"]),
        task("T-0003", &["docs"]),
        task("T-0004", &[]),
        task("T-0005", &["tries-t-0004"]),
    ]
}

fn picked(names: &[&str], no_label: bool) -> LabelFilter {
    let mut filter = LabelFilter::default();
    for name in names {
        filter.toggle(name);
    }
    filter.no_label = no_label;
    filter
}

fn kept(filter: &LabelFilter) -> Vec<String> {
    let list = tasks();
    filter_task_refs(&list, None, "", filter)
        .into_iter()
        .map(|task| task.id.clone())
        .collect()
}

#[test]
fn an_empty_filter_keeps_every_task() {
    assert!(LabelFilter::default().is_empty());
    assert_eq!(kept(&LabelFilter::default()).len(), 5);
}

#[test]
fn picked_labels_keep_tasks_with_any_of_them() {
    assert_eq!(kept(&picked(&["bug", "ui"], false)), ["T-0001", "T-0002"]);
}

#[test]
fn no_label_keeps_tasks_without_a_label_and_fan_out_labels_do_not_count() {
    assert_eq!(kept(&picked(&[], true)), ["T-0004", "T-0005"]);
    assert_eq!(
        kept(&picked(&["docs"], true)),
        ["T-0003", "T-0004", "T-0005"]
    );
}

#[test]
fn toggling_a_label_twice_unpicks_it_and_names_are_normalised() {
    let mut filter = picked(&[" Bug "], false);
    assert!(filter.labels.contains("bug"));
    filter.toggle("BUG");
    assert!(filter.is_empty());
    filter.toggle_no_label();
    assert!(!filter.is_empty());
}

#[test]
fn the_filter_works_with_the_state_filter_and_the_search() {
    let mut list = tasks();
    list[1].state = TaskState::Done;
    let filter = picked(&["bug", "ui"], false);
    let found = filter_task_refs(&list, Some(TaskState::Done), "", &filter);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, "T-0002");
    assert!(filter_task_refs(&list, None, "zebra", &filter).is_empty());
}

#[test]
fn menu_counts_match_the_rows_each_label_shows() {
    let list = tasks();
    let rows = menu_labels(&list, &LabelFilter::default());
    for (name, count) in &rows {
        let shown = kept(&picked(&[name.as_str()], false));
        assert_eq!(shown.len(), *count, "{name}");
    }
    let names: Vec<&str> = rows.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["bug", "docs", "terminal", "ui"]);
    assert_eq!(no_label_count(&list), kept(&picked(&[], true)).len());
}

#[test]
fn a_picked_label_no_task_has_stays_in_the_menu_with_zero() {
    let rows = menu_labels(&tasks(), &picked(&["gone"], false));
    assert_eq!(rows.last(), Some(&("gone".to_string(), 0)));
}

#[test]
fn state_counts_under_the_filter_match_its_rows() {
    let list = tasks();
    let filter = picked(&["bug", "ui"], false);
    let found = filter_task_refs(&list, None, "", &filter);
    let total: usize = count_by_state(found.iter().copied())
        .iter()
        .map(|(_, count)| count)
        .sum();
    assert_eq!(total, 2);
}

#[test]
fn the_header_chip_names_the_picked_labels() {
    assert_eq!(chip_text(&LabelFilter::default()), None);
    assert_eq!(
        chip_text(&picked(&["ui", "bug"], false)).as_deref(),
        Some("Label: bug, ui")
    );
    assert_eq!(
        chip_text(&picked(&["bug"], true)).as_deref(),
        Some("Label: bug, no label")
    );
}
