use serde_json::{Value, json};

use super::*;
use crate::projects::settings_text::commands_only_in;
use crate::stages::editor_draft::{format_settings, parse_draft};
use crate::stages::editor_fields::{ShellField, shell_fields};

fn object(value: Value) -> RawSettings {
    let Value::Object(map) = value else {
        return RawSettings::new();
    };
    map
}

fn stage(id: &str) -> Value {
    json!({ "id": id, "kind": "agent", "gate": "manual" })
}

fn stage_with(id: &str, key: &str, value: &str) -> Value {
    let mut stage = stage(id);
    stage[key] = json!(value);
    stage
}

fn group(id: &str, parallel: Value) -> Value {
    json!({ "id": id, "parallel": parallel })
}

fn settings(stages: Value) -> RawSettings {
    object(json!({ "stages": stages }))
}

/// The `stages` Overwrite saves, from the stages at load, in the draft and on disk now.
fn merged(start: Value, draft: Value, now: Value) -> Value {
    merge_changes(&settings(start), &settings(draft), &settings(now))
        .get("stages")
        .cloned()
        .unwrap_or(Value::Null)
}

#[test]
fn c15_keeps_the_keys_of_the_new_file_that_the_person_did_not_change() {
    let start =
        object(json!({ "tracker": { "type": "github" }, "agents": { "permissionMode": "auto" } }));
    let stages = json!([{ "id": "implement", "kind": "agent", "gate": "auto" }]);
    let mut draft = start.clone();
    draft.insert("stages".into(), stages.clone());
    let now = object(json!({
        "tracker": { "type": "none" },
        "agents": { "permissionMode": "auto" },
        "team": "web"
    }));
    assert_eq!(
        Value::Object(merge_changes(&start, &draft, &now)),
        json!({
            "tracker": { "type": "none" },
            "agents": { "permissionMode": "auto" },
            "team": "web",
            "stages": stages
        })
    );
}

#[test]
fn c15_removes_a_key_the_person_removed_and_takes_the_value_of_the_draft_on_a_clash() {
    let start = object(json!({ "stages": [], "tracker": { "type": "github" } }));
    let draft = object(json!({ "tracker": { "type": "none" } }));
    let now = object(json!({
        "stages": [{ "id": "spec" }],
        "tracker": { "type": "github", "linkInPr": false }
    }));
    assert_eq!(
        Value::Object(merge_changes(&start, &draft, &now)),
        json!({ "tracker": { "type": "none" } })
    );
}

fn a_two() -> Value {
    stage_with("a", "prompt", "two")
}

fn auto(id: &str) -> Value {
    stage_with(id, "gate", "auto")
}

#[test]
fn keeps_a_stage_edit_of_the_draft_and_another_stage_edit_on_disk() {
    let start = json!([stage("a"), stage("b")]);
    let draft = json!([a_two(), stage("b")]);
    let now = json!([stage("a"), auto("b")]);
    assert_eq!(merged(start, draft, now), json!([a_two(), auto("b")]));
}

#[test]
fn merges_the_fields_of_a_stage_both_sides_edited() {
    let start = json!([stage("a")]);
    let now = json!([auto("a")]);
    let mut both = a_two();
    both["gate"] = json!("auto");
    assert_eq!(merged(start, json!([a_two()]), now), json!([both]));
}

#[test]
fn takes_the_draft_on_a_field_both_sides_edited() {
    let start = json!([stage_with("a", "prompt", "one")]);
    let now = json!([stage_with("a", "prompt", "three")]);
    assert_eq!(merged(start, json!([a_two()]), now), json!([a_two()]));
}

#[test]
fn keeps_a_stage_added_on_disk_after_its_neighbour() {
    let start = json!([stage("a"), stage("b")]);
    let draft = json!([a_two(), stage("b")]);
    let now = json!([stage("a"), stage("c"), stage("b")]);
    let want = json!([a_two(), stage("c"), stage("b")]);
    assert_eq!(merged(start, draft, now), want);
}

#[test]
fn drops_a_stage_removed_on_disk_that_the_person_did_not_edit() {
    let start = json!([stage("a"), stage("b")]);
    let draft = json!([a_two(), stage("b")]);
    let now = json!([stage("a")]);
    assert_eq!(merged(start, draft, now), json!([a_two()]));
}

