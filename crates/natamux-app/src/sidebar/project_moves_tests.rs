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
