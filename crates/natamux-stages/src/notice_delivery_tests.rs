use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::json;

use super::*;
use crate::notices::{Owed, owed_for_parent, owed_for_subtask, typed_payload};

fn log(kinds: &[(&str, Value)]) -> Vec<StoredEvent> {
    let stored = |(index, (kind, payload)): (usize, &(&str, Value))| StoredEvent {
        seq: index as u64 + 1,
        accepted: true,
        event: TaskEvent {
            task_id: "T-0500".into(),
            source: "system".into(),
            kind: (*kind).into(),
            at: "2026-12-22T01:00:00.000Z".into(),
            payload: payload.as_object().cloned().unwrap_or_default(),
        },
    };
    kinds.iter().enumerate().map(stored).collect()
}

fn subtask(id: &str, state: TaskState) -> (Task, Vec<StoredEvent>) {
    let task = Task {
        id: id.into(),
        state,
        stage: "implement".into(),
        parent_id: Some("T-0500".into()),
        ..Task::default()
    };
    (task, log(&[("stage.started", json!({}))]))
}

fn typed(owed: &Owed) -> (&'static str, Value) {
    (NOTICE_TYPED, typed_payload(owed, "paste"))
}

const LOST: (&str, Value) = (NOTICE_UNCONFIRMED, Value::Null);

#[test]
fn a_line_with_no_turn_is_owed_once_more_and_then_no_more() {
    let subtasks = [subtask("T-0512", TaskState::Done)];
    let owed = owed_for_parent(&[], &subtasks);
    let line = typed(&owed);
    let owed_after = |kinds: &[(&str, Value)]| owed_for_parent(&log(kinds), &subtasks);
    assert!(owed_after(std::slice::from_ref(&line)).is_empty());
    assert_eq!(owed_after(&[line.clone(), LOST]).notices, owed.notices);
    assert!(owed_after(&[line.clone(), LOST, line.clone()]).is_empty());
    assert!(owed_after(&[line.clone(), LOST, line, LOST]).is_empty());
}

#[test]
fn a_new_subtask_in_the_second_line_still_gets_its_own_second_try() {
    let first = [subtask("T-0512", TaskState::Done)];
    let both = [
        subtask("T-0512", TaskState::Done),
        subtask("T-0513", TaskState::Failed),
    ];
    let one = typed(&owed_for_parent(&[], &first));
    let two = typed(&owed_for_parent(&[], &both));
    let owed = owed_for_parent(&log(&[one, LOST, two, LOST]), &both);
    let ids: Vec<&str> = owed.notices.iter().map(|each| each.id.as_str()).collect();
    assert_eq!(ids, ["T-0513"]);
}

#[test]
fn a_lost_line_does_not_bring_back_what_an_earlier_line_told() {
    let first = [subtask("T-0512", TaskState::Done)];
    let both = [
        subtask("T-0512", TaskState::Done),
        subtask("T-0513", TaskState::Done),
    ];
    let one = typed(&owed_for_parent(&[], &first));
    let taken = log(std::slice::from_ref(&one));
    let two = typed(&owed_for_parent(&taken, &both));
    let owed = owed_for_parent(&log(&[one, two, LOST]), &both);
    let ids: Vec<&str> = owed.notices.iter().map(|each| each.id.as_str()).collect();
    assert_eq!(ids, ["T-0513"]);
}

#[test]
fn a_lost_answer_is_owed_once_more() {
    let (task, _) = subtask("T-0512", TaskState::Idle);
    let answer = json!({ "id": "T-0512/q1", "answer": "80", "by": "owner" });
    let answered = ("question.answered", answer);
    let events = log(std::slice::from_ref(&answered));
    let line = typed(&owed_for_subtask(&task, &events));
    let owed = |kinds: &[(&str, Value)]| owed_for_subtask(&task, &log(kinds)).answers.len();
    assert_eq!(owed(&[answered.clone(), line.clone()]), 0);
    assert_eq!(owed(&[answered.clone(), line.clone(), LOST]), 1);
    assert_eq!(owed(&[answered, line.clone(), LOST, line, LOST]), 0);
}

#[test]
fn a_hold_is_told_once_for_each_reason_until_a_line_is_typed() {
    let held = |reason: &str| (NOTICE_HELD, json!({ "reason": reason }));
    let events = log(&[held("running"), held("typing")]);
    assert!(hold_is_told(&events, "running"));
    assert!(!hold_is_told(&events, "needs-input"));
    let events = log(&[held("running"), (NOTICE_TYPED, json!({}))]);
    assert!(!hold_is_told(&events, "running"));
}
