use super::*;

fn task(id: &str, title: &str, state: TaskState) -> Task {
    Task {
        id: id.into(),
        title: title.into(),
        state,
        ..Task::default()
    }
}

fn tasks() -> Vec<Task> {
    let mut list = vec![
        task("T-0001", "beta", TaskState::Done),
        task("T-0002", "Alpha", TaskState::Running),
        task("T-0010", "gamma", TaskState::Running),
        task("T-0003", "delta", TaskState::NeedsInput),
        task("T-0004", "eps", TaskState::Review),
        task("T-0005", "zeta", TaskState::Review),
    ];
    list[0].agent = Some("claude-code".into());
    list[1].branch = Some("natamux/b".into());
    list[2].branch = Some("natamux/a".into());
    list[4].pr = Some("https://github.com/o/r/pull/12".into());
    list[5].pr = Some("https://github.com/o/r/pull/9".into());
    list
}

fn sorted_ids(
    sort: Option<(SortKey, SortDirection)>,
    stats: &BTreeMap<String, DiffStat>,
    usage: &BTreeMap<String, TaskUsage>,
) -> Vec<String> {
    let sort = sort.map(|(key, direction)| ColumnSort { key, direction });
    sort_tasks(&tasks(), sort, stats, usage)
        .into_iter()
        .map(|task| task.id)
        .collect()
}

fn ids(sort: Option<(SortKey, SortDirection)>) -> Vec<String> {
    sorted_ids(sort, &BTreeMap::new(), &BTreeMap::new())
}

fn strs(ids: &[String]) -> Vec<&str> {
    ids.iter().map(String::as_str).collect()
}

use SortDirection::{Asc, Desc};

#[test]
fn puts_the_states_that_need_the_user_first_then_the_newest_id_first() {
    assert_eq!(
        strs(&ids(None)),
        ["T-0003", "T-0005", "T-0004", "T-0010", "T-0002", "T-0001"]
    );
}

#[test]
fn the_default_key_gives_the_order_of_the_default_compare() {
    // Each task comes 6 times: equal tasks must keep their order too.
    let ids = ["T-10", "T-010", "T-9", "X", "T-0", "T-3"];
    let states = [TaskState::Done, TaskState::Running, TaskState::Review];
    let list: Vec<Task> = (0..36)
        .map(|at| task(ids[at % ids.len()], "", states[at % states.len()]))
        .collect();
    let mut want: Vec<&Task> = list.iter().collect();
    want.sort_by(|a, b| by_default(a, b));
    let (stats, usage) = (BTreeMap::new(), BTreeMap::new());
    let got = sort_task_refs(list.iter().collect(), None, &stats, &usage);
    assert!(got.iter().zip(&want).all(|(a, b)| std::ptr::eq(*a, *b)));
}

#[test]
fn sorts_ids_as_numbers_not_as_text() {
    assert_eq!(ids(Some((SortKey::Id, Asc)))[5], "T-0010");
    assert_eq!(ids(Some((SortKey::Id, Desc)))[0], "T-0010");
}

#[test]
fn sorts_titles_without_regard_to_case() {
    let result = ids(Some((SortKey::Task, Asc)));
    assert_eq!(strs(&result[..2]), ["T-0002", "T-0001"]);
}

#[test]
fn sorts_pull_requests_as_numbers_and_keeps_tasks_without_one_last_in_both_directions() {
    let asc = ids(Some((SortKey::Pr, Asc)));
    let desc = ids(Some((SortKey::Pr, Desc)));
    assert_eq!(strs(&asc[..2]), ["T-0005", "T-0004"]);
    assert_eq!(strs(&desc[..2]), ["T-0004", "T-0005"]);
    let rest: Vec<String> = ids(None)
        .into_iter()
        .filter(|id| !["T-0004", "T-0005"].contains(&id.as_str()))
        .collect();
    assert_eq!(desc[2..], rest[..]);
}

#[test]
fn reads_the_task_number_like_a_parse_of_the_digits() {
    let old = |id: &str| -> i64 {
        let digits: String = id
            .trim_start_matches(|c: char| !c.is_ascii_digit())
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().unwrap_or(0)
    };
    for id in [
        "T-0042",
        "T-10000",
        "T-",
        "",
        "42",
        "T-7x9",
        "T-99999999999999999999",
        "T-9223372036854775807",
        "T-9223372036854775808",
    ] {
        assert_eq!(task_number(id), old(id), "{id}");
    }
}

#[test]
fn reads_the_pull_request_number_before_an_optional_slash() {
    let mut one = task("T-0001", "a", TaskState::Ready);
    one.pr = Some("https://github.com/o/r/pull/7/".into());
    assert_eq!(pull_request_order(&one), Some(7.0));
    one.pr = Some("https://github.com/o/r/pulls".into());
    assert_eq!(pull_request_order(&one), None);
}

#[test]
fn breaks_ties_with_the_default_order_so_equal_rows_keep_their_place() {
    let branch = ids(Some((SortKey::Branch, Asc)));
    assert_eq!(strs(&branch[..2]), ["T-0010", "T-0002"]);
    assert_eq!(ids(Some((SortKey::State, Asc))), ids(None));
}

