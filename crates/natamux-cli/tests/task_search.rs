//! `natamux task search`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use natamux_cli::run::{EXIT_FAILED, EXIT_OK, EXIT_USAGE};
use serde_json::{Value, json};
use support::*;

fn hit(id: &str, place: &str, line: u32, text: &str) -> Value {
    let title = format!("Title of {id}");
    json!({ "id": id, "title": title, "place": place, "line": line, "text": text })
}

#[test]
fn prints_each_task_once_with_its_lines() {
    let result = run(&["task", "search", "daemon", "restart"], |_| {
        json_reply(json!({
            "hits": [
                hit("T-0042", "notes", 3, "a daemon restart"),
                hit("T-0042", "spec.md", 14, "Daemon restart loses a line"),
                hit("T-0007", "plan.md", 1, "daemon restart"),
            ],
            "more": false,
        }))
    });
    assert_eq!(result.code, EXIT_OK, "{}", result.stderr);
    assert_eq!(
        result.lines(),
        ["GET http://127.0.0.1:4317/search?text=daemon%20restart"]
    );
    assert_eq!(
        result.stdout,
        "T-0042  Title of T-0042\n  \
           notes:3  a daemon restart\n  \
           spec.md:14  Daemon restart loses a line\n\
         T-0007  Title of T-0007\n  \
           plan.md:1  daemon restart\n"
    );
}

#[test]
fn sends_the_limit_and_says_that_there_may_be_more() {
    let result = run(&["task", "search", "x", "--limit", "1"], |_| {
        json_reply(json!({ "hits": [hit("T-0042", "notes", 1, "x")], "more": true }))
    });
    assert_eq!(result.calls.len(), 1);
    assert!(result.calls[0].url.ends_with("/search?text=x&limit=1"));
    assert!(
        result.stdout.contains("There may be more."),
        "{}",
        result.stdout
    );
}

#[test]
fn says_when_nothing_is_found_and_prints_json() {
    let none = || json!({ "hits": [], "more": false });
    let result = run(&["task", "search", "x"], move |_| json_reply(none()));
    assert_eq!(result.stdout, "No task found.\n");

    let result = run(&["task", "search", "x", "--json"], move |_| {
        json_reply(none())
    });
    let printed: Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(printed, none());
}

#[test]
fn needs_a_text_and_shows_the_refusal_of_the_daemon() {
    let result = run(&["task", "search"], |_| json_reply(json!({})));
    assert_eq!(result.code, EXIT_USAGE);
    assert!(result.calls.is_empty());

    let refusal = json!({ "error": "forbidden", "message": "Only that task." });
    let result = run(&["task", "search", "x"], move |_| {
        json_status(403, refusal.clone())
    });
    assert_eq!(result.code, EXIT_FAILED);
    assert_eq!(result.stderr, "Error: Only that task.\n");
}
