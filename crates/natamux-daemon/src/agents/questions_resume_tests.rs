//! A resume in the subtask's terminal answers its escalated question (design-delegation 5.3).

use super::*;

/// The owner types in the terminal of a subtask: its hook sends `agent.resumed`.
fn resume(setup: &Setup) -> bool {
    let moved = setup.apply(&setup.subtask, "agent.resumed", "agent", json!({}));
    setup.scheduler.advance(0);
    moved
}

#[test]
fn typing_the_answer_closes_the_escalated_question_the_subtask_waits_for() {
    let setup = setup();
    let id = setup.ask("Which API?", true).unwrap();
    assert!(resume(&setup));
    let logged = setup.logged(ANSWERED);
    assert_eq!(logged.len(), 1);
    assert_eq!(
        Value::Object(logged[0].event.payload.clone()),
        json!({ "id": id, "by": "terminal" })
    );
    // The CLI names the owner for it.
    let got = setup.answer(&id, "REST", By::Parent).unwrap();
    assert_eq!(got, answered(false, "terminal"));
}

#[test]
fn a_resume_closes_no_question_that_is_not_escalated() {
    let setup = setup();
    let id = setup.ask("Which API?", false).unwrap();
    let payload = json!({ "message": "Which API?", "questionId": id });
    let asked = setup.apply(&setup.subtask, "agent.asked", "agent", payload);
    assert!(asked);
    assert!(resume(&setup));
    assert!(setup.logged(ANSWERED).is_empty());
}

#[test]
fn a_resume_closes_no_question_the_newest_ask_is_not_for() {
    let setup = setup();
    // q1 waits for the parent; q2 asks the owner at once.
    let first = setup.ask("Which API?", false).unwrap();
    let second = setup.ask("Which API?", true).unwrap();
    // q1 times out while the subtask waits for q2: its ask is refused.
    setup.wait(16 * MINUTE);
    assert_eq!(setup.logged(ESCALATED).len(), 2);
    assert!(resume(&setup));
    let logged = setup.logged(ANSWERED);
    assert_eq!(logged.len(), 1);
    assert_eq!(logged[0].event.payload["id"], second);
    assert_ne!(second, first);

    // The newest ask names no question.
    let setup = self::setup();
    setup.set_state(&setup.subtask, "review");
    setup.ask("Which API?", true).unwrap();
    setup.set_state(&setup.subtask, "running");
    let plain = json!({ "message": "Merge?" });
    assert!(setup.apply(&setup.subtask, "agent.asked", "agent", plain));
    assert!(resume(&setup));
    assert!(setup.logged(ANSWERED).is_empty());
}

#[test]
fn a_resume_closes_nothing_unless_it_moves_the_subtask_out_of_needs_input() {
    // It left needs-input before.
    let setup = setup();
    setup.ask("Which API?", true).unwrap();
    setup.set_state(&setup.subtask, "idle");
    assert!(resume(&setup));
    assert!(setup.logged(ANSWERED).is_empty());
    // The resume is refused.
    let setup = self::setup();
    setup.ask("Which API?", true).unwrap();
    setup.set_state(&setup.subtask, "blocked");
    assert!(!resume(&setup));
    assert!(setup.logged(ANSWERED).is_empty());
}
