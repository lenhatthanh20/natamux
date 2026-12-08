use super::*;

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn a_drop_puts_the_project_before_or_after_the_target() {
    let four = ids(&["a", "b", "c", "d"]);
    assert_eq!(
        drop_project(&four, "d", "b", Side::Before),
        ids(&["a", "d", "b", "c"])
    );
    assert_eq!(
        drop_project(&four, "a", "c", Side::After),
        ids(&["b", "c", "a", "d"])
    );
    assert_eq!(
        drop_project(&four, "a", "d", Side::After),
        ids(&["b", "c", "d", "a"])
    );
    assert_eq!(
        drop_project(&four, "d", "a", Side::Before),
        ids(&["d", "a", "b", "c"])
    );
}

#[test]
fn a_drop_on_itself_or_an_unknown_project_changes_nothing() {
    let four = ids(&["a", "b", "c", "d"]);
    assert_eq!(drop_project(&four, "b", "b", Side::Before), four);
    assert_eq!(drop_project(&four, "x", "b", Side::Before), four);
    assert_eq!(drop_project(&four, "b", "x", Side::After), four);
    // Next to where it is already: the same order.
    assert_eq!(drop_project(&four, "b", "c", Side::Before), four);
}

#[test]
fn move_up_and_down_stop_at_the_ends() {
    let three = ids(&["a", "b", "c"]);
    assert_eq!(move_project(&three, "b", true), ids(&["b", "a", "c"]));
    assert_eq!(move_project(&three, "b", false), ids(&["a", "c", "b"]));
    assert_eq!(move_project(&three, "a", true), three);
    assert_eq!(move_project(&three, "c", false), three);
    assert_eq!(move_project(&three, "x", true), three);
}

fn repos(list: &[&str]) -> Vec<Repo> {
    let repo = |id: &&str| Repo {
        id: (*id).to_owned(),
        name: format!("project {id}"),
        path: format!("/src/{id}"),
        worktrees_dir: None,
    };
    list.iter().map(repo).collect()
}

#[test]
fn a_failed_order_puts_the_old_list_back() {
    let before = repos(&["a", "b", "c"]);
    let shown = ids(&["b", "a", "c"]);
    let now = repos(&["b", "a", "c"]);
    assert_eq!(after_failed_order(now, before.clone(), &shown), before);
}

// T-0421: another client added project z, so the save answered 409. The list with z came
// before the answer; the old list put back over it lost z until the next change.
#[test]
fn a_failed_order_keeps_a_list_the_daemon_sent_meanwhile() {
    let before = repos(&["a", "b", "c"]);
    let shown = ids(&["b", "a", "c"]);
    let newer = repos(&["a", "b", "c", "z"]);
    assert_eq!(after_failed_order(newer.clone(), before, &shown), newer);
}
