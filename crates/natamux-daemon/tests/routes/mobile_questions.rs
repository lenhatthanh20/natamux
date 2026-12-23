//! The phone shows the subtasks of a parent and the questions that wait for it, and answers one
//! as the owner.

use hyper::Method;
use serde_json::{Value, json};

use crate::mobile::{Phone, pair, turn_on};
use crate::server::{TOKEN, TestDaemon, bare};

async fn send(d: &TestDaemon, path: &str, body: Value) -> Value {
    let (status, answer) = d.send(Method::POST, path, Some(TOKEN), &body).await;
    assert!(status < 300, "{answer}");
    answer
}

async fn move_to(d: &TestDaemon, id: &str, to: &str) {
    let payload = json!({ "to": to });
    let body = json!({ "source": "human", "type": "state.overridden", "payload": payload });
    send(d, &format!("/tasks/{id}/events"), body).await;
}

/// T-0001 with a workspace, its subtasks T-0002 (asks) and T-0003 (done), and a paired phone.
async fn family(name: &str) -> (TestDaemon, Phone, String) {
    let d = bare(name).await;
    let parent = d.make_task("Parent").await;
    d.give_workspace(&parent);
    for title in ["Asks", "Finished"] {
        send(&d, "/tasks", json!({ "title": title, "parentId": parent })).await;
    }
    move_to(&d, "T-0002", "running").await;
    move_to(&d, "T-0003", "done").await;
    let ask = json!({ "message": "Keep the old columns?", "to": "parent", "terminal": "1" });
    send(&d, "/tasks/T-0002/questions", ask).await;
    let phone = turn_on(&d).await;
    let (cookie, _) = pair(&d, &phone).await;
    (d, phone, cookie)
}

