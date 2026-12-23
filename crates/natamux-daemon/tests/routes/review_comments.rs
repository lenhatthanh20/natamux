//! The review comment routes: add, list with pins, patch, delete, send and send back.

use std::path::PathBuf;

use hyper::Method;
use natamux_core::git::review_file::send_prompt;
use natamux_git::test_support::run_git;
use serde_json::{Value, json};

use crate::git_repo::git_daemon;
use crate::server::{TOKEN, TestDaemon, eventually};
use crate::socket::Socket;

const BASE: &str = "/tasks/T-0001/review-comments";
const CODE: &str = "a\nb\nc\nd\ne\n";

// T-0001 with a real worktree that has `app.ts` committed.
async fn ready(name: &str) -> (TestDaemon, PathBuf) {
    let d = git_daemon(name).await;
    let workspace = d.task_with_workspace().await;
    d.settle();
    std::fs::write(workspace.join("app.ts"), CODE).unwrap();
    run_git(&workspace, &["add", "app.ts"]);
    run_git(&workspace, &["commit", "-m", "add app"]);
    (d, workspace)
}

fn input(side: &str, start: u32, end: u32, body: &str) -> Value {
    json!({ "path": "app.ts", "side": side, "start": start, "end": end, "body": body })
}

async fn add(d: &TestDaemon, side: &str, start: u32, end: u32) -> (u16, Value) {
    d.post(BASE, &input(side, start, end, "Rename it")).await
}

async fn patch(d: &TestDaemon, id: &str, body: &Value) -> (u16, Value) {
    let path = format!("{BASE}/{id}");
    d.send(Method::PATCH, &path, Some(TOKEN), body).await
}

async fn comments(d: &TestDaemon) -> Vec<Value> {
    let (status, list) = d.get(BASE).await;
    assert_eq!(status, 200, "{list}");
    list["comments"].as_array().unwrap().clone()
}

// A running agent in Terminal 1: its terminal stays open while the socket does.
async fn with_agent(d: &TestDaemon) -> Socket {
    let mut socket = d.open("cols=80&rows=24").await;
    socket.until(|socket| socket.replayed()).await;
    d.ptys()[0].set_program("node");
    socket
}

