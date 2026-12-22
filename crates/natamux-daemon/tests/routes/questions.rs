//! `POST /tasks/:id/questions` and `POST /tasks/:id/answers` through the router: T-0001 is the
//! parent, T-0002 another task, T-0003 a subtask of T-0001. The agent tokens have the Strict
//! minimum only, so both routes must be in it (design-delegation 5.1, 5.4, 8.2).

use hyper::Method;
use natamux_core::security::{AgentApi, Forced, SecurityMode, StrictSettings, force};
use serde_json::{Value, json};

use crate::server::{TOKEN, TestDaemon, bare};

async fn family(name: &str) -> TestDaemon {
    let d = bare(name).await;
    for body in [
        json!({ "title": "Parent" }),
        json!({ "title": "Other" }),
        json!({ "title": "Child", "parentId": "T-0001" }),
    ] {
        let (status, made) = d.send(Method::POST, "/tasks", Some(TOKEN), &body).await;
        assert_eq!(status, 201, "{made}");
    }
    d
}

fn minimum() -> Forced {
    force(SecurityMode::Strict(StrictSettings {
        agent_api: AgentApi::default(),
        ..StrictSettings::default()
    }))
}

async fn post(d: &TestDaemon, path: &str, token: &str, body: Value) -> (u16, Value) {
    d.send(Method::POST, path, Some(token), &body).await
}

#[tokio::test]
async fn a_subtask_asks_its_own_parent_and_no_other_task() {
    let d = family("questions-ask").await;
    let _strict = minimum();
    let child = d.agent_token("T-0003");
    let ask = json!({ "message": "Which API?", "to": "parent", "terminal": "1" });
    let path = "/tasks/T-0003/questions";
    for id in ["T-0003/q1", "T-0003/q2"] {
        let answer = post(&d, path, &child, ask.clone()).await;
        // The parent never started, so the line waits.
        let receipt = json!({ "question": { "id": id }, "held": "draft" });
        assert_eq!(answer, (201, receipt));
    }
    let other = post(&d, "/tasks/T-0002/questions", &child, ask.clone()).await;
    assert_eq!(other.0, 403);

    let parent = d.agent_token("T-0001");
    let orphan = post(&d, "/tasks/T-0001/questions", &parent, ask.clone()).await;
    let message = "T-0001 has no parent task. Ask the owner with natamux ask \"<question>\".";
    assert_eq!(
        orphan,
        (409, json!({ "error": "conflict", "message": message }))
    );
    for wrong in [json!(""), json!("x".repeat(2001)), json!(42)] {
        let body = json!({ "message": wrong, "to": "parent" });
        assert_eq!(post(&d, path, &child, body).await.0, 400, "{wrong}");
    }
}

#[tokio::test]
async fn the_parent_or_the_owner_answers_and_the_first_answer_wins() {
    let d = family("questions-answer").await;
    let _strict = minimum();
    let child = d.agent_token("T-0003");
    let ask = json!({ "message": "Which API?", "to": "parent" });
    for _ in 0..2 {
        let asked = post(&d, "/tasks/T-0003/questions", &child, ask.clone()).await;
        assert_eq!(asked.0, 201, "{}", asked.1);
    }
    let parent = d.agent_token("T-0001");
    let path = "/tasks/T-0001/answers";
    let reply = |question: &str, answer: Value| json!({ "question": question, "answer": answer });

    let first = post(&d, path, &parent, reply("T-0003/q1", json!("REST"))).await;
    assert_eq!(first, (200, json!({ "answered": true, "by": "parent" })));
    let again = post(&d, path, TOKEN, reply("T-0003/q1", json!("gRPC"))).await;
    assert_eq!(again, (200, json!({ "answered": false, "by": "parent" })));
    let owner = post(&d, path, TOKEN, reply("T-0003/q2", json!("8080"))).await;
    assert_eq!(owner, (200, json!({ "answered": true, "by": "owner" })));

    for question in ["nope", "T-0002/q1", "T-0003/q9"] {
        let (status, body) = post(&d, path, &parent, reply(question, json!("REST"))).await;
        assert_eq!(status, 404, "{body}");
        let message = format!("No question {question} for T-0001");
        assert_eq!(body["message"], message);
    }
    for wrong in [json!(" "), json!("x".repeat(4001))] {
        let (status, body) = post(&d, path, &parent, reply("T-0003/q2", wrong)).await;
        assert_eq!(status, 400, "{body}");
    }
    // Only the parent's own token answers for it.
    let (status, _) = post(&d, path, &child, reply("T-0003/q2", json!("REST"))).await;
    assert_eq!(status, 403);
}

#[tokio::test]
async fn the_parent_passes_a_question_on_to_the_owner() {
    let d = family("questions-to-owner").await;
    let _strict = minimum();
    let child = d.agent_token("T-0003");
    let ask = json!({ "message": "Which API?", "to": "parent" });
    let asked = post(&d, "/tasks/T-0003/questions", &child, ask).await;
    assert_eq!(asked.0, 201, "{}", asked.1);
    let parent = d.agent_token("T-0001");
    let path = "/tasks/T-0001/answers";
    let to_owner = |question: &str| json!({ "question": question, "toOwner": true });

    let (status, _) = post(&d, path, &child, to_owner("T-0003/q1")).await;
    assert_eq!(status, 403);
    let (status, _) = post(&d, path, &parent, to_owner("T-0003/q9")).await;
    assert_eq!(status, 404);
    let passed = post(&d, path, &parent, to_owner("T-0003/q1")).await;
    let expected = json!({ "answered": false, "toOwner": true });
    assert_eq!(passed, (200, expected));

    let answer = json!({ "question": "T-0003/q1", "answer": "REST" });
    let owner = post(&d, path, TOKEN, answer).await;
    assert_eq!(owner, (200, json!({ "answered": true, "by": "owner" })));
    let late = post(&d, path, &parent, to_owner("T-0003/q1")).await;
    assert_eq!(late, (200, json!({ "answered": false, "by": "owner" })));
}

#[tokio::test]
async fn the_events_route_refuses_the_question_events() {
    let d = family("questions-events").await;
    let child = d.agent_token("T-0003");
    let path = "/tasks/T-0003/events";
    let (_, before) = d.call(Method::GET, path, Some(TOKEN)).await;
    for kind in ["question.asked", "question.escalated", "question.answered"] {
        let body = json!({ "source": "agent", "type": kind, "payload": {} });
        let (status, refused) = post(&d, path, &child, body).await;
        assert_eq!(status, 400, "{kind}: {refused}");
        let text = "This event is recorded by the daemon, not sent by clients";
        assert!(refused.to_string().contains(text), "{kind}: {refused}");
    }
    let (_, after) = d.call(Method::GET, path, Some(TOKEN)).await;
    assert_eq!(after["events"], before["events"]);
}
