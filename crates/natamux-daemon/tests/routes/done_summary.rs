//! `natamux done --summary`: the `summary` of a stage report, its event, and the phone page
//! (docs/design-delegation.md, section 7).

use hyper::Method;
use serde_json::{Value, json};

use crate::mobile::{pair, turn_on};
use crate::server::{TOKEN, TestDaemon, bare};

/// T-0001, ready, with its agent started.
async fn running(name: &str) -> TestDaemon {
    let d = bare(name).await;
    d.set_simple_pipeline();
    d.make_task("Example").await;
    for kind in ["task.readied", "agent.started"] {
        let body = json!({ "source": "human", "type": kind });
        d.send(Method::POST, "/tasks/T-0001/events", Some(TOKEN), &body)
            .await;
    }
    d
}

async fn report(d: &TestDaemon, summary: Value) -> (u16, Value) {
    let token = d.agent_token("T-0001");
    let body = json!({ "action": "report", "summary": summary });
    d.send(Method::POST, "/tasks/T-0001/stage", Some(&token), &body)
        .await
}

async fn events(d: &TestDaemon) -> Vec<Value> {
    let (_, body) = d
        .call(Method::GET, "/tasks/T-0001/events", Some(TOKEN))
        .await;
    body["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["event"].clone())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn records_the_summary_before_the_report_as_the_agent() {
    let d = running("summary-report").await;
    let (status, body) = report(&d, json!("Did it. Found more. Docs left.")).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["task"]["summary"], "Did it. Found more. Docs left.");
    let events = events(&d).await;
    let kinds: Vec<&str> = events.iter().map(|e| e["type"].as_str().unwrap()).collect();
    let summarized = kinds.iter().position(|k| *k == "task.summarized").unwrap();
    let reported = kinds.iter().position(|k| *k == "stage.reported").unwrap();
    assert!(summarized < reported, "{kinds:?}");
    let event = &events[summarized];
    assert_eq!(event["source"], "agent");
    assert_eq!(
        event["payload"],
        json!({ "summary": "Did it. Found more. Docs left.", "stage": "context", "cut": false })
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn cuts_a_long_summary_and_refuses_one_that_is_not_text() {
    let d = running("summary-cut").await;
    assert_eq!(report(&d, json!(42)).await.0, 400);
    assert_eq!(report(&d, Value::Null).await.0, 400);
    let (status, body) = report(&d, json!("y".repeat(10_000))).await;
    assert_eq!(status, 200, "{body}");
    let kept = body["task"]["summary"].as_str().unwrap();
    assert_eq!(kept, format!("{}…", "y".repeat(599)));
    let events = events(&d).await;
    let event = events
        .iter()
        .find(|e| e["type"] == "task.summarized")
        .unwrap();
    assert_eq!(event["payload"]["cut"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_client_may_not_send_the_summary_event() {
    let d = running("summary-event").await;
    let body = json!({
        "source": "human",
        "type": "task.summarized",
        "payload": { "summary": "x", "stage": "implement", "cut": false },
    });
    let (status, _) = d
        .send(Method::POST, "/tasks/T-0001/events", Some(TOKEN), &body)
        .await;
    assert_eq!(status, 400);
    assert!(
        events(&d)
            .await
            .iter()
            .all(|e| e["type"] != "task.summarized")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_phone_task_page_has_the_summary_and_the_list_does_not() {
    let d = running("summary-phone").await;
    d.give_workspace("T-0001");
    let phone = turn_on(&d).await;
    let (cookie, _) = pair(&d, &phone).await;
    let one = phone.get("/tasks/T-0001", &cookie).await.json();
    assert!(one.get("summary").is_none(), "{one}");

    assert_eq!(report(&d, json!("Done and dusted.")).await.0, 200);
    let one = phone.get("/tasks/T-0001", &cookie).await.json();
    assert_eq!(one["summary"], "Done and dusted.", "{one}");
    let list = phone.get("/tasks", &cookie).await.json();
    let row = &list["tasks"][0];
    assert_eq!(row["id"], "T-0001", "{list}");
    assert!(row.get("summary").is_none(), "{row}");
}

#[tokio::test(flavor = "multi_thread")]
async fn another_action_takes_a_summary_and_ignores_it() {
    let d = running("summary-other").await;
    let body = json!({ "action": "fail", "reason": "Stuck", "summary": "Ignored." });
    let (status, body) = d
        .send(Method::POST, "/tasks/T-0001/stage", Some(TOKEN), &body)
        .await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(body["task"]["state"], "failed", "{body}");
    assert!(body["task"].get("summary").is_none(), "{body}");
    assert!(
        events(&d)
            .await
            .iter()
            .all(|e| e["type"] != "task.summarized")
    );
}
