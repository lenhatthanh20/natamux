use serde_json::{Value, json};

use super::*;

fn task(overrides: Value) -> Task {
    let mut base = json!({
        "id": "T-0001", "title": "Example", "state": "running", "workspace": "/work/T-0001",
        "createdAt": "2026-10-08T09:00:00.000Z", "updatedAt": "2026-10-08T09:00:00.000Z"
    });
    if let (Some(base), Value::Object(extra)) = (base.as_object_mut(), overrides) {
        base.extend(extra);
    }
    serde_json::from_value(base).unwrap()
}

/// `n` is the id and the hour it was made, so a higher `n` is newer.
fn made(n: u32, extra: Value) -> Task {
    let mut fields = json!({
        "id": format!("T-{n:04}"),
        "createdAt": format!("2026-10-08T{n:02}:00:00.000Z"),
    });
    if let (Some(fields), Value::Object(extra)) = (fields.as_object_mut(), extra) {
        fields.extend(extra);
    }
    task(fields)
}

fn sorted(mut tasks: Vec<Task>, sort: SidebarSort) -> Vec<String> {
    tasks.sort_by(|a, b| compare(a, b, sort, |task| task.state));
    tasks.into_iter().map(|task| task.id).collect()
}

#[test]
fn view_json_text_reads_back_and_unknown_text_is_newest() {
    for sort in SidebarSort::ALL {
        assert_eq!(SidebarSort::parse(Some(sort.as_str())), sort);
    }
    assert_eq!(SidebarSort::parse(None), SidebarSort::Newest);
    assert_eq!(SidebarSort::parse(Some("random")), SidebarSort::Newest);
    assert_eq!(SidebarSort::default(), SidebarSort::Newest);
}

#[test]
fn newest_and_oldest_go_by_creation_time_then_id() {
    let tasks = || {
        vec![
            made(1, json!({})),
            made(3, json!({})),
            made(2, json!({})),
            made(5, json!({"createdAt": "2026-10-08T02:00:00.000Z"})),
        ]
    };
    assert_eq!(
        sorted(tasks(), SidebarSort::Newest),
        ["T-0003", "T-0005", "T-0002", "T-0001"]
    );
    assert_eq!(
        sorted(tasks(), SidebarSort::Oldest),
        ["T-0001", "T-0002", "T-0005", "T-0003"]
    );
}

#[test]
fn label_order_is_a_to_z_with_no_labels_last_and_ties_newest_first() {
    let tasks = vec![
        made(1, json!({"labels": ["bug", "ui"]})),
        made(2, json!({"labels": ["api"]})),
        made(3, json!({"labels": []})),
        made(4, json!({"labels": ["bug"]})),
        made(5, json!({"labels": [" BUG "]})),
        made(6, json!({})),
    ];
    assert_eq!(
        sorted(tasks, SidebarSort::Label),
        ["T-0002", "T-0005", "T-0004", "T-0001", "T-0006", "T-0003"]
    );
}

#[test]
fn title_order_ignores_case_and_ties_go_newest_first() {
    let tasks = vec![
        made(1, json!({"title": "beta"})),
        made(2, json!({"title": "Alpha"})),
        made(3, json!({"title": "Beta"})),
        made(4, json!({"title": "alpha zed"})),
    ];
    assert_eq!(
        sorted(tasks, SidebarSort::Title),
        ["T-0002", "T-0004", "T-0003", "T-0001"]
    );
}

#[test]
fn state_order_puts_what_needs_the_user_first() {
    let tasks = vec![
        made(1, json!({"state": "ready"})),
        made(2, json!({"state": "running"})),
        made(3, json!({"state": "needs-input"})),
        made(4, json!({"state": "running"})),
    ];
    assert_eq!(
        sorted(tasks, SidebarSort::State),
        ["T-0003", "T-0004", "T-0002", "T-0001"]
    );
}

#[test]
fn same_key_follows_only_the_value_of_the_picked_sort() {
    let was = made(1, json!({"title": "Fix", "labels": ["bug"]}));
    let renamed = made(1, json!({"title": "Other", "labels": ["bug"]}));
    let recased = made(1, json!({"title": "FIX", "labels": ["Bug"]}));
    let labelled = made(1, json!({"title": "Fix", "labels": ["bug", "ui"]}));
    let waiting = made(
        1,
        json!({"title": "Fix", "labels": ["bug"], "state": "needs-input"}),
    );
    for sort in [SidebarSort::Newest, SidebarSort::Oldest] {
        assert!(same_key(&was, &renamed, sort));
        assert!(same_key(&was, &labelled, sort));
        assert!(same_key(&was, &waiting, sort));
    }
    assert!(!same_key(&was, &renamed, SidebarSort::Title));
    assert!(same_key(&was, &recased, SidebarSort::Title));
    assert!(same_key(&was, &labelled, SidebarSort::Title));
    assert!(!same_key(&was, &labelled, SidebarSort::Label));
    assert!(same_key(&was, &recased, SidebarSort::Label));
    assert!(same_key(&was, &waiting, SidebarSort::Label));
    assert!(!same_key(&was, &waiting, SidebarSort::State));
    assert!(same_key(&was, &renamed, SidebarSort::State));
}
