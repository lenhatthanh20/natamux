//! The parent passes a question on to the owner (design-delegation 5.4).

use super::*;

#[test]
fn the_parent_passes_a_question_on_to_the_owner_once() {
    let setup = setup();
    let id = setup.ask("Which API?", false).unwrap();
    let pass_on = |by: &str| setup.questions.pass_on(by, &id);
    for _ in 0..2 {
        assert_eq!(pass_on(&setup.parent).unwrap(), None);
        assert_escalated(&setup, &id, "parent", true);
    }
    assert_eq!(setup.state(&setup.subtask), TaskState::NeedsInput);
    // The timeout does not escalate it again.
    setup.wait(20 * MINUTE);
    assert_escalated(&setup, &id, "parent", true);
    let got = setup.answer(&id, "REST", By::Owner).unwrap();
    assert_eq!(got, answered(true, "owner"));
    assert_eq!(pass_on(&setup.parent).unwrap().as_deref(), Some("owner"));
    let error = pass_on(&setup.subtask).unwrap_err();
    assert!(matches!(error, QuestionError::NoQuestion { .. }));
}

/// Regression test: nothing was logged when the question was with the owner already, so the parent
/// saw it as one to answer after its context was compacted.
#[test]
fn a_question_already_with_the_owner_gets_the_mark_of_the_parent_once() {
    for (escalate, first) in [(false, "timeout"), (true, "agent")] {
        let setup = setup();
        let id = setup.ask("Which API?", escalate).unwrap();
        setup.wait(16 * MINUTE);
        for _ in 0..2 {
            let before = setup.questions.pass_on(&setup.parent, &id).unwrap();
            assert_eq!(before, None);
        }
        let expected = [first, "parent"].map(|why| format!("\"{id}\" \"{why}\""));
        assert_eq!(setup.reasons(), expected);
        assert_eq!(setup.logged("agent.asked").len(), 1);
    }
}
