//! `GET /tasks/:id/symbols/usages` (T-0443): the answer, the checks and the errors.

use serde_json::json;

use crate::git_repo::git_daemon;
use crate::server::TOKEN;

const FOUND: &str = "/tasks/T-0001/symbols/usages?name=target&kind=function";

#[tokio::test(flavor = "multi_thread")]
async fn answers_the_usages_of_a_name_without_its_declaration() {
    let d = git_daemon("usages-found").await;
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
    d.make_task("Fix the bug").await;
    assert_eq!(d.get(FOUND).await.0, 409);
    let unknown = "/tasks/T-0099/symbols/usages?name=target&kind=function";
    assert_eq!(d.get(unknown).await.0, 404);
}

/// `PUT /symbols/types`: the app's extensions, kept for every project.
#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_apps_extensions_and_refuses_a_too_long_list() {
    let d = git_daemon("symbol-types").await;
    d.task_with_workspace().await;

    let put = hyper::Method::PUT;
    let (status, answer) = d
        .call(put.clone(), "/symbols/types?types=phpx:PHP", Some(TOKEN))
        .await;
    assert_eq!(status, 200, "{answer}");

    let long = format!("/symbols/types?types={}", "a".repeat(4097));
    assert_eq!(d.call(put, &long, Some(TOKEN)).await.0, 400);
}
