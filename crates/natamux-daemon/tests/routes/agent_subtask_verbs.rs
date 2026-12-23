//! What the agent token of a parent may do with a subtask besides its start: tell, cancel, send
//! back and start again. T-0001 is the parent, T-0002 another task, T-0003 a subtask of T-0001.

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

/// Regression test: the agent was told to cancel a task that it may not touch.
#[tokio::test(flavor = "multi_thread")]
async fn a_cancel_by_an_agent_names_no_task_that_is_not_its_own() {
    let d = three_tasks("subtask-cancel-other").await;
    let parent = d.agent_token("T-0001");
    for child_of in [Some("T-0001"), None] {
        let next = json!({ "title": "Next", "parentId": child_of, "dependsOn": ["T-0003"] });
        assert_eq!(post(&d, "/tasks", TOKEN, &next).await.0, 201);
    }

    let (status, answer) = post(&d, "/tasks/T-0003/cancel", &parent, &json!({})).await;

    assert_eq!(status, 200, "{answer}");
    let next = answer["next"].as_str().unwrap();
    assert!(next.starts_with("T-0004 waits for T-0003"), "{next}");
}

/// The owner cancels a task of their own in the app, not here.
#[tokio::test(flavor = "multi_thread")]
async fn cancel_refuses_a_task_with_no_parent() {
    let d = three_tasks("subtask-cancel-top").await;
    let (status, answer) = post(&d, "/tasks/T-0002/cancel", TOKEN, &json!({})).await;
    assert_eq!(status, 409);
    assert_eq!(answer["message"], "T-0002 is not a subtask");
}

/// The send back itself is in `tests/stage_runner/send_back_done.rs`.
#[tokio::test(flavor = "multi_thread")]
async fn only_the_parents_agent_sends_a_done_subtask_back() {
    let d = three_tasks("subtask-back").await;
    let parent = d.agent_token("T-0001");
    let child = d.agent_token("T-0003");
    let path = "/tasks/T-0003/back";
    let body = json!({ "to": "implement", "text": "Add tests" });

    let (status, answer) = post(&d, path, &parent, &body).await;
    assert_eq!(status, 409, "{answer}");
    assert_eq!(answer["message"], "T-0003 is draft, not done");

    let payload = json!({ "to": "done" });
    let done = json!({ "source": "human", "type": "state.overridden", "payload": payload });
    let (status, _) = post(&d, "/tasks/T-0003/events", TOKEN, &done).await;
    assert!(status < 300, "{status}");
    for token in [child.as_str(), TOKEN] {
        assert_eq!(post(&d, path, token, &body).await.0, 403);
    }
    let no_text = json!({ "to": "implement" });
    assert_eq!(post(&d, path, &parent, &no_text).await.0, 400);
    let (status, answer) = post(&d, path, &parent, &body).await;
    assert_eq!(status, 409, "{answer}");
    let message = answer["message"].as_str().unwrap();
    assert!(message.contains("T-0003 is gone"), "{message}");
    // The agent of the subtask cannot send the event itself.
    let own = json!({ "source": "system", "type": "stage.reopened", "payload": {
        "to": "implement", "by": "parent", "from": "T-0001",
    } });
    let (status, _) = post(&d, "/tasks/T-0003/events", &child, &own).await;
    assert_eq!(status, 403);
}

/// Regression test: an agent started in the done subtask, on no stage and with no checks, and the
/// parent waited for a notice that never came.
#[tokio::test(flavor = "multi_thread")]
async fn an_agent_starts_nothing_in_a_finished_subtask() {
    let d = three_tasks("subtask-start-done").await;
    let parent = d.agent_token("T-0001");
    d.give_workspace("T-0003");
    let payload = json!({ "to": "done" });
    let done = json!({ "source": "human", "type": "state.overridden", "payload": payload });
    let (status, _) = post(&d, "/tasks/T-0003/events", TOKEN, &done).await;
    assert!(status < 300, "{status}");
    let child = json!({ "title": "D", "parentId": "T-0001" });
    let (status, made) = post(&d, "/tasks", TOKEN, &child).await;
    assert_eq!(status, 201, "{made}");
    let (status, _) = post(&d, "/tasks/T-0004/cancel", TOKEN, &json!({})).await;
    assert_eq!(status, 200);

    for (id, way_out) in [
        ("T-0003", "natamux task back T-0003"),
        ("T-0004", "Make a new subtask"),
    ] {
        let body = json!({ "prompt": "Fix the dates" });
        let path = format!("/tasks/{id}/agent");
        let (status, answer) = post(&d, &path, &parent, &body).await;
        assert_eq!(status, 409, "{answer}");
        let message = answer["message"].as_str().unwrap();
        assert!(message.contains(way_out), "{message}");
    }
    assert!(d.ptys().is_empty());
}
