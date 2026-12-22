use super::*;

fn known() -> Vec<(String, usize)> {
    [("implement", 3), ("ui", 2), ("review", 1), ("preview", 1)]
        .iter()
        .map(|(name, count)| ((*name).to_string(), *count))
        .collect()
}

fn names(list: &[Suggestion]) -> Vec<String> {
    list.iter()
        .map(|row| match row {
            Suggestion::Create(name) => format!("+{name}"),
            Suggestion::Known { name, count } => format!("{name} {count}"),
        })
        .collect()
}

fn owned(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_string()).collect()
}

#[test]
fn an_empty_box_offers_every_label_the_task_does_not_have() {
    assert_eq!(
        names(&suggestions(&known(), &[], "")),
        ["implement 3", "ui 2", "review 1", "preview 1"]
    );
    // Spec 3a: after `implement` is added, only the others are left.
    assert_eq!(
        names(&suggestions(&known(), &owned(&["Implement"]), "  ")),
        ["ui 2", "review 1", "preview 1"]
    );
}

#[test]
fn typing_filters_by_prefix_then_create_then_by_substring() {
    assert_eq!(
        names(&suggestions(&known(), &[], "rev")),
        ["review 1", "+rev", "preview 1"]
    );
    assert_eq!(names(&suggestions(&known(), &[], "UI")), ["ui 2"]);
}

#[test]
fn a_new_name_gets_a_create_row_after_the_prefix_matches() {
    assert_eq!(
        names(&suggestions(&known(), &[], " Hot  Fix ")),
        ["+hot fix"]
    );
    assert_eq!(
        names(&suggestions(&known(), &[], "i")),
        ["implement 3", "+i", "ui 2", "review 1", "preview 1"]
    );
    // A name the task already has is no new label.
    assert!(suggestions(&known(), &owned(&["hotfix"]), "hotfix").is_empty());
}

#[test]
fn enter_on_a_substring_only_match_creates_the_typed_name() {
    let known = vec![("build".to_string(), 2), ("preview".to_string(), 1)];
    let list = suggestions(&known, &[], "ui");
    assert_eq!(names(&list), ["+ui", "build 2"]);
    assert_eq!(enter_choice(&list, 0, "ui", false), Some("ui".to_string()));
    let list = suggestions(&known, &[], "view");
    assert_eq!(
        enter_choice(&list, 0, "view", false),
        Some("view".to_string())
    );
    // A prefix match still wins over Create.
    let list = suggestions(&known, &[], "bu");
    assert_eq!(
        enter_choice(&list, 0, "bu", false),
        Some("build".to_string())
    );
}

#[test]
fn adds_a_normalised_label_once() {
    let labels = add_label(&owned(&["bug"]), "  Big   UI ").unwrap();
    assert_eq!(labels, ["bug", "big ui"]);
    assert_eq!(add_label(&labels, "BUG").unwrap(), labels);
    assert_eq!(add_label(&labels, "   ").unwrap(), labels);
}

#[test]
fn keeps_the_name_limits_of_the_daemon() {
    let long = "a".repeat(25);
    assert_eq!(add_label(&[], &long), Err(LabelError::TooLong));
    assert!(add_label(&[], &"a".repeat(24)).is_ok());
    let ten: Vec<String> = (0..10).map(|at| format!("l{at}")).collect();
    assert_eq!(add_label(&ten, "eleven"), Err(LabelError::TooMany));
    // A name it has already is no eleventh label.
    assert_eq!(add_label(&ten, "l3").unwrap(), ten);
    assert!(LabelError::TooLong.message().contains("24"));
    assert!(LabelError::TooMany.message().contains("10"));
}

#[test]
fn removes_a_label_by_its_normal_form() {
    assert_eq!(remove_label(&owned(&["bug", "ui"]), " BUG"), ["ui"]);
}

#[test]
fn a_comma_adds_the_names_before_it() {
    assert_eq!(split_typed("ui"), None);
    assert_eq!(split_typed("UI,"), Some((owned(&["ui"]), String::new())));
    assert_eq!(
        split_typed("a, b ,c"),
        Some((owned(&["a", "b"]), "c".to_string()))
    );
}

#[test]
fn steps_round_the_ends() {
    assert_eq!(step(0, 0, true), 0);
    assert_eq!(step(0, 3, true), 1);
    assert_eq!(step(2, 3, true), 0);
    assert_eq!(step(0, 3, false), 2);
    assert_eq!(step(9, 3, false), 1);
}

#[test]
fn enter_adds_the_highlighted_row_or_the_typed_name() {
    let list = suggestions(&known(), &[], "rev");
    assert_eq!(
        enter_choice(&list, 0, "rev", false).as_deref(),
        Some("review")
    );
    let new = suggestions(&known(), &[], "hotfix");
    assert_eq!(
        enter_choice(&new, 0, "hotfix", false).as_deref(),
        Some("hotfix")
    );
    assert_eq!(enter_choice(&[], 0, "Solo", false).as_deref(), Some("solo"));
    // An empty box adds only a row the arrow keys moved to.
    let all = suggestions(&known(), &[], "");
    assert_eq!(enter_choice(&all, 1, "", false), None);
    assert_eq!(enter_choice(&all, 1, "", true).as_deref(), Some("ui"));
}

#[test]
fn a_template_swaps_its_labels_and_keeps_the_users() {
    let own = owned(&["hotfix"]);
    let bug = swap_labels(&own, &[], &owned(&["Bug"]));
    assert_eq!(bug, ["bug", "hotfix"]);
    let release = swap_labels(&bug, &owned(&["Bug"]), &owned(&["release"]));
    assert_eq!(release, ["release", "hotfix"]);
    assert_eq!(swap_labels(&release, &owned(&["release"]), &[]), own);
    // Over the limit, labels of the template go, not the user's.
    let many: Vec<String> = (0..MAX_LABELS).map(|n| format!("l{n}")).collect();
    let full = swap_labels(&own, &[], &many);
    assert_eq!(full.len(), MAX_LABELS);
    assert!(full.contains(&own[0]));
}