#[test]
fn keeps_a_stage_removed_on_disk_that_the_person_edited_at_its_draft_place() {
    let b_two = stage_with("b", "prompt", "two");
    let start = json!([stage("a"), stage("b"), stage("c")]);
    let draft = json!([stage("a"), b_two, stage("c")]);
    let now = json!([stage("a"), stage("c")]);
    assert_eq!(merged(start, draft.clone(), now), draft);
}

#[test]
fn drops_a_stage_the_person_removed_even_if_disk_edited_it() {
    let start = json!([stage("a"), stage("b")]);
    let now = json!([stage("a"), auto("b")]);
    assert_eq!(merged(start, json!([stage("a")]), now), json!([stage("a")]));
}

#[test]
fn takes_the_order_on_disk_when_the_person_only_edited_a_stage() {
    let start = json!([stage("a"), stage("b"), stage("c")]);
    let draft = json!([a_two(), stage("b"), stage("c")]);
    let now = json!([stage("c"), stage("a"), stage("b")]);
    let want = json!([stage("c"), a_two(), stage("b")]);
    assert_eq!(merged(start, draft, now), want);
}

#[test]
fn takes_the_draft_order_when_both_sides_reordered_and_keeps_stages_added_on_disk() {
    let start = json!([stage("a"), stage("b"), stage("c")]);
    let draft = json!([stage("c"), stage("b"), stage("a")]);
    let now = json!([stage("b"), stage("a"), stage("c"), stage("d")]);
    let want = json!([stage("c"), stage("d"), stage("b"), stage("a")]);
    assert_eq!(merged(start, draft, now), want);
}

#[test]
fn merges_per_stage_inside_a_parallel_group() {
    let x_two = stage_with("x", "prompt", "two");
    let start = json!([group("g", json!([stage("x"), stage("y")]))]);
    let draft = json!([group("g", json!([x_two, stage("y")]))]);
    let now = json!([group("g", json!([stage("x"), auto("y")]))]);
    let want = json!([group("g", json!([x_two, auto("y")]))]);
    assert_eq!(merged(start, draft, now), want);
}

fn branch(one: Value, two: Value) -> Value {
    json!([{ "id": "br", "paths": [
        { "id": "p1", "stages": one },
        { "id": "p2", "stages": two }
    ] }])
}

#[test]
fn merges_per_stage_inside_branch_paths() {
    let x_two = stage_with("x", "prompt", "two");
    let start = branch(json!([stage("x")]), json!([stage("y")]));
    let draft = branch(json!([x_two]), json!([stage("y")]));
    let now = branch(json!([stage("x"), stage("z")]), json!([auto("y")]));
    let want = branch(json!([x_two, stage("z")]), json!([auto("y")]));
    assert_eq!(merged(start, draft, now), want);
}

#[test]
fn keeps_the_place_the_person_moved_a_stage_to_with_the_edit_on_disk() {
    let both = json!([stage("x"), stage("y")]);
    let start = json!([stage("a"), group("g", both.clone())]);
    let draft = json!([group("g", json!([stage("x"), stage("y"), stage("a")]))]);
    let now = json!([auto("a"), group("g", both)]);
    let want = json!([group("g", json!([stage("x"), stage("y"), auto("a")]))]);
    assert_eq!(merged(start, draft, now), want);
}

#[test]
fn takes_the_draft_stages_whole_when_a_side_cannot_be_merged() {
    let start = json!([stage("a"), stage("b")]);
    let twice = json!([a_two(), stage("a")]);
    let now = json!([stage("a"), auto("b")]);
    assert_eq!(merged(start.clone(), twice.clone(), now), twice);
    let draft = json!([a_two()]);
    assert_eq!(merged(start, draft.clone(), json!("x")), draft);
}

#[test]
fn keeps_the_stages_on_disk_as_they_are_when_the_person_did_not_change_them() {
    // The editor drops keys it does not know, so the draft differs from the file text.
    let extra = json!({ "id": "a", "kind": "agent", "gate": "manual", "extra": 1 });
    let start = json!([extra.clone()]);
    let now = json!([extra, stage("b")]);
    assert_eq!(merged(start, json!([stage("a")]), now.clone()), now);
}

