//! `PATCH /repos/:id`: the user gives a project a new name. Its id and folder stay.

use std::sync::{Arc, Mutex};

use hyper::Method;
use serde_json::{Value, json};

use crate::git_repo::git_daemon;
use crate::server::{TOKEN, TestDaemon};

async fn patch(d: &TestDaemon, id: &str, token: &str, body: Value) -> (u16, Value) {
    let path = format!("/repos/{id}");
    d.send(Method::PATCH, &path, Some(token), &body).await
}

#[tokio::test(flavor = "multi_thread")]
async fn renames_and_tells_the_dashboards() {
    let d = git_daemon("repos-rename").await;
    let (_, before) = d.get("/repos").await;
    let messages: Arc<Mutex<Vec<&'static str>>> = Arc::default();
    let sink = Arc::clone(&messages);
    d.daemon
        .state
        .bus
        .subscribe(move |message| sink.lock().unwrap().push(message.kind()));

    let (status, answer) = patch(&d, "default", TOKEN, json!({ "name": " Shop " })).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["repo"]["id"], "default");
    assert_eq!(answer["repo"]["name"], "Shop");
    let (_, listed) = d.get("/repos").await;
    assert_eq!(listed["repos"][0]["name"], "Shop");
    assert_eq!(listed["repos"][0]["path"], before["repos"][0]["path"]);

    // A bad name and an unknown project: nothing changes, no message.
    assert_eq!(
        patch(&d, "default", TOKEN, json!({ "name": "" })).await.0,
        400
    );
    assert_eq!(patch(&d, "default", TOKEN, json!({})).await.0, 400);
    assert_eq!(
        patch(&d, "nope", TOKEN, json!({ "name": "x" })).await.0,
        404
    );
    assert_eq!(
        patch(&d, "Bad_id", TOKEN, json!({ "name": "x" })).await.0,
        400
    );
    let (_, listed) = d.get("/repos").await;
    assert_eq!(listed["repos"][0]["name"], "Shop");
    assert_eq!(*messages.lock().unwrap(), ["repos.changed"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_the_agent_token() {
    let d = git_daemon("repos-rename-agent").await;
    let agent = d.agent_token("T-0001");
    let (status, _) = patch(&d, "default", &agent, json!({ "name": "x" })).await;
    assert_eq!(status, 403);
    let (_, listed) = d.get("/repos").await;
    assert_eq!(listed["repos"][0]["name"], "default");
}
