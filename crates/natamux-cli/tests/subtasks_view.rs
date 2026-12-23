//! `task list --parent` and the Parent line and Subtasks block of `task show`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use natamux_cli::run::EXIT_OK;
use serde_json::{Value, json};
use support::*;

fn subtask(id: &str, state: &str, summary: Option<&str>) -> Value {
    json!({
        "id": id, "title": "Part", "state": state, "stage": "implement",
        "parentId": "T-0001", "summary": summary,
    })
}

fn event(seq: u64, kind: &str, payload: Value) -> Value {
    json!({
        "seq": seq,
        "accepted": true,
        "event": {
            "taskId": "T-0003", "source": "system", "type": kind,
            "at": "2026-12-21T01:00:00.000Z", "payload": payload,
        },
    })
}

/// T-0001 with a done and a waiting subtask, and T-0009, a task with none. Any other call fails,
/// also `GET /tasks`, which Strict mode refuses to an agent.
fn daemon(call: &Call) -> Reply {
    let long = format!("One.\n{}", "x".repeat(100));
    let path = call.url.trim_start_matches("http://127.0.0.1:4317");
    match path {
        "/tasks/T-0001/subtasks" => json_reply(json!({ "tasks": [
            subtask("T-0002", "done", Some(&long)),
            subtask("T-0003", "needs-input", None),
        ]})),
        "/tasks/T-0009/subtasks" => json_reply(json!({ "tasks": [] })),
        "/tasks/T-0001" => task_reply(&make_task()),
        "/tasks/T-0003" => json_reply(json!({ "task": subtask("T-0003", "needs-input", None) })),
        "/tasks/T-0009" => task_reply(&make_task_with(|task| task.id = "T-0009".into())),
        "/tasks/T-0003/events" => json_reply(json!({ "events": [
            event(1, "question.asked", json!({ "id": "T-0003/q1", "message": "A?" })),
            event(2, "question.asked", json!({ "id": "T-0003/q2", "message": "B?" })),
            event(3, "question.answered", json!({ "id": "T-0003/q1", "by": "parent" })),
        ]})),
        _ => json_status(404, json!({ "error": "not_found", "message": "Not found" })),
    }
}

fn rows() -> Vec<Vec<String>> {
    let cut = format!("One. {}…", "x".repeat(74));
    [
        ["ID", "STATE", "STAGE", "ASKS", "SUMMARY"],
        ["T-0002", "done", "implement", "-", cut.as_str()],
        ["T-0003", "needs-input", "implement", "T-0003/q2", "-"],
    ]
    .iter()
    .map(|row| row.iter().map(|cell| cell.to_string()).collect())
    .collect()
}

#[test]
fn list_parent_prints_only_the_subtasks_with_their_open_questions() {
    let result = run(&["task", "list", "--parent", "T-0001"], daemon);
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(cells(&result.stdout), rows());

    let result = run(&["task", "list", "--parent", "T-0001", "--json"], daemon);
    let printed: Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(printed[0]["id"], "T-0002");
    assert_eq!(printed[0]["openQuestions"], json!([]));
    assert_eq!(printed[1]["openQuestions"], json!(["T-0003/q2"]));

    let result = run(&["task", "list", "--parent", "T-0009"], daemon);
    assert_eq!(result.stdout, "No subtasks.\n");
}

/// Regression test: a question that the parent had passed on looked like one it had to answer.
#[test]
fn list_parent_marks_a_question_that_is_with_the_user() {
    let events = |call: &Call| {
        if !call.url.ends_with("/tasks/T-0003/events") {
            return daemon(call);
        }
        // With no answer in time, the parent may still give one.
        json_reply(json!({ "events": [
            event(1, "question.asked", json!({ "id": "T-0003/q1", "message": "A?" })),
            event(2, "question.asked", json!({ "id": "T-0003/q2", "message": "B?" })),
            event(3, "question.escalated", json!({ "id": "T-0003/q1", "reason": "parent" })),
            event(4, "question.escalated", json!({ "id": "T-0003/q2", "reason": "timeout" })),
        ]}))
    };
    let result = run(&["task", "list", "--parent", "T-0001"], events);
    let asks = "T-0003/q1 (with the user), T-0003/q2";
    assert_eq!(cells(&result.stdout)[2][3], asks);

    let result = run(&["task", "list", "--parent", "T-0001", "--json"], events);
    let printed: Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(printed[1]["openQuestions"], json!(["T-0003/q2"]));
    assert_eq!(printed[1]["questionsWithUser"], json!(["T-0003/q1"]));
}

#[test]
fn list_parent_keeps_the_state_filter() {
    let argv = ["task", "list", "--parent", "T-0001", "--state", "done"];
    let result = run(&argv, |_| json_reply(json!({ "tasks": [] })));
    let url = "http://127.0.0.1:4317/tasks/T-0001/subtasks?state=done";
    assert_eq!(result.calls[0].url, url);
}

#[test]
fn show_prints_the_subtasks_of_a_parent_and_the_parent_of_a_subtask() {
    let result = run(&["task", "show", "T-0001"], daemon);
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    let (task, block) = result.stdout.split_once("\nSubtasks:\n").unwrap();
    assert!(!task.contains("Parent:"), "{task}");
    assert_eq!(cells(block), rows());

    let result = run(&["task", "show", "T-0003"], daemon);
    assert!(
        result.stdout.contains("\nParent:     T-0001\n"),
        "{}",
        result.stdout
    );
    assert_eq!(result.calls.len(), 1);

    let result = run(&["task", "show", "T-0009"], daemon);
    assert!(!result.stdout.contains("Subtasks:"), "{}", result.stdout);
    assert_eq!(result.stderr, "");
}

#[test]
fn show_still_prints_the_task_when_the_subtasks_cannot_be_read() {
    let result = run(&["task", "show", "T-0001"], |call| {
        if call.url.ends_with("/subtasks") {
            json_status(500, json!({ "error": "internal", "message": "No" }))
        } else {
            task_reply(&make_task())
        }
    });
    assert_eq!(result.code, EXIT_OK);
    assert!(result.stdout.contains("T-0001"), "{}", result.stdout);
    assert!(
        result.stderr.contains("The subtasks were not read"),
        "{}",
        result.stderr
    );
}
