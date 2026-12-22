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
