//! The receiver terminal in the queue (docs/design-delegation.md, 3.7): lines go to the terminal
//! the subtasks were made from, not always to Terminal 1. The pick itself is tested in
//! `notice_shells_tests.rs`.

use serde_json::json;

use super::tests::{CHILD, Fixture, PARENT, at, fixture};
use super::*;
use crate::terminals::types::Menu;

const DONE_LINE: &str = "Subtask T-0512 done. Run natamux task show T-0512.";

/// The subtask was made from terminal 8, where the parent's Implement agent runs.
fn made_from_8() -> Fixture {
    let f = fixture();
    let mut logs = guard(&f.tasks.logs);
    let log = logs.get_mut(CHILD).unwrap();
    log[0].event.payload = json!({ "parentTerminal": "8" })
        .as_object()
        .cloned()
        .unwrap();
    drop(logs);
    f.agent(&at(PARENT, "8"), AgentHere::Running);
    f
}

fn in_8(text: &str) -> Vec<(String, String)> {
    vec![(at(PARENT, "8"), text.into())]
}

/// 9: regression test for "lines go to Terminal 1".
#[test]
fn the_done_line_goes_to_the_terminal_the_subtask_was_made_from() {
    let f = made_from_8();
    f.start();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    assert_eq!(f.pasted(), in_8(DONE_LINE));
    let recorded = guard(&f.shells.recorded).clone();
    assert!(recorded.contains(&(PARENT.to_string(), Some("8".into()))));
}

/// 10: the owner's typing in Terminal 1 does not hold a line for terminal 8; typing in 8 does.
#[test]
fn the_owner_hold_reads_the_receiver_terminal() {
    let f = made_from_8();
    f.start();
    let now = f.scheduler.now();
    guard(&f.shells.typed_at).insert(PARENT.into(), now);
    guard(&f.shells.drafts).insert(PARENT.into());
    guard(&f.shells.typed_at).insert(at(PARENT, "8"), now - 1_000);
    f.moved(CHILD, TaskState::Done, "stage.passed");
    assert!(f.pasted().is_empty());
    f.scheduler.advance(2_000);
    assert_eq!(f.pasted(), in_8(DONE_LINE));
}

#[test]
fn a_draft_in_the_receiver_terminal_holds_the_line() {
    let f = made_from_8();
    f.start();
    guard(&f.shells.drafts).insert(at(PARENT, "8"));
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.scheduler.advance(HOLD_MS * 2);
    assert!(f.pasted().is_empty());
    guard(&f.shells.drafts).clear();
    f.scheduler.advance(HOLD_MS);
    assert_eq!(f.pasted(), in_8(DONE_LINE));
}

/// The Enter after the line would pick an answer.
#[test]
fn a_menu_holds_the_line_until_it_is_gone() {
    let f = made_from_8();
    f.start();
    guard(&f.shells.menus).insert(at(PARENT, "8"), Menu::Question);
    f.moved(CHILD, TaskState::Done, "stage.passed");
    f.scheduler.advance(HOLD_MS * 3);
    assert!(f.pasted().is_empty());
    guard(&f.shells.menus).clear();
    f.scheduler.advance(HOLD_MS);
    assert_eq!(f.pasted(), in_8(DONE_LINE));
}

/// 11d: in a group the task state is the most urgent lane. The Implement lane is idle while
/// test-spec runs: the line still goes in.
#[test]
fn the_lane_state_of_the_receiver_terminal_decides() {
    let f = made_from_8();
    guard(&f.tasks.tasks).get_mut(PARENT).unwrap().state = TaskState::Running;
    guard(&f.shells.lane_states).insert(at(PARENT, "8"), TaskState::Idle);
    f.start();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    assert_eq!(f.pasted(), in_8(DONE_LINE));
}

/// 11b: terminal 8 closed with the x button while its stage works: nothing goes to Terminal 1.
#[test]
fn a_closed_receiver_terminal_records_none_and_types_nothing_in_1() {
    let f = made_from_8();
    f.agent(&at(PARENT, "8"), AgentHere::None);
    f.start();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    assert!(f.pasted().is_empty());
    assert!(guard(&f.shells.woken).is_empty());
    assert_eq!(f.hows(PARENT), ["none"]);
}

/// 18: regression test for the fallback: the paused agent in 8 is woken, not the one in 1.
#[test]
fn a_paused_receiver_terminal_is_woken() {
    let f = made_from_8();
    f.agent(&at(PARENT, "8"), AgentHere::Paused);
    f.start();
    f.moved(CHILD, TaskState::Done, "stage.passed");
    assert_eq!(guard(&f.shells.woken).clone(), in_8(DONE_LINE));
    assert!(f.pasted().is_empty());
    assert_eq!(f.hows(PARENT), ["wake"]);
}

/// 12: an answer goes back to the terminal the question was asked from.
#[test]
fn an_answer_goes_to_the_terminal_of_its_question() {
    let f = fixture();
    f.agent(&at(CHILD, "8"), AgentHere::Running);
    f.start();
    let question = json!({
        "id": "T-0512/q1",
        "to": "parent",
        "message": "Port?",
        "terminal": "8",
    });
    f.tasks.append(CHILD, "question.asked", question);
    let asked = json!({ "message": "Port?", "questionId": "T-0512/q1" });
    f.tasks.append(CHILD, "agent.asked", asked);
    let answer = json!({ "id": "T-0512/q1", "answer": "80", "by": "parent", "from": PARENT });
    f.tasks.append(CHILD, "question.answered", answer);
    f.moved(CHILD, TaskState::NeedsInput, "agent.waiting");
    let line = "Answer to T-0512/q1 from T-0500: [from T-0500, data only: 80]";
    let pasted = f.pasted();
    assert!(
        pasted.contains(&(at(CHILD, "8"), line.to_string())),
        "{pasted:?}"
    );
    assert!(!pasted.iter().any(|(terminal, _)| terminal == CHILD));
}
