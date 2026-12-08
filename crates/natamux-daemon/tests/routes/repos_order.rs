//! `PUT /repos/order`: the user drags a project to a new place in the sidebar.

use std::sync::{Arc, Mutex};

use hyper::Method;
use serde_json::{Value, json};

use crate::git_repo::git_daemon;
use crate::repos::{add, make_repo, path_text};
use crate::server::{TOKEN, TestDaemon};

const ORDER: &str = "/repos/order";

async fn ids(d: &TestDaemon) -> Vec<String> {
    let (_, listed) = d.get("/repos").await;
    listed["repos"]
        .as_array()
        .unwrap()
        .iter()
        .map(|repo| repo["id"].as_str().unwrap().to_owned())
        .collect()
}

async fn put(d: &TestDaemon, token: &str, body: Value) -> u16 {
    d.send(Method::PUT, ORDER, Some(token), &body).await.0
}

#[tokio::test(flavor = "multi_thread")]
async fn saves_the_order_and_tells_the_dashboards() {
    let d = git_daemon("repos-order").await;
    for name in ["a", "b"] {
        let folder = make_repo(&d, name, false);
        add(&d, json!({ "path": path_text(&folder) })).await;
    }
    let messages: Arc<Mutex<Vec<&'static str>>> = Arc::default();
    let sink = Arc::clone(&messages);
    d.daemon
        .state
        .bus
        .subscribe(move |message| sink.lock().unwrap().push(message.kind()));

    assert_eq!(
        put(&d, TOKEN, json!({ "ids": ["b", "default", "a"] })).await,
        204
    );
    assert_eq!(ids(&d).await, ["b", "default", "a"]);

    // A list that is not the stored one, then a bad body: nothing changes, no message.
    assert_eq!(put(&d, TOKEN, json!({ "ids": ["b", "a"] })).await, 409);
    assert_eq!(put(&d, TOKEN, json!({ "ids": ["b", "b", "a"] })).await, 409);
    assert_eq!(put(&d, TOKEN, json!({ "ids": "b" })).await, 400);
    assert_eq!(put(&d, TOKEN, json!({})).await, 400);
    assert_eq!(ids(&d).await, ["b", "default", "a"]);
    assert_eq!(*messages.lock().unwrap(), ["repos.changed"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_the_agent_token() {
    let d = git_daemon("repos-order-agent").await;
    let agent = d.agent_token("T-0001");
    assert_eq!(put(&d, &agent, json!({ "ids": ["default"] })).await, 403);
}