#[tokio::test(flavor = "multi_thread")]
async fn adds_a_draft_with_the_quote_the_daemon_read_and_tells_dashboards() {
    let (d, workspace) = ready("rc-add").await;
    std::fs::write(workspace.join("app.ts"), "a\nb\nc\nd\nNEW\n").unwrap();
    let mut dashboard = d.dashboard(TOKEN).await;
    let bus = std::sync::Arc::clone(&d.daemon.state.bus);
    eventually(|| bus.size() == 1).await;

    let (status, added) = add(&d, "new", 2, 3).await;

    assert_eq!(status, 201, "{added}");
    let comment = &added["comment"];
    assert_eq!(comment["id"], "c1");
    assert_eq!(comment["state"], "draft");
    assert_eq!(comment["quote"], "b\nc");
    assert_eq!(comment["body"], "Rename it");
    // The old side is the last commit, whatever the file is now.
    let (status, old) = add(&d, "old", 5, 5).await;
    assert_eq!(status, 201, "{old}");
    assert_eq!(old["comment"]["quote"], "e");
    let (status, whole) = add(&d, "new", 0, 0).await;
    assert_eq!(status, 201, "{whole}");
    assert_eq!(whole["comment"]["quote"], "");
    let listed = comments(&d).await;
    let ids: Vec<&str> = listed.iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["c3", "c1", "c2"]);
    assert!(listed.iter().all(|c| c["outdated"].is_null()));
    let told = json!({ "kind": "review-comments.changed", "taskId": "T-0001" });
    dashboard
        .until(|socket| socket.controls().contains(&told))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_lines_that_are_not_in_the_file_and_bad_input() {
    let (d, _) = ready("rc-bad").await;

    for (start, end) in [(3, 2), (1, 9), (0, 2), (2, 0)] {
        let (status, body) = add(&d, "new", start, end).await;
        assert_eq!(status, 400, "{start}-{end}: {body}");
    }
    let mut missing = input("new", 1, 1, "x");
    missing["path"] = json!("nothing.ts");
    assert_eq!(d.post(BASE, &missing).await.0, 400);
    let long = "x".repeat(5001);
    for body in [json!(long), json!("  "), json!(7)] {
        let mut bad = input("new", 1, 1, "x");
        bad["body"] = body;
        let (status, answer) = d.post(BASE, &bad).await;
        assert_eq!((status, &answer["error"]), (400, &json!("invalid_request")));
    }
    let mut side = input("new", 1, 1, "x");
    side["side"] = json!("both");
    assert_eq!(d.post(BASE, &side).await.0, 400);
    assert_eq!(d.get("/tasks/T-0099/review-comments").await.0, 404);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_agent_token_gets_403_on_every_route() {
    let (d, _) = ready("rc-agent").await;
    assert_eq!(add(&d, "new", 1, 1).await.0, 201);
    let body = input("new", 1, 1, "x");
    let one = format!("{BASE}/c1");
    let send = format!("{BASE}/send");
    let back = format!("{BASE}/send-back");

    for (method, path) in [
        (Method::GET, BASE),
        (Method::POST, BASE),
        (Method::PATCH, one.as_str()),
        (Method::DELETE, one.as_str()),
        (Method::POST, send.as_str()),
        (Method::POST, back.as_str()),
    ] {
        let agent = d.agent_token("T-0001");
        let (status, answer) = d.send(method, path, Some(&agent), &body).await;
        assert_eq!(
            (status, &answer["error"]),
            (403, &json!("forbidden")),
            "{path}"
        );
    }
    assert_eq!(comments(&d).await.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_the_text_of_a_draft_and_the_state_of_a_sent_comment_only() {
    let (d, _) = ready("rc-patch").await;
    let _agent = with_agent(&d).await;
    assert_eq!(add(&d, "new", 2, 2).await.0, 201);

    let (status, edited) = patch(&d, "c1", &json!({ "body": "  Better  " })).await;
    assert_eq!(
        (status, &edited["comment"]["body"]),
        (200, &json!("Better"))
    );
    assert_eq!(
        patch(&d, "c1", &json!({ "state": "resolved" })).await.0,
        409
    );
    assert_eq!(patch(&d, "c1", &json!({})).await.0, 400);
    assert_eq!(patch(&d, "c9", &json!({ "body": "x" })).await.0, 404);
    assert_eq!(d.post_empty(&format!("{BASE}/send")).await.0, 200);

    assert_eq!(patch(&d, "c1", &json!({ "body": "Late" })).await.0, 409);
    let (status, done) = patch(&d, "c1", &json!({ "state": "resolved" })).await;
    assert_eq!(
        (status, &done["comment"]["state"]),
        (200, &json!("resolved"))
    );
    assert!(done["comment"]["resolvedAt"].is_string());
    assert_eq!(
        patch(&d, "c1", &json!({ "state": "resolved" })).await.0,
        409
    );
    let (status, back) = patch(&d, "c1", &json!({ "state": "sent" })).await;
    assert_eq!((status, &back["comment"]["state"]), (200, &json!("sent")));
    assert!(back["comment"]["resolvedAt"].is_null());
}

#[tokio::test(flavor = "multi_thread")]
async fn deletes_a_comment_and_never_reuses_its_id() {
    let (d, _) = ready("rc-delete").await;
    assert_eq!(add(&d, "new", 1, 1).await.0, 201);

    assert_eq!(d.delete(&format!("{BASE}/c1")).await.0, 204);
    assert_eq!(d.delete(&format!("{BASE}/c1")).await.0, 404);
    assert!(comments(&d).await.is_empty());

    let (_, next) = add(&d, "new", 1, 1).await;
    assert_eq!(next["comment"]["id"], "c2");
}

#[tokio::test(flavor = "multi_thread")]
async fn follows_the_code_when_lines_come_in_above_it_and_marks_a_rewrite_outdated() {
    let (d, workspace) = ready("rc-pin").await;
    assert_eq!(add(&d, "new", 2, 3).await.0, 201);
    let mut dashboard = d.dashboard(TOKEN).await;
    let bus = std::sync::Arc::clone(&d.daemon.state.bus);
    eventually(|| bus.size() == 1).await;

    std::fs::write(
        workspace.join("app.ts"),
        format!("{}{CODE}", "x\n".repeat(10)),
    )
    .unwrap();
    let moved = comments(&d).await;

    assert_eq!(
        (&moved[0]["start"], &moved[0]["end"]),
        (&json!(12), &json!(13))
    );
    assert!(moved[0]["outdated"].is_null());
    // A pin that moved is told to dashboards, and kept in the file.
    let told = json!({ "kind": "review-comments.changed", "taskId": "T-0001" });
    dashboard
        .until(|socket| socket.controls().contains(&told))
        .await;
    std::fs::write(workspace.join("app.ts"), "a\nB\nC\nd\ne\n").unwrap();
    let rewritten = comments(&d).await;
    assert_eq!(rewritten.len(), 1);
    assert_eq!(rewritten[0]["outdated"], true);
    assert_eq!(
        (&rewritten[0]["start"], &rewritten[0]["quote"]),
        (&json!(12), &json!("b\nc"))
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn refuses_a_send_with_no_draft_or_no_agent_and_keeps_the_drafts() {
    let (d, _) = ready("rc-send-409").await;
    let send = format!("{BASE}/send");
    assert_eq!(d.post_empty(&send).await.0, 409);
    assert_eq!(add(&d, "new", 1, 1).await.0, 201);

    // Only a shell runs: nothing may be pasted into it.
    let (status, answer) = d.post_empty(&send).await;

    assert_eq!(status, 409, "{answer}");
    assert_eq!(comments(&d).await[0]["state"], "draft");
}

#[tokio::test(flavor = "multi_thread")]
async fn keeps_the_drafts_while_the_agent_shows_a_permission_menu() {
    let (d, _) = ready("rc-dialog").await;
    let _agent = with_agent(&d).await;
    assert_eq!(add(&d, "new", 2, 2).await.0, 201);
    let headers = [("x-natamux-task", "T-0001"), ("x-natamux-terminal", "1")];
    for name in ["UserPromptSubmit", "PermissionRequest"] {
        let body = json!({ "hook_event_name": name });
        d.hook("claude-code", "", &headers, Some(TOKEN), &body)
            .await;
    }

    let (status, answer) = d.post_empty(&format!("{BASE}/send")).await;

    assert_eq!(status, 409, "{answer}");
    let why = answer["message"].as_str().unwrap();
    assert!(why.contains("waits on a dialog"), "{why}");
    assert!(d.ptys()[0].written().is_empty());
    assert_eq!(comments(&d).await[0]["state"], "draft");
}

#[tokio::test(flavor = "multi_thread")]
async fn sends_every_draft_in_one_prompt_and_records_one_event() {
    let (d, workspace) = ready("rc-send").await;
    assert_eq!(add(&d, "new", 1, 2).await.0, 201);
    assert_eq!(add(&d, "new", 4, 4).await.0, 201);
    let _agent = with_agent(&d).await;

    let (status, sent) = d.post_empty(&format!("{BASE}/send")).await;

    assert_eq!(status, 200, "{sent}");
    assert_eq!(sent["task"]["id"], "T-0001");
    let states: Vec<&Value> = sent["comments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| &c["state"])
        .collect();
    assert_eq!(states, [&json!("sent"), &json!("sent")]);
    assert!(sent["comments"][0]["sentAt"].is_string());
    let file = std::fs::read_to_string(workspace.join(".natamux-task/review-comments.md")).unwrap();
    assert!(file.contains("## New") && file.contains("### c1") && file.contains("### c2"));
    let pty = d.ptys()[0].clone();
    let prompt = format!("\x1b[200~{}\x1b[201~", send_prompt(2));
    eventually(|| pty.written() == [prompt.as_str(), "\r"]).await;
    let (_, events) = d.get("/tasks/T-0001/events").await;
    let commented: Vec<&Value> = events["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["event"])
        .filter(|e| e["type"] == "review.commented")
        .collect();
    assert_eq!(commented.len(), 1);
    assert_eq!(commented[0]["payload"]["comments"], json!(["c1", "c2"]));
    assert_eq!(comments(&d).await[1]["state"], "sent");
}

const SPEC: &str = "# Spec\n\nGoal: totals\nScope: checkout\n";

// T-0001 waits for approval at Implement, with a stage file that git ignores.
async fn at_the_gate(name: &str) -> (TestDaemon, PathBuf) {
    let d = git_daemon(name).await;
    d.set_simple_pipeline();
    let workspace = d.task_with_workspace().await;
    d.settle();
    let payload = json!({ "to": "review", "stage": "implement" });
    let body = json!({ "source": "human", "type": "state.overridden", "payload": payload });
    let (status, answer) = d.post("/tasks/T-0001/events", &body).await;
    assert!(status < 300, "{answer}");
    let (status, answer) = d
        .send(
            Method::PUT,
            "/tasks/T-0001/files/spec.md",
            Some(TOKEN),
            &json!({ "text": SPEC }),
        )
        .await;
    assert_eq!(status, 200, "{answer}");
    (d, workspace)
}

async fn comment_on_the_spec(d: &TestDaemon) {
    let mut spec = input("new", 3, 4, "Name the currency");
    spec["path"] = json!(".natamux-task/spec.md");
    let (status, added) = d.post(BASE, &spec).await;
    assert_eq!(status, 201, "{added}");
    assert_eq!(added["comment"]["quote"], "Goal: totals\nScope: checkout");
}

async fn send_backs(d: &TestDaemon) -> Vec<Value> {
    let (_, events) = d.get("/tasks/T-0001/events").await;
    let events = events["events"].as_array().unwrap();
    events
        .iter()
        .map(|entry| entry["event"].clone())
        .filter(|event| event["type"] == "stage.reopened")
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_back_takes_the_comments_on_a_stage_file_as_its_reason() {
    let (d, workspace) = at_the_gate("rc-back").await;
    comment_on_the_spec(&d).await;

    let body = json!({ "to": "implement", "reason": " Two gaps. " });
    let (status, sent) = d.post(&format!("{BASE}/send-back"), &body).await;

    assert_eq!(status, 200, "{sent}");
    assert_eq!(sent["task"]["stage"], "implement");
    assert_eq!(sent["comments"][0]["state"], "sent");
    let file = std::fs::read_to_string(workspace.join(".natamux-task/review-comments.md")).unwrap();
    assert!(file.contains("## New"), "{file}");
    assert!(
        file.contains("### c1: .natamux-task/spec.md, lines 3-4"),
        "{file}"
    );
    let backs = send_backs(&d).await;
    assert_eq!(backs.len(), 1, "{backs:?}");
    assert_eq!(backs[0]["source"], "human");
    assert_eq!(backs[0]["payload"]["to"], "implement");
    let reason = format!("Two gaps.\n\n{}", send_prompt(1));
    assert_eq!(backs[0]["payload"]["reason"], json!(reason));
    // The stage gets it with its prompt: nothing goes into Terminal 1 by itself.
    assert!(d.ptys().is_empty());
    assert_eq!(comments(&d).await[0]["state"], "sent");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_send_back_takes_comments_on_committed_code_and_on_a_stage_file() {
    let (d, workspace) = at_the_gate("rc-back-both").await;
    std::fs::write(workspace.join("app.ts"), CODE).unwrap();
    run_git(&workspace, &["add", "app.ts"]);
    run_git(&workspace, &["commit", "-m", "add app"]);
    comment_on_the_spec(&d).await;
    // Only the whole branch shows this file: nothing of it is uncommitted.
    let (status, added) = add(&d, "new", 2, 3).await;
    assert_eq!(status, 201, "{added}");

    let back = format!("{BASE}/send-back");
    let (status, sent) = d.post(&back, &json!({ "to": "implement" })).await;

    assert_eq!(status, 200, "{sent}");
    let states: Vec<&Value> = sent["comments"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| &c["state"])
        .collect();
    assert_eq!(states, [&json!("sent"), &json!("sent")]);
    let file = std::fs::read_to_string(workspace.join(".natamux-task/review-comments.md")).unwrap();
    assert!(
        file.contains("### c1: .natamux-task/spec.md, lines 3-4"),
        "{file}"
    );
    assert!(file.contains("### c2: app.ts, lines 2-3"), "{file}");
    let backs = send_backs(&d).await;
    assert_eq!(backs[0]["payload"]["reason"], json!(send_prompt(2)));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_send_back_keeps_the_drafts() {
    let (d, _) = at_the_gate("rc-back-refused").await;
    let back = format!("{BASE}/send-back");
    // No draft: the task stays where it is.
    let (status, answer) = d.post(&back, &json!({ "to": "implement" })).await;
    assert_eq!(status, 409, "{answer}");
    comment_on_the_spec(&d).await;

    // A later stage, a stage that reads no reason, no stage, and an empty reason.
    for body in [
        json!({ "to": "context" }),
        json!({ "to": "release" }),
        json!({}),
        json!({ "to": "implement", "reason": "  " }),
    ] {
        let (status, answer) = d.post(&back, &body).await;
        assert_eq!(status, 400, "{body}: {answer}");
    }

    assert!(send_backs(&d).await.is_empty());
    assert_eq!(comments(&d).await[0]["state"], "draft");
}

async fn claude_hook(d: &TestDaemon, name: &str) {
    let headers = [("x-natamux-task", "T-0001"), ("x-natamux-terminal", "1")];
    let body = json!({ "hook_event_name": name });
    d.hook("claude-code", "", &headers, Some(TOKEN), &body)
        .await;
}

/// Regression test: the prompt of the send back and its Enter went into the menu, and the drafts
/// were marked sent.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_back_keeps_the_drafts_while_the_agent_shows_a_permission_menu() {
    let (d, _) = at_the_gate("rc-back-dialog").await;
    comment_on_the_spec(&d).await;
    let _agent = with_agent(&d).await;
    claude_hook(&d, "PermissionRequest").await;

    let back = format!("{BASE}/send-back");
    let (status, answer) = d.post(&back, &json!({ "to": "implement" })).await;

    assert_eq!(status, 409, "{answer}");
    let why = answer["message"].as_str().unwrap();
    assert!(why.contains("waits on a dialog"), "{why}");
    assert!(d.ptys()[0].written().is_empty());
    assert!(send_backs(&d).await.is_empty());
    assert_eq!(comments(&d).await[0]["state"], "draft");
}

/// Regression test: each of these joined the line that the owner had not sent, and sent both.
#[tokio::test(flavor = "multi_thread")]
async fn a_click_that_would_type_behind_unsent_text_says_why_it_did_nothing() {
    let (d, _) = at_the_gate("rc-unsent").await;
    comment_on_the_spec(&d).await;
    let _agent = with_agent(&d).await;
    claude_hook(&d, "UserPromptSubmit").await;
    claude_hook(&d, "Stop").await;
    let (_, task) = d.get("/tasks/T-0001").await;
    assert_eq!(task["task"]["state"], "idle", "{task}");
    let terminals = &d.daemon.state.terminals;
    terminals.input("T-0001", "1", None, "half a sen");

    let resume = json!({
        "source": "human", "type": "agent.resumed", "payload": { "stage": "implement" },
    });
    for (path, body) in [
        ("/tasks/T-0001/events".to_string(), resume),
        (format!("{BASE}/send"), json!({})),
        (format!("{BASE}/send-back"), json!({ "to": "implement" })),
        (
            "/tasks/T-0001/agent/message".to_string(),
            json!({ "text": "Rename it" }),
        ),
    ] {
        let (status, answer) = d.post(&path, &body).await;
        assert_eq!(status, 409, "{path}: {answer}");
        let why = answer["message"].as_str().unwrap();
        assert!(why.contains("unsent text"), "{path}: {why}");
    }

    assert_eq!(d.ptys()[0].written(), ["half a sen"]);
    let (_, task) = d.get("/tasks/T-0001").await;
    assert_eq!(task["task"]["state"], "idle", "{task}");
    assert_eq!(comments(&d).await[0]["state"], "draft");
}
