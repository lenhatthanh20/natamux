//! `natamux task tell`, `natamux task cancel` and `natamux task back` (design-delegation 6.7).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use natamux_cli::run::{EXIT_FAILED, EXIT_OK, EXIT_USAGE, Env};
use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::{Value, json};
use support::*;

const URL: &str = "http://127.0.0.1:4317";

/// The terminal of the parent T-0500.
fn parent_env() -> Env {
    Env::from([("NATAMUX_TOKEN", "secret"), ("NATAMUX_TASK_ID", "T-0500")])
}

fn subtask(id: &str, state: TaskState) -> Task {
    make_task_with(|task| {
        task.id = id.into();
        task.state = state;
        task.parent_id = Some("T-0500".into());
    })
}

/// Two open subtasks and one that is done.
fn daemon(call: &Call) -> Reply {
    if call.method == "GET" {
        return json_reply(json!({ "tasks": [
            subtask("T-0512", TaskState::Running),
            subtask("T-0513", TaskState::Done),
            subtask("T-0514", TaskState::Idle),
        ] }));
    }
    json_status(201, json!({ "queued": true }))
}

#[test]
fn tells_one_subtask_and_says_when_it_is_typed() {
    let argv = ["task", "tell", "T-0512", "Use", "userId."];
    let result = run_with(&argv, parent_env(), b"", daemon);
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(result.lines(), [format!("POST {URL}/tasks/T-0512/tell")]);
    let body = result.calls[0].json().unwrap();
    assert_eq!(body, json!({ "text": "Use userId." }));
    assert_eq!(
        result.stdout,
        "Queued for T-0512. Typed at the next idle of its agent.\n"
    );
}

#[test]
fn tells_every_open_subtask_of_the_terminal_or_of_the_named_parent() {
    let argv = ["task", "tell", "--all", "Rebase now", "--json"];
    let result = run_with(&argv, parent_env(), b"", daemon);
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    let printed: Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(printed["queued"], json!(["T-0512", "T-0514"]));
    assert!(result.calls[0].url.contains("T-0500"));
    assert_eq!(result.calls.len(), 3);

    let argv = ["task", "tell", "--all", "--parent", "T-0600", "Rebase now"];
    let result = run_with(&argv, parent_env(), b"", daemon);
    assert!(result.calls[0].url.contains("T-0600"));

    let argv = ["task", "tell", "--all", "Rebase now"];
    let result = run_with(&argv, parent_env(), b"", |_: &Call| {
        json_reply(json!({ "tasks": [] }))
    });
    assert_eq!(result.code, EXIT_FAILED);
    assert!(result.stderr.contains("no open subtask"));
}

#[test]
fn says_who_has_the_message_when_a_later_one_is_refused() {
    let handler = |call: &Call| {
        if call.url.contains("T-0514") {
            json_status(409, json!({ "message": "T-0514 is already done" }))
        } else {
            daemon(call)
        }
    };
    let argv = ["task", "tell", "--all", "Rebase now"];
    let result = run_with(&argv, parent_env(), b"", handler);
    assert_eq!(result.code, EXIT_FAILED);
    let stderr = result.stderr;
    assert!(stderr.contains("T-0514 is already done"), "{stderr}");
    assert!(stderr.contains("Already queued for T-0512."), "{stderr}");
}

#[test]
fn cancels_a_subtask() {
    let cancelled = subtask("T-0512", TaskState::Cancelled);
    let handler = move |_: &Call| task_reply(&cancelled);
    let result = run_with(&["task", "cancel", "T-0512"], parent_env(), b"", handler);
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    let line = format!("POST {URL}/tasks/T-0512/cancel");
    assert_eq!(result.lines(), [line]);
    assert_eq!(result.stdout, "Cancelled T-0512.\n");
}

#[test]
fn prints_who_waits_for_the_cancelled_subtask() {
    let cancelled = subtask("T-0512", TaskState::Cancelled);
    let advice = "T-0514 waits for T-0512 and will not start.";
    let handler = move |_: &Call| json_reply(json!({ "task": cancelled, "next": advice }));
    let argv = ["task", "cancel", "T-0512"];
    let result = run_with(&argv, parent_env(), b"", handler.clone());
    assert_eq!(result.stdout, format!("Cancelled T-0512.\n{advice}\n"));
    let argv = ["task", "cancel", "T-0512", "--json"];
    let result = run_with(&argv, parent_env(), b"", handler);
    let printed: Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(printed["id"], "T-0512");
    assert_eq!(printed["next"], advice);
}

#[test]
fn sends_a_done_subtask_back_to_a_stage() {
    let open = subtask("T-0513", TaskState::Running);
    let handler = move |_: &Call| task_reply(&open);
    let argv = ["task", "back", "T-0513", "Fix it", "--to", "implement"];
    let result = run_with(&argv, parent_env(), b"", handler);
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(result.lines(), [format!("POST {URL}/tasks/T-0513/back")]);
    let body = result.calls[0].json().unwrap();
    assert_eq!(body, json!({ "to": "implement", "text": "Fix it" }));
    assert_eq!(
        result.stdout,
        "Sent T-0513 back to implement. A notice comes when it is done again.\n"
    );
}

#[test]
fn refuses_a_missing_id_or_message() {
    for argv in [
        vec!["task", "tell"],
        vec!["task", "tell", "T-0512"],
        vec!["task", "tell", "--all"],
        vec!["task", "tell", "Use userId."],
        vec!["task", "cancel"],
        vec!["task", "cancel", "T-0512", "T-0513"],
        vec!["task", "back", "T-0512", "Add tests"],
        vec!["task", "back", "T-0512", "--to", "implement"],
        vec!["task", "back", "Add tests", "--to", "implement"],
    ] {
        let result = run_with(&argv, parent_env(), b"", daemon);
        assert_eq!(result.code, EXIT_USAGE, "{argv:?}");
        assert!(result.calls.is_empty(), "{argv:?}");
    }
}
