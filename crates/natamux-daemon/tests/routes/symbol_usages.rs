//! `GET /tasks/:id/symbols/usages` (T-0443): the answer, the checks and the errors.

use serde_json::json;

use crate::git_repo::git_daemon;
use crate::server::{TOKEN, TestDaemon};

const FOUND: &str = "/tasks/T-0001/symbols/usages?name=target&kind=function";

/// The code index is off after an install (T-0468).
async fn index_on(d: &TestDaemon) {
    let (status, answer) = put(d, "/symbols/enabled?on=true").await;
    assert_eq!((status, &answer), (200, &json!({})));
}

async fn put(d: &TestDaemon, path: &str) -> (u16, serde_json::Value) {
    d.call(hyper::Method::PUT, path, Some(TOKEN)).await
}

#[tokio::test(flavor = "multi_thread")]
async fn answers_the_usages_of_a_name_without_its_declaration() {
    let d = git_daemon("usages-found").await;
    index_on(&d).await;
    let workspace = d.task_with_workspace().await;
    std::fs::write(workspace.join("a.rs"), "fn target() {}\n").unwrap();
    std::fs::write(workspace.join("b.rs"), "fn b() {\n    target();\n}\n").unwrap();

    let url = format!("{FOUND}&path=a.rs&row=0&column=3");
    let (status, answer) = d.get(&url).await;

    assert_eq!(status, 200, "{answer}");
    assert_eq!(
        answer["usages"],
        json!([{
            "path": "b.rs", "row": 1, "column": 4,
            "lineText": "target();", "range": [0, 6],
        }])
    );
    assert_eq!(answer["next"], json!(null));
    assert_eq!(answer["truncated"], json!(null));
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_a_missing_name_a_bad_kind_and_a_bad_place_with_400() {
    let d = git_daemon("usages-400").await;
    index_on(&d).await;
    d.task_with_workspace().await;
    let long = "a".repeat(1025);
    for bad in [
        "/tasks/T-0001/symbols/usages?kind=function".to_string(),
        "/tasks/T-0001/symbols/usages?name=&kind=function".to_string(),
        "/tasks/T-0001/symbols/usages?name=target".to_string(),
        "/tasks/T-0001/symbols/usages?name=target&kind=nonsense".to_string(),
        format!("{FOUND}&row=-1"),
        format!("{FOUND}&column=x"),
        format!("/tasks/T-0001/symbols/usages?name={long}&kind=function"),
    ] {
        assert_eq!(d.get(&bad).await.0, 400, "{bad}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn answers_404_for_an_unknown_task_and_409_without_a_workspace() {
    let d = git_daemon("usages-404").await;
    index_on(&d).await;
    d.make_task("Fix the bug").await;
    assert_eq!(d.get(FOUND).await.0, 409);
    let unknown = "/tasks/T-0099/symbols/usages?name=target&kind=function";
    assert_eq!(d.get(unknown).await.0, 404);
}

/// `PUT /symbols/types`: the app's extensions, kept for every project.
#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_apps_extensions_and_refuses_a_too_long_list() {
    let d = git_daemon("symbol-types").await;
    index_on(&d).await;
    d.task_with_workspace().await;

    let (status, answer) = put(&d, "/symbols/types?types=phpx:PHP").await;
    assert_eq!(status, 200, "{answer}");

    let long = format!("/symbols/types?types={}", "a".repeat(4097));
    assert_eq!(put(&d, &long).await.0, 400);
}

/// `PUT /symbols/enabled` (T-0468): off after an install; the switch is kept as a marker file.
#[tokio::test(flavor = "multi_thread")]
async fn the_index_is_off_until_the_switch_turns_it_on() {
    let d = git_daemon("symbol-switch").await;
    let workspace = d.task_with_workspace().await;
    std::fs::write(workspace.join("a.rs"), "fn target() {}\n").unwrap();
    let marker = d.root.join("data/symbols/on");
    let state = "/tasks/T-0001/symbols/state";
    let lookups = [
        format!("{FOUND}&path=a.rs&row=0&column=3"),
        "/tasks/T-0001/symbols?query=target".to_string(),
        "/tasks/T-0001/symbols/definitions?name=target&want=function".to_string(),
    ];

    assert!(!marker.exists());
    assert_eq!(d.get(state).await.1["state"], "off");
    for lookup in &lookups {
        let (status, answer) = d.get(lookup).await;
        assert_eq!(status, 409, "{lookup}: {answer}");
        assert!(answer.to_string().contains("The code index is off"));
    }
    assert!(!d.root.join("data/symbols").exists());

    index_on(&d).await;
    assert!(marker.is_file());
    for lookup in &lookups {
        assert_eq!(d.get(lookup).await.0, 200, "{lookup}");
    }

    assert_eq!(put(&d, "/symbols/enabled?on=false").await.0, 200);
    assert!(!marker.exists());
    assert_eq!(d.get(state).await.1["state"], "off");
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_a_switch_value_that_is_not_true_or_false_with_400() {
    let d = git_daemon("symbol-switch-400").await;
    for bad in [
        "/symbols/enabled",
        "/symbols/enabled?on=",
        "/symbols/enabled?on=maybe",
        "/symbols/enabled?on=true&on=false",
    ] {
        assert_eq!(put(&d, bad).await.0, 400, "{bad}");
    }
    assert!(!d.root.join("data/symbols/on").exists());
}
