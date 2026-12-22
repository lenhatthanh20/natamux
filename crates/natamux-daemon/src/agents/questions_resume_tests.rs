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

// Regression (T-0515 M412): two phones and the parent answered at once, and all three answers
// reached the subtask.
#[test]
fn of_many_phone_replies_at_once_one_is_typed() {
    let setup = setup();
    let id = setup.ask("Which API?", true).unwrap();
    let task = setup.tasks.get_task(&setup.subtask).unwrap();
    assert_eq!(setup.questions.waiting(&task), Some(id.clone()));
    let (questions, typed) = (&setup.questions, &AtomicU32::new(0));
    let reply = |seen: Option<&str>| {
        questions.reply_typed(&task, "1", seen, || {
            std::thread::sleep(std::time::Duration::from_millis(20));
            typed.fetch_add(1, Ordering::SeqCst);
            Ok::<(), String>(())
        })
    };
    let refused = std::thread::scope(|scope| {
        let calls: Vec<_> = (0..4)
            .map(|_| scope.spawn(|| reply(Some(id.as_str()))))
            .collect();
        calls
            .into_iter()
            .filter_map(|call| call.join().unwrap().unwrap())
            .count()
    });
    assert_eq!((typed.load(Ordering::SeqCst), refused), (1, 3));
    // The parent's answer comes too late.
    let got = setup.answer(&id, "REST", By::Parent).unwrap();
    assert_eq!(got, answered(false, "terminal"));

    // A page that read the task again sends a new prompt, also while the state did not change.
    assert_eq!(setup.questions.waiting(&task), None);
    assert_eq!(reply(None), Ok(None));
    // A page that still shows the question is refused, also once the agent works on.
    assert!(resume(&setup));
    assert_eq!(reply(Some(id.as_str())), Ok(Some("terminal".to_string())));
    assert_eq!(typed.load(Ordering::SeqCst), 2);
    assert_eq!(setup.logged(ANSWERED).len(), 1);
}

#[test]
fn a_phone_reply_after_the_parent_answered_types_nothing_and_a_failed_one_answers_nothing() {
    let setup = setup();
    let id = setup.ask("Which API?", true).unwrap();
    let task = setup.tasks.get_task(&setup.subtask).unwrap();
    let questions = &setup.questions;
    let failed = questions.reply_typed(&task, "1", None, || Err("No agent"));
    assert_eq!(failed, Err("No agent"));
    // Another terminal of the subtask did not ask.
    let other = questions.reply_typed(&task, "2", None, || Ok::<(), String>(()));
    assert_eq!(other, Ok(None));
    assert!(setup.logged(ANSWERED).is_empty());

    let got = setup.answer(&id, "REST", By::Parent).unwrap();
    assert_eq!(got, answered(true, "parent"));
    let seen = Some(id.as_str());
    let late = questions.reply_typed(&task, "1", seen, || Err("typed too late"));
    assert_eq!(late, Ok(Some("parent".to_string())));
}
