//! `natamux done --summary`: parsing, the request body, the cut notice and `task show`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod support;

use natamux_cli::command::{Command, parse_command};
use natamux_cli::format::format_task;
use serde_json::{Value, json};
use support::*;

fn parsed(argv: &[&str]) -> Command {
    let argv: Vec<String> = argv.iter().map(|arg| arg.to_string()).collect();
    parse_command(&argv).unwrap()
}

fn reply(_: &Call) -> Reply {
    task_reply(&make_task_with(|task| task.id = "T-8".into()))
}

fn body(outcome: &Outcome) -> Value {
    outcome.calls[0].json().unwrap()
}

#[test]
fn parses_the_summary_of_done() {
    let Command::AgentDone { summary, .. } = parsed(&["done", "--summary", "Did it."]) else {
        panic!("not agent.done");
    };
    assert_eq!(summary.as_deref(), Some("Did it."));
    let Command::AgentDone { summary, .. } = parsed(&["done"]) else {
        panic!("not agent.done");
    };
    assert_eq!(summary, None);
}

#[test]
fn sends_the_summary_with_the_report() {
    let result = run(&["done", "--task", "T-8", "--summary", "Did it."], reply);
    assert_eq!(
        body(&result),
        json!({"action": "report", "summary": "Did it."})
    );
}

#[test]
fn sends_no_summary_key_without_the_option() {
    let result = run(&["done", "--task", "T-8"], reply);
    assert_eq!(body(&result), json!({"action": "report"}));
}

#[test]
fn says_the_summary_is_cut_only_past_600_characters() {
    let long = format!("  {}  ", "é".repeat(601));
    let result = run(
        &["done", "--task", "T-8", "--summary", long.as_str()],
        reply,
    );
    assert!(
        result
            .stdout
            .starts_with("Summary cut to 600 characters.\nReported done;"),
        "{:?}",
        result.stdout
    );
    // The text goes as typed: the daemon cuts it.
    assert_eq!(body(&result)["summary"], json!(long));

    let exact = format!("  {}  ", "é".repeat(600));
    let result = run(
        &["done", "--task", "T-8", "--summary", exact.as_str()],
        reply,
    );
    assert!(
        !result.stdout.contains("Summary cut"),
        "{:?}",
        result.stdout
    );
    assert!(!result.stderr.contains("Summary cut"));
}

#[test]
fn puts_the_cut_notice_on_stderr_with_json() {
    let long = "x".repeat(700);
    let result = run(
        &[
            "done",
            "--task",
            "T-8",
            "--summary",
            long.as_str(),
            "--json",
        ],
        reply,
    );
    assert_eq!(result.stderr, "Summary cut to 600 characters.\n");
    let printed: Value = serde_json::from_str(&result.stdout).unwrap();
    assert_eq!(printed["id"], "T-8");
}

#[test]
fn task_show_has_a_summary_line_only_when_set() {
    let without = format_task(&make_task());
    assert!(!without.contains("Summary:"), "{without}");
    let with = format_task(&make_task_with(|task| {
        task.summary = Some("Added the flag. Docs left.".into());
    }));
    assert!(
        with.contains("Depends on: -\nSummary:    Added the flag. Docs left.\nCreated:"),
        "{with}"
    );
}
