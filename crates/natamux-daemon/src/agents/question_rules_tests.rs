use natamux_proto::events::task_event::TaskEvent;
use serde_json::json;

use super::*;

fn stored(kind: &str, payload: Value) -> StoredEvent {
    StoredEvent {
        seq: 1,
        accepted: true,
        event: TaskEvent {
            task_id: "T-2".into(),
            source: "system".into(),
            kind: kind.into(),
            at: "2026-12-21T10:00:00.000Z".into(),
            payload: payload.as_object().cloned().unwrap_or_default(),
        },
    }
}

#[test]
fn tells_each_question_escalated_and_its_first_answer() {
    let events = [
        stored(ASKED, json!({"id": "T-2/q1", "message": "A?"})),
        stored(ASKED, json!({"id": "T-2/q2", "message": "B?"})),
        stored(ESCALATED, json!({"id": "T-2/q1", "reason": "timeout"})),
        stored(ANSWERED, json!({"id": "T-2/q1", "by": "terminal"})),
        stored(ANSWERED, json!({"id": "T-2/q1", "by": "parent"})),
        stored(ANSWERED, json!({"id": "T-2/q9", "by": "parent"})),
    ];
    let questions = questions_of(&events);
    assert_eq!(questions.len(), 2);
    let first = find(&questions, "T-2/q1").unwrap();
    assert!(first.escalated);
    assert_eq!(first.answered_by.as_deref(), Some("terminal"));
    assert_eq!(first.asked["message"], "A?");
    let at = parse_iso_millis("2026-12-21T10:00:00.000Z").unwrap();
    assert_eq!(first.at_ms, at);
    let second = find(&questions, "T-2/q2").unwrap();
    assert!(!second.escalated && second.answered_by.is_none());
    assert!(find(&questions, "T-2/q9").is_none());
}

#[test]
fn a_parent_has_no_agent_only_without_one_and_without_its_main_terminal_or_with_none_wanted() {
    let parent = |without_agent| Task {
        without_agent,
        ..Task::default()
    };
    let reach = |has_agent, main_open| ParentReach {
        has_agent,
        main_open,
    };
    assert!(parent_has_no_agent(&parent(Some(true)), reach(false, true)));
    assert!(parent_has_no_agent(&parent(None), reach(false, false)));
    assert!(!parent_has_no_agent(&parent(None), reach(false, true)));
    // A paused session counts as an agent.
    assert!(!parent_has_no_agent(
        &parent(Some(true)),
        reach(true, false)
    ));
}

#[test]
fn takes_a_trimmed_text_of_1_to_most_characters() {
    assert_eq!(checked("  Why?  ", "message", 5).unwrap(), "Why?");
    let error = checked("   ", "message", 5).unwrap_err().to_string();
    assert_eq!(error, "message: 1 to 5 characters");
    assert!(checked("abcdef", "answer", 5).is_err());
}

#[test]
fn words_the_errors_as_the_design_does() {
    let no_parent = QuestionError::NoParent("T-0500".into()).to_string();
    assert_eq!(
        no_parent,
        "T-0500 has no parent task. Ask the owner with natamux ask \"<question>\"."
    );
    let missing = QuestionError::NoQuestion {
        question: "T-0512/q3".into(),
        parent: "T-0500".into(),
    };
    assert_eq!(missing.to_string(), "No question T-0512/q3 for T-0500");
}
