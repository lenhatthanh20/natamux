//! The user's command for a ring: what it reads, when it is off, and how a run ends.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::{Value, json};

use super::*;
use crate::app::notify_rules::{rings, states_by_id};

#[test]
fn an_empty_command_and_strict_mode_run_nothing() {
    assert_eq!(active("", false), None);
    assert_eq!(active("  ", false), None);
    assert_eq!(active(" notify.sh ", false).as_deref(), Some("notify.sh"));
    assert_eq!(active("notify.sh", true), None);
}

fn events(before: TaskState, now: TaskState) -> Vec<Value> {
    let task = |state| Task {
        id: "T-7".into(),
        title: "Secret title".into(),
        stage: "test-spec".into(),
        state,
        ..Task::default()
    };
    rings(&states_by_id(&[task(before)]), &[task(now)], &[])
        .iter()
        .map(|ring| serde_json::from_str(&event_of(ring)).unwrap())
        .collect()
}

#[test]
fn the_event_has_the_id_state_stage_and_reason_and_no_title() {
    assert_eq!(
        events(TaskState::Running, TaskState::Review),
        [json!({
            "task": "T-7",
            "state": "review",
            "stage": "test-spec",
            "reason": "Test spec waits for your approval",
        })]
    );
    assert_eq!(
        events(TaskState::Running, TaskState::Done),
        [json!({ "task": "T-7", "state": "done", "stage": null, "reason": "Done" })]
    );
    let test: Value = serde_json::from_str(&test_event()).unwrap();
    assert_eq!(test["state"], "needs-input");
}

#[test]
fn a_failed_command_gives_its_exit_code() {
    assert_eq!(run("exit 0", "{}", LIMIT), Ok(()));
    let reason = run("exit 3", "{}", LIMIT).unwrap_err();
    assert!(reason.ends_with('3'), "{reason}");
}

#[cfg(unix)]
#[test]
fn the_command_reads_the_event_and_a_failure_says_the_last_line_of_stderr() {
    let read = r#"read -r line; [ "$line" = '{"task":"T-7"}' ]"#;
    assert_eq!(run(read, r#"{"task":"T-7"}"#, LIMIT), Ok(()));
    let reason = run("echo one >&2; echo no network >&2; exit 1", "{}", LIMIT).unwrap_err();
    assert!(reason.ends_with(": no network"), "{reason}");
}

/// The background part would write the file after the limit, unless it ended too.
#[cfg(unix)]
#[test]
fn the_time_limit_ends_the_command_and_what_it_started() {
    let file = std::env::temp_dir().join(format!("natamux-notify-limit-{}", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let command = format!("(sleep 2; echo late > '{}') & wait", file.display());
    let reason = run(&command, "{}", Duration::from_millis(300)).unwrap_err();
    assert_eq!(reason, "stopped after 300ms");
    std::thread::sleep(Duration::from_millis(2500));
    assert!(!file.exists(), "the child of the command still ran");
}