#[test]
fn sorts_by_the_size_of_the_work_and_puts_tasks_with_no_changes_last() {
    let stat = |files, added, removed| DiffStat {
        files,
        added,
        removed,
    };
    let stats = BTreeMap::from([
        ("T-0001".to_string(), stat(1, 50, 0)),
        ("T-0002".to_string(), stat(2, 3, 2)),
        ("T-0003".to_string(), stat(0, 0, 0)),
    ]);
    let desc = sorted_ids(Some((SortKey::Changes, Desc)), &stats, &BTreeMap::new());
    let asc = sorted_ids(Some((SortKey::Changes, Asc)), &stats, &BTreeMap::new());
    assert_eq!(strs(&desc[..2]), ["T-0001", "T-0002"]);
    assert_eq!(strs(&asc[..2]), ["T-0002", "T-0001"]);
}

#[test]
fn sorts_by_cost_and_puts_tasks_with_no_price_last() {
    let usage = |cost_usd| TaskUsage {
        tokens: 10,
        cost_usd,
        ..TaskUsage::default()
    };
    let costs = BTreeMap::from([
        ("T-0001".to_string(), usage(Some(0.5))),
        ("T-0002".to_string(), usage(Some(2.0))),
        ("T-0003".to_string(), usage(None)),
    ]);
    let by_cost =
        |direction| sorted_ids(Some((SortKey::Cost, direction)), &BTreeMap::new(), &costs);
    assert_eq!(strs(&by_cost(Desc)[..2]), ["T-0002", "T-0001"]);
    assert_eq!(strs(&by_cost(Asc)[..2]), ["T-0001", "T-0002"]);
    let rest: Vec<String> = ids(None)
        .into_iter()
        .filter(|id| !["T-0001", "T-0002"].contains(&id.as_str()))
        .collect();
    assert_eq!(by_cost(Asc)[2..], rest[..]);
}

#[test]
fn sorts_a_task_with_a_chosen_id_by_the_number_at_the_end_of_its_id() {
    let mixed: Vec<Task> = ["T-0010", "TASK-0005", "T-0003"]
        .into_iter()
        .map(|id| task(id, "x", TaskState::Draft))
        .collect();
    let sort = Some(ColumnSort {
        key: SortKey::Id,
        direction: Asc,
    });
    let result = sort_tasks(&mixed, sort, &BTreeMap::new(), &BTreeMap::new());
    let order: Vec<&str> = result.iter().map(|task| task.id.as_str()).collect();
    assert_eq!(order, ["T-0003", "TASK-0005", "T-0010"]);
}

#[test]
fn borrowed_sort_gives_the_same_rows_as_the_owned_sort() {
    let list = tasks();
    let stats = BTreeMap::new();
    let usage = BTreeMap::new();
    for sort in [
        None,
        Some(ColumnSort {
            key: SortKey::State,
            direction: Asc,
        }),
        Some(ColumnSort {
            key: SortKey::Branch,
            direction: SortDirection::Desc,
        }),
    ] {
        let borrowed = sort_task_refs(list.iter().collect(), sort, &stats, &usage);
        let owned = sort_tasks(&list, sort, &stats, &usage);
        let borrowed: Vec<Task> = borrowed.into_iter().cloned().collect();
        assert_eq!(borrowed, owned);
    }
    let default = sort_task_refs(list.iter().collect(), None, &stats, &usage);
    let order: Vec<&str> = default.iter().map(|task| task.id.as_str()).collect();
    assert_eq!(
        order,
        ["T-0003", "T-0005", "T-0004", "T-0010", "T-0002", "T-0001"]
    );
}

#[test]
fn does_not_change_the_list_it_is_given() {
    let before = tasks();
    let sort = Some(ColumnSort {
        key: SortKey::Id,
        direction: Asc,
    });
    sort_tasks(&before, sort, &BTreeMap::new(), &BTreeMap::new());
    assert_eq!(before, tasks());
}

#[test]
fn goes_ascending_descending_then_back_to_the_default_order() {
    let first = next_sort(None, SortKey::Task);
    assert_eq!(
        first,
        Some(ColumnSort {
            key: SortKey::Task,
            direction: Asc
        })
    );
    let second = next_sort(first, SortKey::Task);
    assert_eq!(
        second,
        Some(ColumnSort {
            key: SortKey::Task,
            direction: Desc
        })
    );
    assert_eq!(next_sort(second, SortKey::Task), None);
}

#[test]
fn starts_ascending_on_another_column() {
    let current = Some(ColumnSort {
        key: SortKey::Task,
        direction: Desc,
    });
    assert_eq!(
        next_sort(current, SortKey::Id),
        Some(ColumnSort {
            key: SortKey::Id,
            direction: Asc
        })
    );
}

#[test]
fn sorts_by_the_sorted_joined_label_names_and_puts_tasks_without_labels_last() {
    let mut list = tasks();
    list[0].labels = vec!["UI".into(), "bug".into()];
    list[1].labels = vec!["bug".into()];
    list[2].labels = vec!["docs".into()];
    assert_eq!(labels_order(&list[0].labels).as_deref(), Some("bug, ui"));
    assert_eq!(labels_order(&[]), None);
    let sort = |direction| {
        let sort = Some(ColumnSort {
            key: SortKey::Labels,
            direction,
        });
        let sorted = sort_tasks(&list, sort, &BTreeMap::new(), &BTreeMap::new());
        sorted.into_iter().map(|task| task.id).collect::<Vec<_>>()
    };
    assert_eq!(strs(&sort(Asc)[..3]), ["T-0002", "T-0001", "T-0010"]);
    assert_eq!(strs(&sort(Desc)[..3]), ["T-0010", "T-0001", "T-0002"]);
}
