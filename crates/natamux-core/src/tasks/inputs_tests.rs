//! No TypeScript file to port: the texts are those of zod 4.6.7 for the schemas in `task.ts`,
//! `task-inputs.ts` and `routes/tasks.ts`.

use natamux_proto::agents::model::MODEL_NAME_ERROR;
use serde_json::{Map, Value, json};

use super::*;
use crate::json::to_js_string;

const EMPTY: &str = "Too small: expected string to have >=1 characters";
const NO_STRING: &str = "Invalid input: expected string, received undefined";

fn text(map: Map<String, Value>) -> String {
    to_js_string(&Value::Object(map))
}

fn failed<T: std::fmt::Debug>(result: Result<T, ZodError>) -> ZodError {
    result.unwrap_err()
}

#[test]
fn a_new_task_gets_the_defaults_in_the_order_of_the_schema() {
    let map = create_task_input(Some(&json!({"title": " Fix it ", "extra": 1}))).unwrap();
    assert_eq!(
        text(map),
        r#"{"title":"Fix it","description":"","priority":"normal","labels":[],"agent":null,"dependsOn":[],"parentId":null,"repo":null}"#
    );
}

#[test]
fn a_new_task_keeps_a_context_and_trims_its_ref() {
    let body = json!({"title": "x", "context": {"source": "skill", "ref": " a "}});
    let map = create_task_input(Some(&body)).unwrap();
    assert_eq!(map["context"], json!({"source": "skill", "ref": "a"}));
    let map = create_task_input(Some(&json!({"title": "x", "context": null}))).unwrap();
    assert_eq!(map["context"], Value::Null);
}

#[test]
fn a_new_task_accepts_only_the_one_agent_mode() {
    let input =
        create_task_input(Some(&json!({"title": "Fix it", "mode": "single-agent"}))).unwrap();
    assert_eq!(input["mode"], "single-agent");
    let error = failed(create_task_input(Some(
        &json!({"title": "Fix it", "mode": "other"}),
    )));
    assert!(error.describe().contains("mode:"));
}

#[test]
fn a_new_task_keeps_a_key_of_1_to_100_characters() {
    let body = json!({"title": "x", "key": "api"});
    let map = create_task_input(Some(&body)).unwrap();
    assert_eq!(map["key"], "api");
    for bad in [json!(""), json!("k".repeat(101)), json!(7)] {
        let body = json!({"title": "x", "key": bad});
        let error = failed(create_task_input(Some(&body)));
        assert!(error.describe().starts_with("key: "));
    }
}

/// T-0506 (design 6.4): `stages` is a list of at least one non-empty id; left out, no key.
#[test]
fn a_new_task_keeps_its_stage_ids() {
    let body = json!({"title": "x", "stages": ["implement", "review"]});
    let map = create_task_input(Some(&body)).unwrap();
    assert_eq!(map["stages"], json!(["implement", "review"]));
    let map = create_task_input(Some(&json!({"title": "x"}))).unwrap();
    assert!(!map.contains_key("stages"));
    let none = json!({"title": "x", "stages": []});
    let error = failed(create_task_input(Some(&none)));
    assert_eq!(
        error.describe(),
        "stages: Too small: expected array to have >=1 items"
    );
    let blank = json!({"title": "x", "stages": [""]});
    let error = failed(create_task_input(Some(&blank)));
    assert_eq!(error.describe(), format!("stages.0: {EMPTY}"));
    let word = json!({"title": "x", "stages": "a"});
    let error = failed(create_task_input(Some(&word)));
    assert!(error.describe().starts_with("stages: "));
}

#[test]
fn a_new_task_names_each_field_that_is_wrong() {
    let error = failed(create_task_input(Some(&json!({
        "title": "  ", "priority": "asap", "labels": ["x".repeat(25)], "dependsOn": ["x"]
    }))));
    assert_eq!(
        error.describe(),
        format!(
            "title: {EMPTY}; priority: Invalid option: expected one of \
             \"low\"|\"normal\"|\"high\"|\"urgent\"; \
             labels.0: Too big: expected string to have <=24 characters; \
             dependsOn.0: Task id looks like T-42 or ABC-42"
        )
    );
}

#[test]
fn the_issues_of_a_wrong_task_are_json_as_zod_writes_them() {
    let error = failed(create_task_input(Some(&json!({
        "title": "a".repeat(401), "dependsOn": ["x"]
    }))));
    assert_eq!(
        to_js_string(&error.issues()),
        concat!(
            r#"[{"origin":"string","code":"too_big","maximum":400,"inclusive":true,"path":["title"],"#,
            r#""message":"Too big: expected string to have <=400 characters"},"#,
            r#"{"origin":"string","code":"invalid_format","format":"regex","pattern":"/^[A-Z]+-\\d+$/","#,
            r#""path":["dependsOn",0],"message":"Task id looks like T-42 or ABC-42"}]"#
        )
    );
    let error = failed(create_task_input(None));
    assert_eq!(
        to_js_string(&error.issues()),
        r#"[{"expected":"object","code":"invalid_type","path":[],"message":"Invalid input: expected object, received undefined"}]"#
    );
}

