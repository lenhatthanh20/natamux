use super::*;

#[test]
fn a_subtask_row_has_the_pull_request_and_the_first_line_of_the_summary() {
    let task = Task {
        id: "T-0002".into(),
        parent_id: Some("T-0001".into()),
        pr: Some("https://github.com/o/r/pull/851".into()),
        summary: Some("\n14 columns and tests.\nDocs left.".into()),
        ..Task::default()
    };
    let sub = sub_of(&task).unwrap();
    assert_eq!(sub.pr.as_deref(), Some("PR #851 open"));
    assert_eq!(sub.summary.as_deref(), Some("14 columns and tests."));
    assert!(sub_of(&Task::default()).is_none());
}

#[test]
fn a_ready_subtask_says_that_it_waits_for_a_free_slot() {
    let task = |state| Task {
        parent_id: Some("T-0001".into()),
        state,
        stage: "implement".into(),
        workspace: Some("/w".into()),
        slot_stages: vec!["implement".into()],
        ..Task::default()
    };
    let ready = sub_of(&task(TaskState::Ready)).unwrap();
    let text = "Waits for a free agent slot";
    assert_eq!(ready.slot_wait.as_deref(), Some(text));
    assert_eq!(sub_of(&task(TaskState::Idle)).unwrap().slot_wait, None);
}

/// Nobody waits for the answer of a finished subtask.
#[test]
fn a_finished_subtask_has_no_open_question() {
    let task = |state| Task {
        parent_id: Some("T-0001".into()),
        state,
        questions: vec![OpenQuestion::default()],
        ..Task::default()
    };
    assert_eq!(sub_of(&task(TaskState::Idle)).unwrap().questions.len(), 1);
    let done = sub_of(&task(TaskState::Done)).unwrap();
    assert!(done.questions.is_empty());
}

/// Regression: a failure with no cause showed the cause of an older one.
#[test]
fn only_the_last_failure_says_why() {
    let event = |kind: &str, accepted: bool, payload: Value| -> StoredEvent {
        let event = json!({
            "taskId": "T-0002", "type": kind, "at": "t", "source": "agent", "payload": payload,
        });
        let stored = json!({ "seq": 1, "accepted": accepted, "event": event });
        serde_json::from_value(stored).unwrap()
    };
    let mut events = vec![
        event(
            "agent.failed",
            true,
            json!({ "reason": "sign-in failed\n" }),
        ),
        event("git.committed", true, json!({})),
        event("agent.failed", false, json!({ "reason": "not this one" })),
    ];
    assert_eq!(failure_of(&events, &[]).as_deref(), Some("sign-in failed"));
    events.push(event("agent.failed", true, json!({})));
    assert_eq!(failure_of(&events, &[]), None);
    assert_eq!(failure_of(&[], &[]), None);
}