fn commands(raw: &RawSettings) -> Vec<ShellField> {
    parse_draft(&format_settings(raw))
        .map(|draft| shell_fields(&draft.steps))
        .unwrap_or_default()
}

#[test]
fn still_finds_a_command_that_only_a_stage_added_on_disk_has() {
    let start = settings(json!([stage("a")]));
    let draft = settings(json!([a_two()]));
    let now = settings(json!([stage("a"), stage_with("c", "check", "make all")]));
    let merged = merge_changes(&start, &draft, &now);
    let new = commands_only_in(&commands(&draft), &commands(&merged));
    let found: Vec<(&str, &str)> = new
        .iter()
        .map(|field| (field.id.as_str(), field.value.as_str()))
        .collect();
    assert_eq!(found, vec![("c", "make all")]);
}

#[test]
fn moves_an_edited_stage_to_the_top_level_when_disk_removed_its_group() {
    let x_two = stage_with("x", "prompt", "two");
    let start = json!([stage("a"), group("g", json!([stage("x"), stage("y")]))]);
    let draft = json!([stage("a"), group("g", json!([x_two, stage("y")]))]);
    let now = json!([stage("a")]);
    assert_eq!(merged(start, draft, now), json!([stage("a"), x_two]));
}

#[test]
fn drops_a_group_and_its_stages_that_disk_removed_and_the_person_did_not_edit() {
    let start = json!([stage("a"), group("g", json!([stage("x"), stage("y")]))]);
    let draft = json!([a_two(), group("g", json!([stage("x"), stage("y")]))]);
    let now = json!([stage("a")]);
    assert_eq!(merged(start, draft, now), json!([a_two()]));
}

#[test]
fn keeps_one_stage_when_both_sides_added_the_same_id() {
    let mine = json!({ "id": "x", "kind": "agent", "gate": "manual", "prompt": "two" });
    let theirs = json!({ "id": "x", "kind": "agent", "gate": "auto", "name": "Disk" });
    let draft = json!([stage("a"), mine]);
    let now = json!([stage("a"), theirs]);
    let want = json!([
        stage("a"),
        { "id": "x", "kind": "agent", "gate": "manual", "prompt": "two", "name": "Disk" }
    ]);
    assert_eq!(merged(json!([stage("a")]), draft, now), want);
}

#[test]
fn keeps_the_draft_place_of_a_stage_both_sides_moved() {
    let start = json!([
        stage("m"),
        { "id": "br", "paths": [
            { "id": "p1", "stages": [stage("s")] },
            { "id": "p2", "stages": [stage("t")] }
        ] }
    ]);
    let draft = branch(json!([stage("s"), stage("m")]), json!([stage("t")]));
    let now = branch(json!([stage("s")]), json!([stage("t"), stage("m")]));
    let want = branch(json!([stage("s"), stage("m")]), json!([stage("t")]));
    assert_eq!(merged(start, draft, now), want);
}

#[test]
fn leaves_the_stages_key_out_when_the_person_reset_to_the_default() {
    let start = settings(json!([stage("a"), stage("b")]));
    let now = settings(json!([stage("a"), auto("b")]));
    let saved = merge_changes(&start, &RawSettings::new(), &now);
    assert_eq!(saved.get("stages"), None);
}

#[test]
fn keeps_the_stages_on_disk_when_start_and_draft_are_both_the_default() {
    let stages = json!([stage("a"), auto("b")]);
    let none = RawSettings::new();
    let saved = merge_changes(&none, &none, &settings(stages.clone()));
    assert_eq!(saved.get("stages"), Some(&stages));
}

// T-0421: no `stages` on disk reads as the default stages. The merge took them for stages added
// on disk and saved them between the person's own stages.
#[test]
fn takes_the_draft_stages_as_a_whole_when_the_file_has_none_now() {
    let start = settings(json!([stage("a"), stage("b")]));
    let draft = json!([stage_with("a", "name", "Mine"), stage("b")]);
    let gone = object(json!({ "team": "web" }));
    assert_eq!(
        Value::Object(merge_changes(&start, &settings(draft.clone()), &gone)),
        json!({ "team": "web", "stages": draft })
    );
    assert_eq!(
        merge_changes(&start, &settings(draft.clone()), &RawSettings::new()).get("stages"),
        Some(&draft)
    );
}