#[test]
fn an_update_holds_only_the_keys_sent() {
    let map = update_task_input(Some(&json!({"labels": [" a "], "title": " T "}))).unwrap();
    assert_eq!(text(map), r#"{"title":"T","labels":["a"]}"#);
    assert!(update_task_input(Some(&json!({}))).unwrap().is_empty());
}

#[test]
fn a_new_task_keeps_a_trimmed_model() {
    let map = create_task_input(Some(&json!({"title": "x", "model": " sonnet[1m] "}))).unwrap();
    assert_eq!(map["model"], json!("sonnet[1m]"));
    let map = create_task_input(Some(&json!({"title": "x", "model": null}))).unwrap();
    assert!(!map.contains_key("model"));
}

#[test]
fn a_new_task_refuses_a_model_that_is_not_one_safe_word() {
    for model in ["-p", "opus; rm", "a b", "$(x)", ""] {
        let error = failed(create_task_input(Some(
            &json!({"title": "x", "model": model}),
        )));
        assert_eq!(error.0.len(), 1, "{model}");
        assert_eq!(error.0[0].path(), &[json!("model")], "{model}");
        assert!(error.describe().contains(MODEL_NAME_ERROR), "{model}");
    }
}

#[test]
fn an_update_sets_or_clears_the_model() {
    let map = update_task_input(Some(&json!({"model": "opus"}))).unwrap();
    assert_eq!(map["model"], json!("opus"));
    for cleared in [json!(null), json!(""), json!("  ")] {
        let map = update_task_input(Some(&json!({ "model": cleared }))).unwrap();
        assert_eq!(map["model"], Value::Null);
    }
    let error = failed(update_task_input(Some(&json!({"model": "a b"}))));
    assert_eq!(error.0[0].path(), &[json!("model")]);
}

#[test]
fn an_update_refuses_a_key_it_does_not_have() {
    let error = failed(update_task_input(Some(
        &json!({"title": "x", "state": "done", "foo": 1}),
    )));
    assert_eq!(error.describe(), "Unrecognized keys: \"state\", \"foo\"");
    assert_eq!(
        to_js_string(&error.issues()),
        r#"[{"code":"unrecognized_keys","keys":["state","foo"],"path":[],"message":"Unrecognized keys: \"state\", \"foo\""}]"#
    );
}

#[test]
fn an_event_from_a_client_gets_an_empty_payload() {
    let map = apply_event_input(Some(&json!({"source": "human", "type": "task.readied"}))).unwrap();
    assert_eq!(
        text(map),
        r#"{"source":"human","type":"task.readied","payload":{}}"#
    );
}

#[test]
fn an_event_the_daemon_records_is_refused() {
    let error = failed(apply_event_input(Some(
        &json!({"source": "human", "type": "git.pushed"}),
    )));
    assert_eq!(
        to_js_string(&error.issues()),
        r#"[{"code":"custom","path":["type"],"message":"This event is recorded by the daemon, not sent by clients"}]"#
    );
}

#[test]
fn the_refusal_waits_when_another_field_is_wrong() {
    let error = failed(apply_event_input(Some(&json!({
        "source": "bot", "type": "git.pushed", "payload": 3
    }))));
    assert_eq!(
        error.describe(),
        "source: Invalid option: expected one of \"agent\"|\"human\"|\"git\"|\"ci\"|\"system\"; \
         payload: Invalid input: expected record, received number"
    );
}

#[test]
fn a_template_gets_the_defaults() {
    let map = template_input(Some(&json!({"name": " N ", "title": "T"}))).unwrap();
    assert_eq!(
        text(map),
        r#"{"name":"N","title":"T","description":"","priority":"normal","labels":[]}"#
    );
}

#[test]
fn a_template_names_each_field_that_is_wrong() {
    let error = failed(template_input(Some(&json!({}))));
    assert_eq!(
        error.describe(),
        format!("name: {NO_STRING}; title: {NO_STRING}")
    );
    let error = failed(template_input(Some(
        &json!({"name": "n", "title": "a".repeat(201)}),
    )));
    assert_eq!(
        error.describe(),
        "title: Too big: expected string to have <=200 characters"
    );
}

#[test]
fn a_task_from_a_template_has_a_title_and_maybe_a_repository() {
    let both = from_template_input(Some(&json!({"title": " T ", "repo": "my-repo"})));
    assert_eq!(
        both.unwrap(),
        ("T".to_string(), Some("my-repo".to_string()), vec![])
    );
    let none = from_template_input(Some(&json!({"title": "T", "repo": null})));
    assert_eq!(none.unwrap(), ("T".to_string(), None, vec![]));
    // Labels from the Add task picker: normalised, blank ones dropped.
    let labels = from_template_input(Some(&json!({"title": "T", "labels": [" UI ", "", "ui"]})));
    assert_eq!(labels.unwrap().2, ["ui"]);
    let error = failed(from_template_input(Some(
        &json!({"title": "T", "repo": "Bad Repo"}),
    )));
    assert_eq!(
        error.describe(),
        "repo: A repository id is lower case words joined by \"-\""
    );
}

#[test]
fn attachments_are_optional_and_hold_a_name_and_data() {
    assert_eq!(attachments_body(&json!({})).unwrap(), vec![]);
    let body = json!({"attachments": [{"name": "a.png", "data": "QQ=="}]});
    assert_eq!(
        attachments_body(&body).unwrap(),
        [Upload {
            name: "a.png".into(),
            data: "QQ==".into()
        }]
    );
}

#[test]
fn attachments_name_each_field_that_is_wrong() {
    let error = failed(attachments_body(
        &json!({"attachments": [{"name": "", "data": 1}]}),
    ));
    assert_eq!(
        error.describe(),
        format!(
            "attachments.0.name: {EMPTY}; \
             attachments.0.data: Invalid input: expected string, received number"
        )
    );
}

#[test]
fn a_task_takes_at_most_20_attachments() {
    let files: Vec<Value> = (0..21)
        .map(|n| json!({"name": format!("{n}.txt"), "data": ""}))
        .collect();
    let error = failed(attachments_body(&json!({"attachments": files})));
    assert_eq!(
        error.describe(),
        "attachments: Too big: expected array to have <=20 items"
    );
}

#[test]
fn labels_are_normalised_on_create_update_and_template() {
    let names = json!(["  Implement ", "implement", "UI", "a   b", "  ", ""]);
    let body = json!({"title": "x", "labels": names});
    let map = create_task_input(Some(&body)).unwrap();
    assert_eq!(map["labels"], json!(["implement", "ui", "a b"]));
    let body = json!({"labels": [" Bug ", "BUG", "", "  "]});
    let map = update_task_input(Some(&body)).unwrap();
    assert_eq!(map["labels"], json!(["bug"]));
    let body = json!({"name": "N", "title": "T", "labels": ["X", "x", "", "  "]});
    let map = template_input(Some(&body)).unwrap();
    assert_eq!(map["labels"], json!(["x"]));
    // Only blank names: an empty list, not a 400.
    let body = json!({"labels": ["", "  "]});
    let map = update_task_input(Some(&body)).unwrap();
    assert_eq!(map["labels"], json!([]));
}

#[test]
fn labels_over_the_limits_are_refused() {
    let many: Vec<String> = (0..11).map(|n| format!("l{n}")).collect();
    let body = json!({"title": "x", "labels": many});
    let text = failed(create_task_input(Some(&body))).describe();
    assert!(text.contains("labels: Too big: expected array to have <=10 items"));
    let body = json!({"labels": ["x".repeat(25)]});
    let text = failed(update_task_input(Some(&body))).describe();
    assert!(text.contains("labels.0: Too big: expected string to have <=24 characters"));
    // Characters count, not bytes: 24 multi-byte characters are fine.
    let body = json!({"labels": ["\u{e9}".repeat(24)]});
    assert!(update_task_input(Some(&body)).is_ok());
    // Repeats count once; 10 distinct labels are fine.
    let mut ten: Vec<String> = (0..10).map(|n| format!("L{n}")).collect();
    ten.push("l0".into());
    let body = json!({"title": "x", "labels": ten});
    assert!(create_task_input(Some(&body)).is_ok());
}

#[test]
fn more_than_a_thousand_label_items_are_refused_before_the_dedupe() {
    let body = json!({"labels": vec!["a"; 1001]});
    let text = failed(update_task_input(Some(&body))).describe();
    assert!(text.contains("labels: Too big: expected array to have <=1000 items"));
    let body = json!({"labels": vec!["a"; 1000]});
    assert!(update_task_input(Some(&body)).is_ok());
}

#[test]
fn an_update_keeps_stored_labels_over_the_limits_but_not_new_ones() {
    let long = "x".repeat(30);
    let stored = vec![long.clone()];
    let body = json!({"labels": [&long, "ui"]});
    assert!(update_task_input_for(Some(&body), &stored).is_ok());
    assert!(update_task_input(Some(&body)).is_err());
    let body = json!({"labels": [&long, "y".repeat(30)]});
    assert!(update_task_input_for(Some(&body), &stored).is_err());
    // Count: 12 stored allow 11 or 12, not 13.
    let twelve: Vec<String> = (0..12).map(|n| format!("l{n}")).collect();
    let body = json!({"labels": &twelve[..11]});
    assert!(update_task_input_for(Some(&body), &twelve).is_ok());
    let mut more = twelve.clone();
    more.push("l12".into());
    let body = json!({"labels": more});
    assert!(update_task_input_for(Some(&body), &twelve).is_err());
}
