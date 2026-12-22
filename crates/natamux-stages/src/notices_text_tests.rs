use natamux_proto::tasks::task::PullRequestStatus;

use super::tests::{on, started, subtask};
use super::*;

// 3.5, one test per line.

#[test]
fn done_with_a_merged_pull_request() {
    let mut task = subtask("T-0512", TaskState::Done);
    task.pr = Some("https://github.com/o/r/pull/830".into());
    task.pr_status = Some(PullRequestStatus {
        state: "merged".into(),
        checks: "none".into(),
    });
    let mut events = started();
    events.push(on(
        3,
        "task.summarized",
        json!({ "summary": "Added the retry flag; docs left." }),
    ));
    assert_eq!(
        notice_text(&task, &events),
        "Subtask T-0512 done (PR #830 merged). Added the retry flag; docs left. Run natamux task \
         show T-0512."
    );
}

/// Regression test: the line was the plain "done", as for merged work.
#[test]
fn done_with_an_open_pull_request() {
    let mut task = subtask("T-0512", TaskState::Done);
    task.pr = Some("https://github.com/o/r/pull/830".into());
    task.pr_status = Some(PullRequestStatus {
        state: "open".into(),
        checks: "passing".into(),
    });
    assert_eq!(
        notice_text(&task, &started()),
        "Subtask T-0512 done, PR #830 is open (not merged yet), CI passing. Run natamux task show \
         T-0512."
    );
}

#[test]
fn done_without_a_pull_request_and_without_a_summary() {
    let task = subtask("T-0512", TaskState::Done);
    assert_eq!(
        notice_text(&task, &started()),
        "Subtask T-0512 done. Run natamux task show T-0512."
    );
    let mut events = started();
    events.push(on(3, "task.summarized", json!({ "summary": "Old." })));
    events.push(on(
        4,
        "task.summarized",
        json!({ "summary": "Spec written." }),
    ));
    assert_eq!(
        notice_text(&task, &events),
        "Subtask T-0512 done. Spec written. Run natamux task show T-0512."
    );
}

#[test]
fn failed_with_and_without_a_reason() {
    let task = subtask("T-0513", TaskState::Failed);
    let mut events = started();
    events.push(on(
        3,
        "agent.failed",
        json!({ "reason": "agent exited with code 1" }),
    ));
    assert_eq!(
        notice_text(&task, &events),
        "Subtask T-0513 failed at Implement: agent exited with code 1. Run natamux task show \
         T-0513."
    );
    let silent = [on(3, "stage.failed", json!({}))];
    assert_eq!(
        notice_text(&task, &silent),
        "Subtask T-0513 failed at Implement. Run natamux task show T-0513."
    );
}

#[test]
fn cancelled() {
    let task = subtask("T-0514", TaskState::Cancelled);
    assert_eq!(
        notice_text(&task, &started()),
        "Subtask T-0514 cancelled. Run natamux task show T-0514."
    );
}

#[test]
fn needs_input_with_a_question_and_with_none() {
    let mut task = subtask("T-0515", TaskState::NeedsInput);
    task.stage = "spec".into();
    let mut events = started();
    events.push(on(
        3,
        "agent.asked",
        json!({ "message": "Which database should I use?" }),
    ));
    assert_eq!(
        notice_text(&task, &events),
        "Subtask T-0515 waits for the owner at Spec: Which database should I use?."
    );
    let none = [on(3, "agent.asked", json!({}))];
    assert_eq!(
        notice_text(&task, &none),
        "Subtask T-0515 waits for the owner at Spec: a question."
    );
}

#[test]
fn needs_input_after_checks_failed_twice() {
    let task = subtask("T-0516", TaskState::NeedsInput);
    let mut events = started();
    let reasons = json!({ "final": true, "reasons": ["spec.md has no Goal section", "lint"] });
    events.push(on(3, "stage.check-failed", reasons));
    assert_eq!(
        notice_text(&task, &events),
        "Subtask T-0516 waits for the owner at Implement: checks failed twice (spec.md has no \
         Goal section)."
    );
}

#[test]
fn a_long_summary_or_reason_is_cut_to_200_characters() {
    let exact = "a".repeat(200);
    assert_eq!(cut(&exact), exact);
    let cut_text = cut(&"b".repeat(201));
    assert_eq!(cut_text.chars().count(), 200);
    assert!(cut_text.ends_with("b…"));

    let task = subtask("T-0513", TaskState::Failed);
    let events = [on(3, "agent.failed", json!({ "reason": "r".repeat(300) }))];
    let text = notice_text(&task, &events);
    assert!(text.contains(&format!(": {}…. Run", "r".repeat(199))));
}

#[test]
fn the_question_line() {
    assert_eq!(
        question_text("T-0512", "T-0512/q3", "Keep the old flag?"),
        "Subtask T-0512 asks you (T-0512/q3): Keep the old flag? Answer with natamux reply \
         T-0512/q3 \"<answer>\"."
    );
}

#[test]
fn the_answer_line_from_the_parent_and_from_the_owner() {
    let task = subtask("T-0512", TaskState::Idle);
    let events = [
        on(
            4,
            "question.answered",
            json!({ "id": "T-0512/q3", "answer": "Yes, keep it until v2.", "by": "parent",
                    "from": "T-0500" }),
        ),
        on(
            5,
            "question.answered",
            json!({ "id": "T-0512/q4", "answer": "No.", "by": "owner" }),
        ),
    ];
    let owed = owed_for_subtask(&task, &events);
    let texts: Vec<&str> = owed.answers.iter().map(|a| a.text.as_str()).collect();
    assert_eq!(
        texts,
        [
            "Answer to T-0512/q3 from T-0500: Yes, keep it until v2.",
            "Answer to T-0512/q4 from the owner: No.",
        ]
    );
}

// 3.4

#[test]
fn the_folded_example_matches() {
    let mut done = subtask("T-0512", TaskState::Done);
    done.pr = Some("https://github.com/o/r/pull/830".into());
    done.pr_status = Some(PullRequestStatus {
        state: "merged".into(),
        checks: "none".into(),
    });
    let asking = subtask("T-0513", TaskState::Idle);
    let asked = vec![on(
        3,
        "question.asked",
        json!({ "id": "T-0513/q1", "to": "parent", "message": "Which port?" }),
    )];
    let owed = owed_for_parent(&[], &[(done, started()), (asking, asked)]);
    assert_eq!(
        fold(&owed),
        "Subtask T-0512 done (PR #830 merged). Run natamux task show T-0512. | Subtask T-0513 \
         asks you (T-0513/q1): Which port? Answer with natamux reply T-0513/q1 \"<answer>\"."
    );
}

#[test]
fn folding_puts_notices_by_oldest_mark_then_questions_then_answers() {
    let piece = |id: &str, order: u64| Piece {
        id: id.into(),
        text: id.into(),
        order,
    };
    let owed = Owed {
        notices: vec![piece("late", 9), piece("early", 2)],
        questions: vec![piece("question", 1)],
        answers: vec![piece("answer", 0)],
        ..Owed::default()
    };
    assert_eq!(fold(&owed), "early | late | question | answer");
}

#[test]
fn folding_turns_line_breaks_into_spaces_and_drops_escapes() {
    let owed = Owed {
        answers: vec![Piece {
            id: "a".into(),
            text: "one\r\ntwo\nthree\rfour \x1b[31mred\x1b[0m".into(),
            order: 1,
        }],
        ..Owed::default()
    };
    assert_eq!(fold(&owed), "one two three four red");
}
