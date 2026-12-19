//! T-0489: the phone approves a stage that waits at a manual gate, or sends the task back.

use hyper::Method;
use serde_json::{Value, json};

use crate::mobile::{Phone, pair, turn_on};
use crate::server::{TOKEN, TestDaemon, bare};

/// T-0001 at Implement in review, with a workspace, and a paired phone.
async fn waiting(name: &str) -> (TestDaemon, Phone, String) {
    let d = bare(name).await;
    d.set_simple_pipeline();
    let id = d.make_task("Waits").await;
    d.give_workspace(&id);
    let payload = json!({ "to": "review", "stage": "implement" });
    let body = json!({ "source": "human", "type": "state.overridden", "payload": payload });
    let path = format!("/tasks/{id}/events");
    let (status, answer) = d.send(Method::POST, &path, Some(TOKEN), &body).await;
    assert!(status < 300, "{answer}");
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    (d, phone, token)
}

async fn last_event(d: &TestDaemon) -> Value {
    let (_, body) = d
        .call(Method::GET, "/tasks/T-0001/events", Some(TOKEN))
        .await;
    let events = body["events"].as_array().unwrap();
    events[events.len() - 1]["event"].clone()
}

fn stage_lines(d: &TestDaemon) -> Vec<String> {
    let audit = std::fs::read_to_string(d.root.join("data/mobile/audit.log")).unwrap_or_default();
    audit
        .lines()
        .filter(|line| line.contains(" approve ") || line.contains(" send-back "))
        .map(String::from)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_task_in_review_waits_for_approve_with_its_back_to_list() {
    let (d, phone, token) = waiting("mobile-approve-view").await;
    let list = phone.get("/tasks", &token).await.json();
    let row = &list["tasks"][0];
    assert_eq!(row["id"], "T-0001", "{list}");
    assert_eq!(row["group"], "needs-you");
    assert_eq!(row["waits"], "approve");
    let one = phone.get("/tasks/T-0001", &token).await.json();
    let approve = &one["approve"];
    assert_eq!(approve["stage"], "implement", "{one}");
    assert!(approve["name"].is_string());
    let ids: Vec<&str> = approve["backTo"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["context", "implement"], "{one}");
    assert_eq!(approve["to"], "implement");

    // Another state: no approve field, and no wait.
    let payload = json!({ "to": "running" });
    let body = json!({ "source": "human", "type": "state.overridden", "payload": payload });
    d.send(Method::POST, "/tasks/T-0001/events", Some(TOKEN), &body)
        .await;
    let one = phone.get("/tasks/T-0001", &token).await.json();
    assert!(one.get("approve").is_none(), "{one}");
    assert_eq!(one["waits"], Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn approve_records_a_human_approval_and_moves_the_task_on() {
    let (d, phone, token) = waiting("mobile-approve-ok").await;
    let body = json!({ "action": "approve", "stage": "implement" });
    let answer = phone.post("/tasks/T-0001/stage", &token, &body).await;
    assert_eq!(answer.status, 200);
    let answer = answer.json();
    assert_eq!(answer["ok"], true);
    assert_eq!(answer["task"]["id"], "T-0001");
    assert_ne!(answer["task"]["stage"], "implement", "{answer}");
    let event = last_event(&d).await;
    assert_eq!(event["type"], "stage.approved");
    assert_eq!(event["source"], "human");
    let lines = stage_lines(&d);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains(" approve device="), "{lines:?}");
    assert!(
        lines[0].contains("task=T-0001 len=- result=ok"),
        "{lines:?}"
    );

    // A late tap: the task no longer waits, so nothing is added.
    let before = d.events_of("T-0001").await;
    let late = phone.post("/tasks/T-0001/stage", &token, &body).await;
    assert_eq!(late.status, 409);
    assert_eq!(d.events_of("T-0001").await, before);
    let lines = stage_lines(&d);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[1].contains("result=refused"), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn send_back_records_the_stage_and_reason_but_logs_only_its_length() {
    let (d, phone, token) = waiting("mobile-approve-back").await;
    let secret = "SECRET-SEND-BACK-REASON";
    let body = json!({
        "action": "send-back", "stage": "implement", "to": "implement", "reason": secret,
    });
    let answer = phone.post("/tasks/T-0001/stage", &token, &body).await;
    assert_eq!(answer.status, 200, "{}", answer.json());
    let event = last_event(&d).await;
    assert_eq!(event["type"], "stage.reopened");
    assert_eq!(event["source"], "human");
    assert_eq!(event["payload"]["to"], "implement");
    assert_eq!(event["payload"]["reason"], secret);
    let audit = std::fs::read_to_string(d.root.join("data/mobile/audit.log")).unwrap();
    assert!(
        audit.contains(" send-back device=") && audit.contains("len=23 result=ok"),
        "{audit}"
    );
    assert!(!audit.contains(secret));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_body_or_caller_adds_no_event() {
    let (d, phone, token) = waiting("mobile-approve-bad").await;
    let before = d.events_of("T-0001").await;
    let long = "x".repeat(4001);
    let bad = [
        json!({ "action": "skip", "stage": "implement" }),
        json!({ "action": "send-back", "stage": "implement" }),
        json!({ "action": "send-back", "stage": "implement", "to": "context", "reason": long }),
        json!({ "action": "send-back", "stage": "implement", "to": "context", "reason": "a\u{7}" }),
    ];
    for body in &bad {
        let answer = phone.post("/tasks/T-0001/stage", &token, body).await;
        assert_eq!(answer.status, 400, "{body}");
    }
    let approve = json!({ "action": "approve", "stage": "implement" });
    assert_eq!(
        phone
            .post("/tasks/T-9999/stage", &token, &approve)
            .await
            .status,
        404
    );
    let lines = stage_lines(&d);
    assert_eq!(lines.len(), bad.len() + 1, "{lines:?}");
    assert!(lines.iter().all(|line| line.contains("result=refused")));
    assert!(lines[1].contains(" send-back "), "{lines:?}");

    // No device: 401 and no line; a wrong Origin: 403.
    let unknown = phone
        .post("/tasks/T-0001/stage", "not-a-token", &approve)
        .await;
    assert_eq!(unknown.status, 401);
    let cookie = format!("__Host-natamux_device={token}");
    let headers = [
        ("cookie", cookie.as_str()),
        ("origin", "https://example.com"),
    ];
    let foreign = phone
        .send(
            Method::POST,
            "/tasks/T-0001/stage",
            &headers,
            Some(&approve),
        )
        .await;
    assert_eq!(foreign.status, 403);
    assert_eq!(stage_lines(&d).len(), bad.len() + 1);
    assert_eq!(d.events_of("T-0001").await, before);
}

#[tokio::test(flavor = "multi_thread")]
async fn send_back_to_a_later_stage_answers_the_stage_error_and_adds_no_event() {
    let (d, phone, token) = waiting("mobile-approve-stage-error").await;
    let before = d.events_of("T-0001").await;
    let body = json!({ "action": "send-back", "stage": "implement", "to": "release" });
    let answer = phone.post("/tasks/T-0001/stage", &token, &body).await;
    // `stage_error` maps the target check (`StageError::Input`) to 400.
    assert_eq!(answer.status, 400, "{}", answer.json());
    assert_eq!(answer.json()["error"], "invalid_request");
    assert_eq!(d.events_of("T-0001").await, before);
    let lines = stage_lines(&d);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains(" send-back device="), "{lines:?}");
    assert!(lines[0].contains("len=0 result=refused"), "{lines:?}");
}