fn answer_lines(d: &TestDaemon) -> Vec<String> {
    let audit = std::fs::read_to_string(d.root.join("data/mobile/audit.log")).unwrap_or_default();
    let lines = audit.lines().filter(|line| line.contains(" answer "));
    lines.map(String::from).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_list_has_the_subtasks_of_a_parent_and_the_open_questions() {
    let (_d, phone, cookie) = family("mobile-questions-list").await;
    let list = phone.get("/tasks", &cookie).await.json();
    // The parent has no agent, so the question went to the owner too.
    // A subtask with no workspace has no row of its own, as in the sidebar.
    assert_eq!(list["tasks"].as_array().unwrap().len(), 1, "{list}");
    let subtasks = &list["tasks"][0]["subtasks"];
    let rows: Vec<(&str, &str)> = subtasks
        .as_array()
        .unwrap()
        .iter()
        .map(|row| (row["id"].as_str().unwrap(), row["state"].as_str().unwrap()))
        .collect();
    assert_eq!(rows, [("T-0002", "needs-input"), ("T-0003", "done")]);
    let question = &list["questions"][0];
    assert_eq!(question["id"], "T-0002/q1");
    assert_eq!(question["task"], "T-0002");
    assert_eq!(question["parent"], "T-0001");
    assert_eq!(question["text"], "Keep the old columns?");
    assert!(question["at"].is_string());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_owner_answers_once_and_a_late_answer_tells_who_was_first() {
    let (d, phone, cookie) = family("mobile-questions-answer").await;
    let path = "/tasks/T-0001/answers";
    let body = |text: &str| json!({ "question": "T-0002/q1", "text": text });
    let first = phone.post(path, &cookie, &body("Drop them.")).await;
    assert_eq!((first.status, first.json()), (200, json!({ "ok": true })));
    let list = phone.get("/tasks", &cookie).await.json();
    assert_eq!(list["questions"], json!([]));
    let (_, log) = d
        .call(Method::GET, "/tasks/T-0002/events", Some(TOKEN))
        .await;
    let events = log["events"].as_array().unwrap();
    let answered = events
        .iter()
        .find(|stored| stored["event"]["type"] == "question.answered")
        .unwrap();
    assert_eq!(answered["event"]["payload"]["by"], "owner", "{answered}");

    let late = phone.post(path, &cookie, &body("Keep them.")).await;
    assert_eq!(late.status, 409);
    let late = late.json();
    assert_eq!(late["error"], "answered");
    assert_eq!(late["by"], "owner");
    assert_eq!(late["answer"], "Drop them.");
    assert!(late["at"].is_string());
    let lines = answer_lines(&d);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("task=T-0001 len=10 result=ok"));
    assert!(lines[1].contains("result=refused"));
    assert!(!lines.join("").contains("them"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_answer_changes_nothing() {
    let (d, phone, cookie) = family("mobile-questions-bad").await;
    let path = "/tasks/T-0001/answers";
    for (body, status) in [
        (json!({ "text": "Drop them." }), 400),
        (json!({ "question": "T-0002/q1", "text": "  " }), 400),
        (json!({ "question": "T-0002/q9", "text": "Drop" }), 404),
        (json!({ "question": "T-0009/q1", "text": "Drop" }), 404),
    ] {
        let answer = phone.post(path, &cookie, &body).await;
        assert_eq!(answer.status, status, "{body}");
    }
    let body = json!({ "question": "T-0002/q1", "text": "Drop" });
    assert_eq!(phone.post(path, "", &body).await.status, 401);
    let list = phone.get("/tasks", &cookie).await.json();
    assert_eq!(list["questions"].as_array().unwrap().len(), 1);
    // The call with no device leaves no line.
    assert_eq!(answer_lines(&d).len(), 4);
}

/// The row of a failed task said nothing about the cause; only a subtask did.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_task_says_why_in_its_row_and_under_its_parent() {
    let (d, phone, cookie) = family("mobile-failed-reason").await;
    let list = phone.get("/tasks", &cookie).await.json();
    assert!(list["tasks"][0].get("reason").is_none(), "{list}");

    move_to(&d, "T-0001", "running").await;
    for (id, reason) in [("T-0001", "sign-in failed"), ("T-0002", "model not found")] {
        let payload = json!({ "reason": reason });
        let failed = json!({ "source": "system", "type": "agent.failed", "payload": payload });
        let answer = send(&d, &format!("/tasks/{id}/events"), failed).await;
        assert_eq!(answer["task"]["state"], "failed", "{answer}");
    }

    let list = phone.get("/tasks", &cookie).await.json();
    let row = &list["tasks"][0];
    assert_eq!(row["reason"], "sign-in failed", "{list}");
    assert_eq!(row["subtasks"][0]["note"], "model not found", "{list}");
}

async fn log(d: &TestDaemon, id: &str, kind: &str, payload: Value) -> Value {
    let body = json!({ "source": "agent", "type": kind, "payload": payload });
    let answer = send(d, &format!("/tasks/{id}/events"), body).await;
    assert_eq!(answer["accepted"], true, "{answer}");
    answer
}

/// Regression: the row told what the stage beside the waiting one had asked, or why that one had
/// failed, although it went on.
#[tokio::test(flavor = "multi_thread")]
async fn a_row_tells_the_reason_of_the_stage_of_a_group_that_still_waits() {
    let d = bare("mobile-group-reason").await;
    d.set_full_pipeline();
    let parent = d.make_task("Parent").await;
    d.give_workspace(&parent);
    let child = json!({ "title": "Child", "parentId": parent });
    send(&d, "/tasks", child).await;
    let phone = turn_on(&d).await;
    let (cookie, _) = pair(&d, &phone).await;
    let resumed = json!({ "stage": "implement" });

    for id in ["T-0001", "T-0002"] {
        let payload = json!({ "to": "running", "stage": "build" });
        let body = json!({ "source": "human", "type": "state.overridden", "payload": payload });
        send(&d, &format!("/tasks/{id}/events"), body).await;
        for (stage, question) in [("test-spec", "A?"), ("implement", "B?")] {
            let payload = json!({ "stage": stage, "message": question });
            log(&d, id, "agent.asked", payload).await;
        }
        let answer = log(&d, id, "agent.resumed", resumed.clone()).await;
        assert_eq!(answer["task"]["state"], "needs-input", "{answer}");
    }
    let list = phone.get("/tasks", &cookie).await.json();
    assert_eq!(list["tasks"][0]["subtasks"][0]["note"], "A?", "{list}");

    for id in ["T-0001", "T-0002"] {
        for (stage, reason) in [("test-spec", "no model"), ("implement", "no network")] {
            let payload = json!({ "stage": stage, "reason": reason });
            log(&d, id, "agent.failed", payload).await;
        }
        let answer = log(&d, id, "agent.resumed", resumed.clone()).await;
        assert_eq!(answer["task"]["state"], "failed", "{answer}");
    }
    let list = phone.get("/tasks", &cookie).await.json();
    let row = &list["tasks"][0];
    assert_eq!(row["reason"], "no model", "{list}");
    assert_eq!(row["subtasks"][0]["note"], "no model", "{list}");
}
