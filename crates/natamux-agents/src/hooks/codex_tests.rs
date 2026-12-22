use super::*;
use crate::test_support::TempDir;

fn event(payload: Value) -> String {
    let line = json!({ "type": "event_msg", "payload": payload });
    format!("{line}\n")
}

/// The end of a turn as Codex 0.177.4 wrote it at a real limit, with made-up ids and text.
fn failed(info: Value) -> String {
    event(json!({
        "type": "task_complete",
        "root_turn_id": "turn-1",
        "turn_id": "turn-1",
        "last_agent_message": null,
        "error": { "message": "You hit a limit.", "codex_error_info": info },
        "duration_ms": 153_540
    }))
}

fn started() -> String {
    event(json!({ "type": "task_started", "turn_id": "turn-1" }))
}

/// `failed_turn` of a session file with this text.
fn read(text: &str) -> Option<NormalizedHook> {
    let home = TempDir::new("codex-turn");
    let file = home.path().join("rollout.jsonl");
    std::fs::write(&file, text).unwrap();
    failed_turn(&file.to_string_lossy(), home.path())
}

#[test]
fn a_turn_at_its_limit_is_a_failure_that_names_the_limit() {
    let count = event(json!({ "type": "token_count", "info": null }));
    // Codex may write more after the turn, such as a changed setting.
    let after = event(json!({ "type": "thread_settings_applied" }));
    let end = failed(json!("usage_limit_exceeded"));
    let text = [started(), count, end, after].concat();

    let hook = read(&text).unwrap();

    assert_eq!(hook.signal, Signal::Failed);
    assert_eq!(hook.details["error"], "rate_limit");
    assert_eq!(hook.details["message"], "You hit a limit.");
    assert!(hook.transcript.is_some());
}

#[test]
fn another_error_keeps_its_message_only() {
    let info = json!({ "other": { "status": 503 } });
    let hook = read(&failed(info)).unwrap();

    assert_eq!(hook.details.get("error"), None);
    assert_eq!(hook.details["message"], "You hit a limit.");
}

#[test]
fn a_turn_that_did_not_fail_or_an_unknown_shape_tells_nothing() {
    let failure = failed(json!("usage_limit_exceeded"));
    let aborted = event(json!({ "type": "turn_aborted" }));
    let complete = |rest: Value| {
        let mut payload = json!({ "type": "task_complete", "turn_id": "turn-1" });
        payload["error"] = rest;
        event(payload)
    };
    for text in [
        String::new(),
        "not json\n".to_string(),
        started(),
        // The user sent the next prompt, or pressed Esc.
        format!("{failure}{}", started()),
        format!("{failure}{aborted}"),
        complete(Value::Null),
        complete(json!("a text")),
        complete(json!({ "message": 5 })),
        // The turn of a subagent.
        failure.replacen("turn-1", "turn-0", 1),
        // Words in the text of a message are no event.
        event(json!({ "type": "agent_message", "message": failure })),
        // Still being written.
        failure[..failure.len() - 10].to_string(),
    ] {
        assert_eq!(read(&text), None, "{text}");
    }
}

#[test]
fn a_failure_is_found_at_the_end_of_a_long_file() {
    let words = "x".repeat(100_000);
    let long = event(json!({ "type": "agent_message", "message": words }));
    let failure = failed(json!("usage_limit_exceeded"));

    assert!(read(&format!("{long}{failure}")).is_some());
    // Only the end is read: a turn event far before it tells nothing.
    assert_eq!(read(&format!("{failure}{long}")), None);
}

#[test]
fn a_file_outside_the_home_folder_is_not_read() {
    let (home, other) = (TempDir::new("codex-home"), TempDir::new("codex-other"));
    let file = other.path().join("rollout.jsonl");
    let text = failed(json!("usage_limit_exceeded"));
    std::fs::write(&file, text).unwrap();

    assert_eq!(failed_turn(&file.to_string_lossy(), home.path()), None);
}
