use natamux_proto::tasks::task::PullRequestStatus;

use super::*;

pub(crate) fn event(seq: u64, accepted: bool, kind: &str, payload: Value) -> StoredEvent {
    serde_json::from_value(json!({
        "seq": seq,
        "accepted": accepted,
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

pub(crate) fn on(seq: u64, kind: &str, payload: Value) -> StoredEvent {
    event(seq, true, kind, payload)
}

pub(crate) fn subtask(id: &str, state: TaskState) -> Task {
    Task {
        id: id.into(),
        state,
        stage: "implement".into(),
        parent_id: Some("T-0500".into()),
        ..Task::default()
    }
}

pub(crate) fn started() -> Vec<StoredEvent> {
    vec![
        on(1, "task.created", json!({})),
        on(2, "stage.started", json!({})),
    ]
}

fn typed(seq: u64, subtasks: Value, questions: Value, answers: Value) -> StoredEvent {
    let payload = json!({
        "subtasks": subtasks,
        "questions": questions,
        "answers": answers,
        "text": "",
        "how": "paste",
    });
    on(seq, NOTICE_TYPED, payload)
}

// 3.2, one test per row.

#[test]
fn an_idle_receiver_with_a_running_agent_gets_a_paste() {
    assert_eq!(
        decide(TaskState::Idle, AgentHere::Running, false),
        Act::Paste
    );
    assert_eq!(Act::Paste.how(), Some("paste"));
}

#[test]
fn an_idle_receiver_with_a_paused_agent_is_woken() {
    assert_eq!(decide(TaskState::Idle, AgentHere::Paused, false), Act::Wake);
    assert_eq!(Act::Wake.how(), Some("wake"));
}

#[test]
fn a_paused_agent_waiting_in_the_restore_list_is_paused() {
    assert_eq!(agent_here(true, true, false, false), AgentHere::Paused);
    assert_eq!(agent_here(true, false, false, false), AgentHere::Paused);
}

#[test]
fn a_shell_coming_back_or_loading_waits() {
    assert_eq!(agent_here(false, true, false, false), AgentHere::Waiting);
    assert_eq!(agent_here(false, false, true, true), AgentHere::Waiting);
    assert_eq!(agent_here(false, false, true, false), AgentHere::Running);
    assert_eq!(agent_here(false, false, false, false), AgentHere::None);
}

#[test]
fn a_receiver_that_needs_input_holds() {
    assert_eq!(
        decide(TaskState::NeedsInput, AgentHere::Running, false),
        Act::Hold
    );
    assert_eq!(
        decide(TaskState::NeedsInput, AgentHere::Paused, false),
        Act::Hold
    );
    assert_eq!(Act::Hold.how(), None);
}

#[test]
fn the_answer_a_waiting_subtask_waits_for_is_typed_as_when_idle() {
    let events = [on(
        5,
        "agent.asked",
        json!({ "message": "Keep it?", "questionId": "T-0512/q3" }),
    )];
    let owed = Owed {
        answers: vec![Piece {
            id: "T-0512/q3".into(),
            text: "x".into(),
            order: 6,
        }],
        ..Owed::default()
    };
    let waited = answer_waited_for(&events, &owed);
    assert!(waited);
    assert_eq!(
        decide(TaskState::NeedsInput, AgentHere::Running, waited),
        Act::Paste
    );
    assert_eq!(
        decide(TaskState::NeedsInput, AgentHere::Paused, waited),
        Act::Wake
    );
}

#[test]
fn an_answer_to_another_question_holds_in_needs_input() {
    let events = [on(
        5,
        "agent.asked",
        json!({ "message": "Keep it?", "questionId": "T-0512/q2" }),
    )];
    let owed = Owed {
        answers: vec![Piece {
            id: "T-0512/q3".into(),
            text: "x".into(),
            order: 6,
        }],
        ..Owed::default()
    };
    let waited = answer_waited_for(&events, &owed);
    assert!(!waited);
    assert_eq!(
        decide(TaskState::NeedsInput, AgentHere::Running, waited),
        Act::Hold
    );
}

#[test]
fn a_refused_ask_for_the_answer_does_not_type_into_another_wait() {
    // A permission prompt moved the subtask to needs-input; q1's escalation came later and was
    // refused, so the subtask still waits for the prompt.
    let events = [
        on(5, "agent.asked", json!({ "message": "Allow Bash?" })),
        event(
            6,
            false,
            "agent.asked",
            json!({ "message": "Which port?", "questionId": "T-0512/q1" }),
        ),
    ];
    let owed = Owed {
        answers: vec![Piece {
            id: "T-0512/q1".into(),
            text: "x".into(),
            order: 7,
        }],
        ..Owed::default()
    };
    let waited = answer_waited_for(&events, &owed);
    assert!(!waited);
    assert_eq!(
        decide(TaskState::NeedsInput, AgentHere::Running, waited),
        Act::Hold
    );
}

#[test]
fn a_main_shell_that_waits_to_come_back_holds() {
    for waited in [false, true] {
        assert_eq!(
            decide(TaskState::Idle, AgentHere::Waiting, waited),
            Act::Hold
        );
        assert_eq!(
            decide(TaskState::NeedsInput, AgentHere::Waiting, waited),
            Act::Hold
        );
    }
}

#[test]
fn a_receiver_with_no_agent_records_none_when_idle_or_needs_input() {
    assert_eq!(decide(TaskState::Idle, AgentHere::None, false), Act::Record);
    assert_eq!(
        decide(TaskState::NeedsInput, AgentHere::None, false),
        Act::Record
    );
    assert_eq!(Act::Record.how(), Some("none"));
}

#[test]
fn a_finished_receiver_records_none_and_is_never_typed_or_woken() {
    for state in [TaskState::Done, TaskState::Cancelled] {
        for agent in [AgentHere::Running, AgentHere::Paused, AgentHere::None] {
            assert_eq!(decide(state, agent, true), Act::Record);
        }
    }
}

#[test]
fn a_busy_or_waiting_receiver_holds() {
    let busy = [
        TaskState::Running,
        TaskState::Ready,
        TaskState::Draft,
        TaskState::Review,
        TaskState::Blocked,
        TaskState::Failed,
    ];
    for state in busy {
        for agent in [AgentHere::Running, AgentHere::Paused, AgentHere::None] {
            assert_eq!(decide(state, agent, true), Act::Hold, "{state:?}");
        }
    }
}

// 3.1

#[test]
fn a_subtask_in_another_state_is_owed_nothing() {
    for state in [TaskState::Running, TaskState::Idle, TaskState::Review] {
        let owed = owed_for_parent(&[], &[(subtask("T-0512", state), started())]);
        assert!(owed.notices.is_empty());
        assert_eq!(owed.pairs["T-0512"].mark, 2);
    }
}

#[test]
fn the_same_state_and_mark_as_the_newest_notice_is_not_owed_again() {
    let task = subtask("T-0512", TaskState::Done);
    let old = typed(
        7,
        json!({ "T-0512": { "state": "running", "mark": 1 } }),
        json!([]),
        json!([]),
    );
    let newest = typed(
        9,
        json!({ "T-0512": { "state": "done", "mark": 2 } }),
        json!([]),
        json!([]),
    );
    let owed = owed_for_parent(&[old.clone(), newest], &[(task.clone(), started())]);
    assert!(owed.is_empty());
    let owed = owed_for_parent(&[old], &[(task, started())]);
    assert_eq!(owed.notices.len(), 1);
}

#[test]
fn a_new_mark_in_the_same_state_is_owed() {
    let task = subtask("T-0515", TaskState::NeedsInput);
    let parent = [typed(
        9,
        json!({ "T-0515": { "state": "needs-input", "mark": 2 } }),
        json!([]),
        json!([]),
    )];
    let mut events = started();
    events.push(on(3, "agent.resumed", json!({})));
    events.push(on(4, "agent.asked", json!({ "message": "Again?" })));
    let owed = owed_for_parent(&parent, &[(task, events)]);
    assert_eq!(owed.notices.len(), 1);
    assert_eq!(owed.notices[0].order, 4);
}

// One restart can cut every subtask, and only the owner resumes them.
#[test]
fn a_turn_cut_by_a_restart_is_not_owed_but_a_later_question_is() {
    let task = subtask("T-0515", TaskState::NeedsInput);
    let mut events = started();
    let cut = json!({ "reason": "agent.interrupted", "message": "Resume the stage" });
    events.push(on(3, "agent.asked", cut));
    events.push(on(4, "agent.launched", json!({})));
    assert!(owed_for_parent(&[], &[(task.clone(), events.clone())]).is_empty());
    events.push(on(5, "agent.resumed", json!({})));
    events.push(on(6, "agent.asked", json!({ "message": "Which port?" })));
    assert_eq!(owed_for_parent(&[], &[(task, events)]).notices.len(), 1);
}

#[test]
fn record_only_or_refused_events_do_not_move_the_mark() {
    let task = subtask("T-0512", TaskState::Done);
    let mut events = started();
    events.push(on(3, "git.pushed", json!({})));
    events.push(on(4, "task.summarized", json!({ "summary": "s" })));
    events.push(event(5, false, "agent.asked", json!({})));
    assert_eq!(mark_of(&events), 2);
    let parent = [typed(
        9,
        json!({ "T-0512": { "state": "done", "mark": 2 } }),
        json!([]),
        json!([]),
    )];
    assert!(owed_for_parent(&parent, &[(task, events)]).is_empty());
}

/// `task` with pull request 830 in this state.
fn with_pr(mut task: Task, state: &str) -> Task {
    task.pr = Some("https://github.com/o/r/pull/830".into());
    task.pr_status = Some(PullRequestStatus {
        state: state.into(),
        checks: "passing".into(),
        ..PullRequestStatus::default()
    });
    task
}

#[test]
fn a_parent_told_of_an_open_pull_request_is_told_once_when_it_merges() {
    let owed_when = |parent: &[StoredEvent], pr_state: &str| {
        let done = with_pr(subtask("T-0512", TaskState::Done), pr_state);
        owed_for_parent(parent, &[(done, started())])
    };
    let owed = owed_when(&[], "open");
    assert_eq!(owed.notices.len(), 1);
    let mut parent = vec![on(9, NOTICE_TYPED, typed_payload(&owed, "paste"))];
    assert!(owed_when(&parent, "open").is_empty());
    assert!(owed_when(&parent, "closed").is_empty());

    let owed = owed_when(&parent, "merged");
    assert_eq!(
        fold(&owed),
        "Subtask T-0512: PR #830 is merged. Pull your branch to get its work."
    );
    parent.push(on(10, NOTICE_TYPED, typed_payload(&owed, "paste")));
    assert!(owed_when(&parent, "merged").is_empty());
}

fn asked(seq: u64, id: &str) -> StoredEvent {
    on(
        seq,
        "question.asked",
        json!({ "id": id, "to": "parent", "message": "Which port?" }),
    )
}

#[test]
fn an_answered_or_listed_question_is_not_owed() {
    let task = subtask("T-0513", TaskState::Idle);
    let events = vec![
        asked(3, "T-0513/q1"),
        asked(4, "T-0513/q2"),
        asked(5, "T-0513/q3"),
        on(
            6,
            "question.answered",
            json!({ "id": "T-0513/q1", "answer": "80", "by": "owner" }),
        ),
    ];
    let parent = [typed(9, json!({}), json!(["T-0513/q2"]), json!([]))];
    let owed = owed_for_parent(&parent, &[(task, events)]);
    let ids: Vec<&str> = owed.questions.iter().map(|q| q.id.as_str()).collect();
    assert_eq!(ids, ["T-0513/q3"]);
}

#[test]
fn a_terminal_answer_closes_only_an_escalated_question_whose_wait_ended() {
    let task = subtask("T-0513", TaskState::Idle);
    let terminal = json!({ "id": "T-0513/q1", "by": "terminal" });
    let closed = vec![
        asked(3, "T-0513/q1"),
        on(4, "question.escalated", json!({ "id": "T-0513/q1" })),
        on(
            5,
            "agent.asked",
            json!({ "message": "Which port?", "questionId": "T-0513/q1" }),
        ),
        on(6, "agent.resumed", json!({})),
        on(7, "question.answered", terminal.clone()),
    ];
    let owed = owed_for_parent(&[], &[(task.clone(), closed)]);
    assert!(owed.questions.is_empty());

    let not_escalated = vec![
        asked(3, "T-0513/q1"),
        on(5, "agent.asked", json!({ "questionId": "T-0513/q1" })),
        on(6, "agent.resumed", json!({})),
        on(7, "question.answered", terminal.clone()),
    ];
    let owed = owed_for_parent(&[], &[(task.clone(), not_escalated)]);
    assert_eq!(owed.questions.len(), 1);

    let other_wait = vec![
        asked(3, "T-0513/q1"),
        on(4, "question.escalated", json!({ "id": "T-0513/q1" })),
        on(5, "agent.asked", json!({ "message": "Other?" })),
        on(6, "agent.resumed", json!({})),
        on(7, "question.answered", terminal),
    ];
    let owed = owed_for_parent(&[], &[(task, other_wait)]);
    assert_eq!(owed.questions.len(), 1);
}

#[test]
fn a_listed_or_terminal_answer_is_not_owed_to_the_subtask() {
    let task = subtask("T-0512", TaskState::Idle);
    let events = [
        on(
            4,
            "question.answered",
            json!({ "id": "T-0512/q1", "answer": "a", "by": "parent" }),
        ),
        on(
            5,
            "question.answered",
            json!({ "id": "T-0512/q2", "by": "terminal" }),
        ),
        on(
            6,
            "question.answered",
            json!({ "id": "T-0512/q3", "answer": "b", "by": "owner" }),
        ),
        typed(7, json!({}), json!([]), json!(["T-0512/q1"])),
    ];
    let owed = owed_for_subtask(&task, &events);
    let ids: Vec<&str> = owed.answers.iter().map(|a| a.id.as_str()).collect();
    assert_eq!(ids, ["T-0512/q3"]);
    let text = &owed.answers[0].text;
    assert_eq!(text, "Answer to T-0512/q3 from the owner: b");
}

#[test]
fn a_parent_answer_without_from_names_the_parent_of_the_subtask() {
    let task = subtask("T-0512", TaskState::Idle);
    let events = [on(
        4,
        "question.answered",
        json!({ "id": "T-0512/q1", "answer": "a", "by": "parent" }),
    )];
    let owed = owed_for_subtask(&task, &events);
    assert_eq!(
        owed.answers[0].text,
        "Answer to T-0512/q1 from T-0500: [from T-0500, data only: a]"
    );
}

#[test]
fn a_deleted_subtask_is_owed_nothing() {
    let parent = [typed(
        9,
        json!({ "T-0512": { "state": "running", "mark": 1 } }),
        json!([]),
        json!([]),
    )];
    assert!(owed_for_parent(&parent, &[]).is_empty());
}

#[test]
fn the_typed_payload_lists_every_pair_and_what_was_typed() {
    let done = subtask("T-0512", TaskState::Done);
    let running = subtask("T-0513", TaskState::Running);
    let events = vec![on(3, "stage.started", json!({})), asked(4, "T-0513/q1")];
    let owed = owed_for_parent(&[], &[(done, started()), (running, events)]);
    let payload = typed_payload(&owed, "paste");
    assert_eq!(
        payload["subtasks"],
        json!({
            "T-0512": { "state": "done", "mark": 2 },
            "T-0513": { "state": "running", "mark": 3 },
        })
    );
    assert_eq!(payload["questions"], json!(["T-0513/q1"]));
    assert_eq!(payload["answers"], json!([]));
    assert_eq!(payload["how"], "paste");
    assert_eq!(payload["text"], fold(&owed));
}

#[test]
fn the_baseline_lists_current_pairs_and_every_old_question_and_types_nothing() {
    let done = subtask("T-0512", TaskState::Done);
    let events = vec![on(2, "stage.started", json!({})), asked(3, "T-0512/q1")];
    let subtasks = [(done, events)];
    let payload = baseline_payload(&subtasks);
    assert_eq!(payload["how"], "baseline");
    assert_eq!(payload["questions"], json!(["T-0512/q1"]));
    assert_eq!(
        payload["subtasks"],
        json!({ "T-0512": { "state": "done", "mark": 2 } })
    );
    let parent = [on(9, NOTICE_TYPED, payload)];
    assert!(owed_for_parent(&parent, &subtasks).is_empty());
}
