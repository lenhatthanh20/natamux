//! What the agent token of a parent may do with a subtask besides its start: tell, cancel and
//! start again. T-0001 is the parent, T-0002 another task, T-0003 a subtask of T-0001.

use hyper::Method;
use serde_json::{Value, json};

use crate::agent_scope::three_tasks;
use crate::server::{TOKEN, TestDaemon};

async fn post(d: &TestDaemon, path: &str, token: &str, body: &Value) -> (u16, Value) {
    d.send(Method::POST, path, Some(token), body).await
}

/// The newest event of `kind` in the log of the subtask.
async fn last_event(d: &TestDaemon, kind: &str) -> Value {
    let (status, log) = d
        .call(Method::GET, "/tasks/T-0003/events", Some(TOKEN))
        .await;
    assert_eq!(status, 200, "{log}");
    let events = log["events"].as_array().unwrap();
    let found = events
        .iter()
        .rfind(|stored| stored["event"]["type"] == kind);
    found.unwrap()["event"].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_message_is_logged_with_who_sent_it() {
    let d = three_tasks("subtask-tell").await;
    let parent = d.agent_token("T-0001");
    let path = "/tasks/T-0003/tell";

    let sent = post(&d, path, &parent, &json!({ "text": " Use userId. " })).await;
    assert_eq!(sent, (201, json!({ "queued": true })));
    let event = last_event(&d, "task.messaged").await;
    // `agent` would read as a sign of life of the subtask's own agent.
    assert_eq!(event["source"], "system");
    assert_eq!(
        event["payload"],
        json!({ "text": "Use userId.", "by": "parent", "from": "T-0001" })
    );
    let (status, _) = post(&d, path, TOKEN, &json!({ "text": "Skip docs." })).await;
    assert_eq!(status, 201);
    let event = last_event(&d, "task.messaged").await;
    assert_eq!(
        event["payload"],
        json!({ "text": "Skip docs.", "by": "owner" })
    );

    for wrong in [json!({}), json!({ "text": "x".repeat(4001) })] {
        assert_eq!(post(&d, path, &parent, &wrong).await.0, 400);
    }
    // Only a subtask, and never by its own agent.
    let text = json!({ "text": "Hi" });
    assert_eq!(post(&d, "/tasks/T-0002/tell", TOKEN, &text).await.0, 409);
    assert_eq!(post(&d, "/tasks/T-0002/tell", &parent, &text).await.0, 403);
    let child = d.agent_token("T-0003");
    assert_eq!(post(&d, path, &child, &text).await.0, 403);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancelled_subtask_frees_its_place_and_takes_no_more_messages() {
    let d = three_tasks("subtask-cancel").await;
    let parent = d.agent_token("T-0001");
    let more = json!({ "title": "More", "parentId": "T-0001" });
    for _ in 0..4 {
        assert_eq!(post(&d, "/tasks", &parent, &more).await.0, 201);
    }
    assert_eq!(post(&d, "/tasks", &parent, &more).await.0, 409);
    let path = "/tasks/T-0003/cancel";
    let child = d.agent_token("T-0003");
    assert_eq!(post(&d, path, &child, &json!({})).await.0, 403);

    let (status, answer) = post(&d, path, &parent, &json!({})).await;

    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["task"]["state"], "cancelled");
    let event = last_event(&d, "task.cancelled").await;
    assert_eq!(event["source"], "system");
    assert_eq!(
        event["payload"],
        json!({ "by": "parent", "from": "T-0001" })
    );
    assert_eq!(post(&d, "/tasks", &parent, &more).await.0, 201);
    let (status, again) = post(&d, path, &parent, &json!({})).await;
    assert_eq!(status, 409);
    assert_eq!(again["message"], "T-0003 is already cancelled");
    let text = json!({ "text": "Hi" });
    let late = post(&d, "/tasks/T-0003/tell", &parent, &text).await;
    assert_eq!(late.0, 409);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_names_the_open_tasks_that_depend_on_the_subtask() {
    let d = three_tasks("subtask-cancel-stuck").await;
    let parent = d.agent_token("T-0001");
    let next = json!({ "title": "Next", "parentId": "T-0001", "dependsOn": ["T-0003"] });
    assert_eq!(post(&d, "/tasks", &parent, &next).await.0, 201);

    let (status, answer) = post(&d, "/tasks/T-0003/cancel", &parent, &json!({})).await;

    assert_eq!(status, 200, "{answer}");
    assert_eq!(
        answer["next"],
        "T-0004 waits for T-0003 and will not start: cancel it and create it again without \
         T-0003."
    );
}

/// The owner cancels a task of their own in the app, not here.
#[tokio::test(flavor = "multi_thread")]
async fn cancel_refuses_a_task_with_no_parent() {
    let d = three_tasks("subtask-cancel-top").await;
    let (status, answer) = post(&d, "/tasks/T-0002/cancel", TOKEN, &json!({})).await;
    assert_eq!(status, 409);
    assert_eq!(answer["message"], "T-0002 is not a subtask");
}
