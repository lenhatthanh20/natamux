use natamux_proto::tasks::task::TaskState;
use serde_json::{Value, json};

use super::*;
use crate::notices::Piece;

fn on(seq: u64, kind: &str, payload: Value) -> StoredEvent {
    serde_json::from_value(json!({
        "seq": seq,
        "accepted": true,
        "event": {
            "taskId": "T-0512",
            "source": "system",
            "type": kind,
            "at": "2026-12-21T01:00:00.000Z",
            "payload": payload,
        },
    }))
    .unwrap()
}

fn made(id: &str, state: TaskState, terminal: Option<&str>) -> (Task, Vec<StoredEvent>) {
    let payload = match terminal {
        Some(terminal) => json!({ "parentTerminal": terminal }),
        None => json!({}),
    };
    let task = Task {
        id: id.into(),
        state,
        parent_id: Some("T-0500".into()),
        ..Task::default()
    };
    (task, vec![on(1, "task.created", payload)])
}

fn answer(id: &str, order: u64) -> Piece {
    Piece {
        id: id.into(),
        text: String::new(),
        order,
    }
}

#[test]
fn the_parent_terminal_is_read_from_task_created() {
    let (_, events) = made("T-0501", TaskState::Running, Some("8"));
    assert_eq!(parent_terminal(&events), Some("8"));
    let (_, events) = made("T-0501", TaskState::Running, None);
    assert_eq!(parent_terminal(&events), None);
}

#[test]
fn the_newest_open_subtask_with_a_terminal_wins() {
    let subtasks = vec![
        made("T-0501", TaskState::Running, Some("7")),
        made("T-0502", TaskState::Idle, Some("8")),
        made("T-0503", TaskState::Done, Some("9")),
        made("T-0504", TaskState::Running, None),
    ];
    assert_eq!(recorded_terminal_of_parent(&subtasks).as_deref(), Some("8"));
}

#[test]
fn all_finished_takes_the_newest_subtask_with_a_terminal() {
    let subtasks = vec![
        made("T-0501", TaskState::Done, Some("8")),
        made("T-0502", TaskState::Cancelled, Some("9")),
        made("T-0503", TaskState::Done, None),
    ];
    assert_eq!(recorded_terminal_of_parent(&subtasks).as_deref(), Some("9"));
}

#[test]
fn no_subtask_with_a_terminal_records_none() {
    let subtasks = vec![made("T-0501", TaskState::Running, None)];
    assert_eq!(recorded_terminal_of_parent(&subtasks), None);
    assert_eq!(recorded_terminal_of_parent(&[]), None);
}

#[test]
fn an_answer_goes_to_the_terminal_its_question_was_asked_from() {
    let events = vec![
        on(1, "task.created", json!({})),
        on(
            2,
            "question.asked",
            json!({ "id": "T-0512/q1", "terminal": "8" }),
        ),
        on(
            3,
            "question.asked",
            json!({ "id": "T-0512/q2", "terminal": "9" }),
        ),
        on(4, "question.asked", json!({ "id": "T-0512/q3" })),
    ];
    let mut owed = Owed::default();
    owed.answers.push(answer("T-0512/q2", 6));
    owed.answers.push(answer("T-0512/q1", 5));
    assert_eq!(answer_terminal(&events, &owed).as_deref(), Some("9"));
    assert_eq!(recorded_terminal(&events, &[], &owed).as_deref(), Some("9"));
    owed.answers.push(answer("T-0512/q3", 7));
    assert_eq!(answer_terminal(&events, &owed), None);
}

#[test]
fn notices_and_the_owners_answers_use_the_subtasks_terminal() {
    let subtasks = vec![made("T-0501", TaskState::Done, Some("8"))];
    let owed = Owed {
        answers: vec![answer("T-0501/q1", 5)],
        ..Owed::default()
    };
    assert_eq!(
        recorded_terminal(&[], &subtasks, &owed).as_deref(),
        Some("8")
    );
}

/// Terminal 1 may belong to an earlier stage with an agent still in it.
#[test]
fn a_message_goes_to_the_terminal_of_the_stage_that_started_last() {
    let events = [
        on(1, "stage.started", json!({ "terminal": "1" })),
        on(2, "stage.started", json!({ "terminal": "3" })),
    ];
    let mut owed = Owed {
        messages: vec![answer("T-0512/m4", 4)],
        ..Owed::default()
    };
    let recorded = recorded_terminal(&events, &[], &owed);
    assert_eq!(recorded.as_deref(), Some("3"));
    // An answer in the same line goes back to the agent that asked.
    owed.answers = vec![answer("T-0512/q1", 5)];
    assert_eq!(recorded_terminal(&events, &[], &owed), None);
}

/// Regression test: the prompt of a start for the agent in Terminal 1 went to the stage that
/// started last.
#[test]
fn a_prompt_goes_to_the_terminal_of_the_agent_that_the_start_picked() {
    let mut events = vec![
        on(1, "stage.started", json!({ "terminal": "1" })),
        on(2, "stage.started", json!({ "terminal": "3" })),
        on(4, MESSAGED, json!({ "text": "One.", "terminal": "1" })),
        // `task tell` names no terminal.
        on(5, MESSAGED, json!({ "text": "Two." })),
    ];
    let mut owed = Owed {
        messages: vec![answer("T-0512/m4", 4), answer("T-0512/m5", 5)],
        ..Owed::default()
    };
    let recorded = |events: &[StoredEvent], owed: &Owed| recorded_terminal(events, &[], owed);
    assert_eq!(recorded(&events, &owed).as_deref(), Some("1"));

    let third = json!({ "text": "Three.", "terminal": "2" });
    events.push(on(6, MESSAGED, third));
    owed.messages.push(answer("T-0512/m6", 6));
    assert_eq!(recorded(&events, &owed).as_deref(), Some("2"));

    // The prompts were typed.
    owed.messages = vec![answer("T-0512/m5", 5)];
    assert_eq!(recorded(&events, &owed).as_deref(), Some("3"));
}
