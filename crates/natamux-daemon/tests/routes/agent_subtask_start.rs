//! T-0506 A6: what the agent token of a parent may start, with tasks A (T-0001), B (T-0002,
//! another task) and C (T-0003, a subtask of A).

use hyper::Method;
use serde_json::json;

use crate::agent_scope::{denied_lines, three_tasks};
use crate::server::TOKEN;

/// T-0506 A6: the parent's agent token passes the router to start its subtask's agent.
#[tokio::test(flavor = "multi_thread")]
async fn lets_the_parent_agent_start_the_agent_of_its_subtask() {
    let d = three_tasks("subtask-start-ok").await;
    let a = d.agent_token("T-0001");
    let body = json!({ "agent": "claude-code" });

    // The test project is no git repository, so the start itself may fail: only the router counts.
    let (status, answer) = d
        .send(Method::POST, "/tasks/T-0003/agent", Some(&a), &body)
        .await;
    assert_ne!(status, 403, "{answer}");
    let (status, answer) = d
        .send(
            Method::POST,
            "/tasks/T-0003/workspace",
            Some(&a),
            &json!({}),
        )
        .await;
    assert_ne!(status, 403, "{answer}");
}

/// T-0506 A6: the subtask of another task is refused, with one audit line.
#[tokio::test(flavor = "multi_thread")]
async fn refuses_the_agent_of_the_subtask_of_another_task_with_one_audit_line() {
    let d = three_tasks("subtask-start-other").await;
    let on = json!({ "strict": false, "data": { "auditLog": true } });
    let (status, _) = d.send(Method::PUT, "/security", Some(TOKEN), &on).await;
    assert_eq!(status, 200);
    let child = json!({ "title": "D", "parentId": "T-0002" });
    let (status, made) = d.send(Method::POST, "/tasks", Some(TOKEN), &child).await;
    assert_eq!(status, 201, "{made}");
    let a = d.agent_token("T-0001");
    let body = json!({ "agent": "claude-code" });

    let (status, _) = d
        .send(Method::POST, "/tasks/T-0004/agent", Some(&a), &body)
        .await;

    assert_eq!(status, 403);
    assert_eq!(denied_lines(&d), 1);
}

/// T-0506 A6: a subtask's agent cannot make a subtask under itself.
#[tokio::test(flavor = "multi_thread")]
async fn refuses_a_subtask_of_a_subtask_made_by_the_subtask_agent() {
    let d = three_tasks("subtask-of-subtask").await;
    let c = d.agent_token("T-0003");
    let body = json!({ "title": "E", "parentId": "T-0003" });

    let (status, answer) = d.send(Method::POST, "/tasks", Some(&c), &body).await;

    assert_eq!(status, 400, "{answer}");
    assert_eq!(
        answer["message"],
        "T-0003 is a subtask; a subtask cannot have subtasks. Its agent can ask the parent with \
         natamux ask --to parent \"<question>\"."
    );
}
