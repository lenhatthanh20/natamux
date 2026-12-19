//! T-0492: the phone starts a task (acceptance criteria 11-13).

use std::time::Duration;

use hyper::Method;
use serde_json::{Value, json};
use tokio::net::TcpStream;

use crate::git_repo::git_daemon;
use crate::mobile::{Phone, pair, turn_on};
use crate::server::{TOKEN, TestDaemon};

const SECRET_TITLE: &str = "SECRET-PHONE-TITLE";
const SECRET_NOTES: &str = "SECRET-PHONE-NOTES";

/// A git project with nothing to approve, so it is trusted, and a paired phone.
async fn phone_on(name: &str) -> (TestDaemon, Phone, String) {
    let d = git_daemon(name).await;
    let phone = turn_on(&d).await;
    let (token, _) = pair(&d, &phone).await;
    (d, phone, token)
}

fn create_lines(d: &TestDaemon) -> Vec<String> {
    let audit = std::fs::read_to_string(d.root.join("data/mobile/audit.log")).unwrap_or_default();
    audit
        .lines()
        .filter(|line| line.contains(" create "))
        .map(String::from)
        .collect()
}

async fn task_count(d: &TestDaemon) -> usize {
    d.get("/tasks").await.1["tasks"].as_array().unwrap().len()
}

fn body() -> Value {
    let labels = [" Phone "];
    json!({ "title": SECRET_TITLE, "repo": "default", "prompt": SECRET_NOTES, "labels": labels })
}

#[tokio::test(flavor = "multi_thread")]
async fn without_a_device_cookie_the_new_task_routes_are_401() {
    let (d, phone, _) = phone_on("mobile-new-401").await;
    let paths = [
        "/new-task",
        "/repos/default/settings",
        "/repos/default/skills",
        "/git/branches?repo=default",
        "/git/remote-branches?repo=default",
    ];
    let bearer = format!("Bearer {TOKEN}");
    let agent = format!("Bearer {}", d.agent_token("T-0001"));
    for path in paths {
        assert_eq!(
            phone.send(Method::GET, path, &[], None).await.status,
            401,
            "{path}"
        );
        for token in [&bearer, &agent] {
            let headers = [("authorization", token.as_str())];
            let answer = phone.send(Method::GET, path, &headers, None).await;
            assert_eq!(answer.status, 401, "{path}");
        }
    }
    let origin = phone.origin();
    for token in [None, Some(&bearer), Some(&agent)] {
        let mut headers = vec![("origin", origin.as_str())];
        if let Some(token) = token {
            headers.push(("authorization", token.as_str()));
        }
        let answer = phone
            .send(Method::POST, "/workspaces", &headers, Some(&body()))
            .await;
        assert_eq!(answer.status, 401);
    }
    assert_eq!(task_count(&d).await, 0);
    assert!(create_lines(&d).is_empty());
    // No new route on the main port.
    let (status, _) = d.call(Method::GET, "/new-task", Some(TOKEN)).await;
    assert_eq!(status, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_form_data_lists_projects_agents_and_labels_by_use() {
    let (d, phone, token) = phone_on("mobile-new-form").await;
    for labels in [json!(["ui", "bug"]), json!(["bug"])] {
        let task = json!({ "title": "x", "labels": labels });
        let (status, answer) = d.send(Method::POST, "/tasks", Some(TOKEN), &task).await;
        assert!(status < 300, "{answer}");
    }
    let answer = phone.get("/new-task", &token).await;
    assert_eq!(answer.status, 200);
    let form = answer.json();
    let repo = json!({ "id": "default", "name": "default", "trusted": true });
    assert_eq!(form["repos"], json!([repo]));
    assert_eq!(form["defaultAgent"], "claude-code");
    assert_eq!(form["labels"], json!(["bug", "ui"]));
    let claude = form["agents"]
        .as_array()
        .unwrap()
        .iter()
        .find(|agent| agent["id"] == "claude-code")
        .cloned();
    assert_eq!(claude.unwrap()["name"], "Claude Code", "{form}");
    // The desktop reads, answered the same way.
    for path in ["/repos/default/settings", "/repos/default/skills"] {
        assert_eq!(phone.get(path, &token).await.status, 200, "{path}");
    }
    let branches = phone.get("/git/branches?repo=default", &token).await.json();
    assert_eq!(branches["defaultBranch"], "main", "{branches}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_good_body_starts_the_task_and_logs_it_without_its_text() {
    let (d, phone, token) = phone_on("mobile-new-ok").await;
    let answer = phone.post("/workspaces", &token, &body()).await;
    assert_eq!(answer.status, 202, "{}", answer.json());
    let task = answer.json()["task"].clone();
    assert_eq!(task["id"], "T-0001");
    assert_eq!(task["labels"], json!(["phone"]));
    d.settle();
    let list = phone.get("/tasks", &token).await.json();
    assert_eq!(list["tasks"][0]["id"], "T-0001", "{list}");
    let lines = create_lines(&d);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].contains("task=T-0001 len=- result=ok"),
        "{lines:?}"
    );
    let audit = std::fs::read_to_string(d.root.join("data/mobile/audit.log")).unwrap();
    assert!(!audit.contains(SECRET_TITLE) && !audit.contains(SECRET_NOTES));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bad_body_is_400_and_makes_no_task() {
    let (d, phone, token) = phone_on("mobile-new-bad").await;
    for bad in [
        json!({ "title": "" }),
        json!({ "title": "x", "agent": "no-such-agent" }),
        json!({ "title": "x", "mode": "single-agent" }),
        json!([]),
    ] {
        let answer = phone.post("/workspaces", &token, &bad).await;
        assert_eq!(answer.status, 400, "{bad}");
        assert_eq!(answer.json()["error"], "invalid_request");
    }
    let unknown = json!({ "title": "x", "repo": "nope" });
    assert_eq!(
        phone.post("/workspaces", &token, &unknown).await.status,
        404
    );
    assert_eq!(task_count(&d).await, 0);
    let lines = create_lines(&d);
    assert_eq!(lines.len(), 5, "{lines:?}");
    assert!(
        lines
            .iter()
            .all(|line| line.contains("task=- len=- result=refused"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn an_untrusted_project_is_409_and_makes_no_task() {
    let (d, phone, token) = phone_on("mobile-new-untrusted").await;
    // A valid pipeline: a file with errors falls back to the defaults, which run no command.
    let checked = r#"{"stages":[{"id":"context","kind":"context","gate":"manual"},{"id":"test","kind":"agent","gate":"auto","check":"pnpm test"}]}"#;
    std::fs::write(d.repo().join(".natamux.json"), checked).unwrap();
    // The daemon looks at the settings file again after a second.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    let form = phone.get("/new-task", &token).await.json();
    assert_eq!(form["repos"][0]["trusted"], false, "{form}");
    let answer = phone.post("/workspaces", &token, &body()).await;
    assert_eq!(answer.status, 409);
    let refused = answer.json();
    assert_eq!(refused["error"], "untrusted");
    assert_eq!(refused["message"], "Approve this project on the Mac first.");
    assert_eq!(task_count(&d).await, 0);
    let lines = create_lines(&d);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("result=refused"), "{lines:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn strict_mode_stops_the_phone_before_it_can_start_a_task() {
    let (d, phone, _) = phone_on("mobile-new-strict").await;
    let strict = json!({ "strict": true });
    let (status, _) = d.send(Method::PUT, "/security", Some(TOKEN), &strict).await;
    assert_eq!(status, 200);
    assert!(TcpStream::connect(("127.0.0.1", phone.port)).await.is_err());
    assert_eq!(task_count(&d).await, 0);
}
