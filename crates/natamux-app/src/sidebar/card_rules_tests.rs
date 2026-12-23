use natamux_proto::events::task_event::TaskEvent;
use serde_json::json;

use super::*;

fn task(state: TaskState) -> Task {
    Task {
        id: "T-0001".into(),
        title: "Example".into(),
        state,
        branch: Some("natamux/t-0001-example".into()),
        workspace: Some("/work/T-0001".into()),
        ..Task::default()
    }
}

fn asked(message: &str) -> StoredEvent {
    let event: TaskEvent = serde_json::from_value(json!({
        "taskId": "T-0001", "source": "agent", "type": "agent.asked", "at": "",
        "payload": {"message": message}
    }))
    .unwrap();
    StoredEvent {
        seq: 1,
        accepted: true,
        event,
    }
}

fn row(agent: Option<&str>, state: Option<TaskState>) -> ShellRow {
    ShellRow {
        key: "shell:1".into(),
        label: "Terminal 1".into(),
        agent: agent.map(str::to_owned),
        state,
        shell: Some("1".into()),
        plain: agent.is_none(),
    }
}

fn with_stages(stage: &str, stages: Vec<serde_json::Value>) -> Task {
    Task {
        stage: stage.into(),
        stages,
        ..task(TaskState::Running)
    }
}

#[test]
fn a_card_follows_the_open_workspace_unless_a_fold_is_saved() {
    assert_eq!(card_fold_key("T-0001"), "task:T-0001");
    assert!(is_card_open(&[], "T-0001", true));
    assert!(!is_card_open(&[], "T-0001", false));
    let saved = vec![("task:T-0001".to_owned(), true)];
    assert!(is_card_open(&saved, "T-0001", false));
    let folded = vec![("task:T-0001".to_owned(), false)];
    assert!(!is_card_open(&folded, "T-0001", true));
}

#[test]
fn opening_a_task_unfolds_it_and_its_parent() {
    let mut child = task(TaskState::Running);
    child.parent_id = Some("T-0009".into());
    let folds = opened_folds(&[("task:T-0001".to_owned(), false)], None, &child);
    assert!(is_card_open(&folds, "T-0001", false));
    assert!(is_card_open(&folds, "T-0009", false));
    let folds = opened_folds(&[], None, &task(TaskState::Running));
    assert_eq!(folds, [("task:T-0001".to_owned(), true)]);
}

#[test]
fn opening_another_task_folds_the_card_left_behind() {
    let mut other = task(TaskState::Running);
    other.id = "T-0002".into();
    // The task left behind in main folds its card; the new one unfolds it.
    let folds = opened_folds(&[], Some("T-0001"), &other);
    assert!(!is_card_open(&folds, "T-0001", false));
    assert!(is_card_open(&folds, "T-0002", false));
    // A saved open fold of the task left behind is dropped too.
    let saved = [("task:T-0001".to_owned(), true)];
    let folds = opened_folds(&saved, Some("T-0001"), &other);
    assert!(!is_card_open(&folds, "T-0001", false));
    assert!(is_card_open(&folds, "T-0002", false));
    // Opening the open task again keeps its card unfolded.
    let folds = opened_folds(&folds, Some("T-0002"), &other);
    assert!(is_card_open(&folds, "T-0002", false));
    // With no task open before, nothing is folded.
    let folds = opened_folds(&[], None, &task(TaskState::Running));
    assert_eq!(folds, [("task:T-0001".to_owned(), true)]);
}

#[test]
fn opening_a_task_unfolds_its_folded_project_and_finished_group() {
    // T-0436: a notification opened a task in a folded project, and its card had no line.
    let mut running = task(TaskState::Running);
    running.repo = Some("natamux".into());
    let saved = [("repo:natamux".to_owned(), false)];
    let folds = opened_folds(&saved, None, &running);
    assert!(is_fold_open(&folds, "repo:natamux", false));
    // An open project saves no extra fold.
    let folds = opened_folds(&[], None, &running);
    assert_eq!(folds, [("task:T-0001".to_owned(), true)]);
    // A task with no project uses the default group's key.
    let folds = opened_folds(
        &[("repo:default".to_owned(), false)],
        None,
        &task(TaskState::Done),
    );
    assert!(is_fold_open(&folds, "repo:default", false));
    // "N finished" is folded by default: a finished task unfolds it, a running one does not.
    assert!(is_fold_open(&folds, "finished:default", false));
    let folds = opened_folds(&[], None, &task(TaskState::Cancelled));
    assert!(is_fold_open(&folds, "finished:default", false));
    let folds = opened_folds(&[], None, &task(TaskState::Running));
    assert!(!is_fold_open(&folds, "finished:default", false));
}

#[test]
fn a_waiting_box_has_the_question_and_the_button_of_its_state() {
    let events = [asked("Which branch?")];
    let waiting = waiting_of(&task(TaskState::NeedsInput), Some(&events)).unwrap();
    assert_eq!(waiting.text, "Which branch?");
    assert_eq!(waiting.button, WaitButton::Answer);
    assert_eq!(WaitButton::Answer.label(), "Answer");
    assert_eq!(WaitButton::OpenTerminal.label(), "Open terminal");
    assert_eq!(WaitButton::OpenTask.label(), "Open task");
}

#[test]
fn a_task_that_needs_input_waits_for_the_answer_before_its_events_are_read() {
    let waiting = waiting_of(&task(TaskState::NeedsInput), None).unwrap();
    assert_eq!(waiting.text, "Waiting for your answer");
}

#[test]
fn a_failed_task_opens_its_terminal() {
    let waiting = waiting_of(&task(TaskState::Failed), None).unwrap();
    assert_eq!(waiting.text, "The agent failed.");
    assert_eq!(waiting.button, WaitButton::OpenTerminal);
}

#[test]
fn a_blocked_task_names_what_it_waits_for() {
    let mut blocked = task(TaskState::Blocked);
    assert_eq!(waiting_of(&blocked, None).unwrap().text, "Blocked.");
    blocked.depends_on = vec!["T-0002".into(), "T-0003".into()];
    let waiting = waiting_of(&blocked, None).unwrap();
    assert_eq!(waiting.text, "Waits for T-0002, T-0003.");
    assert_eq!(waiting.button, WaitButton::OpenTask);
}

#[test]
fn a_task_that_does_not_need_the_user_has_no_waiting_box() {
    for state in [TaskState::Running, TaskState::Review, TaskState::Done] {
        assert_eq!(waiting_of(&task(state), None), None);
    }
}

#[test]
fn the_stage_chip_has_the_step_and_the_stage() {
    let two = with_stages("implement", vec![json!("plan"), json!("implement")]);
    let chip = stage_chip(&two).unwrap();
    assert_eq!(chip.step.as_deref(), Some("2/2"));
    assert_eq!(chip.stage, stage_name("implement"));
    assert_eq!(card_stage(&two), Some(stage_name("implement")));
}

#[test]
fn a_task_with_one_stage_has_no_step() {
    let one = with_stages("implement", vec![json!("implement")]);
    assert_eq!(stage_chip(&one).unwrap().step, None);
}

#[test]
fn a_parallel_group_joins_its_stages() {
    let group = json!({"id": "work", "parallel": ["build", "docs"]});
    let task = with_stages("build", vec![json!("plan"), group]);
    let chip = stage_chip(&task).unwrap();
    assert_eq!(chip.step.as_deref(), Some("2/2"));
    assert_eq!(
        chip.stage,
        format!("{} ∥ {}", stage_name("build"), stage_name("docs"))
    );
}

#[test]
fn a_draft_and_a_finished_task_have_no_stage() {
    for state in [TaskState::Draft, TaskState::Done, TaskState::Cancelled] {
        let mut each = with_stages("implement", vec![json!("implement")]);
        each.state = state;
        assert_eq!(card_stage(&each), None);
        assert_eq!(stage_chip(&each), None);
    }
}

#[test]
fn a_card_has_one_avatar_per_agent_terminal() {
    let rows = [
        row(Some("claude-code"), Some(TaskState::Running)),
        row(None, None),
        row(Some("codex"), None),
    ];
    let agents = card_agents(&task(TaskState::Running), &rows);
    assert_eq!(
        agents,
        [
            AgentAvatar {
                agent: "claude-code".into(),
                state: Some(TaskState::Running)
            },
            AgentAvatar {
                agent: "codex".into(),
                state: None
            },
        ]
    );
}

#[test]
fn a_card_without_agent_terminals_shows_the_agent_of_the_task() {
    let mut review = task(TaskState::Review);
    review.agent = Some("claude-code".into());
    let rows = [row(None, None)];
    assert_eq!(
        card_agents(&review, &rows),
        [AgentAvatar {
            agent: "claude-code".into(),
            state: Some(TaskState::Review)
        }]
    );
    review.agent = None;
    assert!(card_agents(&review, &rows).is_empty());
}

#[test]
fn more_than_three_agents_show_a_plus_count() {
    assert_eq!(more_agents(3), None);
    assert_eq!(more_agents(5).as_deref(), Some("+2"));
}

#[test]
fn the_pull_request_chip_shows_the_checks() {
    let mut review = task(TaskState::Review);
    assert_eq!(pr_chip(&review), None);
    review.pr = Some("https://github.com/o/r/pull/81234".into());
    assert_eq!(
        pr_chip(&review),
        Some(PrChip {
            text: "#81234".into(),
            tone: None
        })
    );
    let status = |checks: &str| {
        Some(PullRequestStatus {
            state: "open".into(),
            checks: checks.into(),
            ..PullRequestStatus::default()
        })
    };
    let cases = [
        ("passing", "#81234 ✓", Some(TaskState::Done)),
        ("failing", "#81234 ✕", Some(TaskState::Failed)),
        ("pending", "#81234 ●", Some(TaskState::Running)),
        ("none", "#81234", None),
    ];
    for (checks, text, tone) in cases {
        review.pr_status = status(checks);
        let chip = pr_chip(&review).unwrap();
        assert_eq!((chip.text.as_str(), chip.tone), (text, tone));
    }
}

#[test]
fn the_pull_request_chip_shows_a_conflict_and_requested_changes() {
    let chip = |state: &str, checks: &str, conflict: bool, changes: bool| {
        let mut task = task(TaskState::Ready);
        task.pr = Some("https://github.com/o/r/pull/12".into());
        task.pr_status = Some(PullRequestStatus {
            state: state.into(),
            checks: checks.into(),
            mergeable: conflict.then(|| "conflicting".into()),
            review: changes.then(|| "changes-requested".into()),
            head: None,
        });
        let chip = pr_chip(&task).unwrap();
        (chip.text, chip.tone)
    };
    assert_eq!(
        chip("open", "passing", true, false),
        ("#12 ✓ · conflicts".into(), Some(TaskState::Failed))
    );
    assert_eq!(
        chip("open", "passing", false, true),
        (
            "#12 ✓ · changes requested".into(),
            Some(TaskState::NeedsInput)
        )
    );
    assert_eq!(
        chip("open", "failing", true, true),
        (
            "#12 ✕ · conflicts · changes requested".into(),
            Some(TaskState::Failed)
        )
    );
    assert_eq!(
        chip("merged", "passing", true, true),
        ("#12 ✓".into(), Some(TaskState::Done))
    );
}

/// Regression: a restart cut both stages of a group, and the reason of "one" was gone from the
/// sidebar once "two" went on.
#[test]
fn a_card_keeps_the_reason_of_the_stage_that_still_waits() {
    let mut both = task(TaskState::NeedsInput);
    both.lanes.insert("one".into(), "needs-input".into());
    both.lanes.insert("two".into(), "running".into());
    let of = |stage: &str, mut stored: StoredEvent| {
        stored.event.payload.insert("stage".into(), stage.into());
        stored
    };
    let mut resumed = asked("");
    resumed.event.kind = "agent.resumed".into();
    let events = [of("one", asked("Resume the stage")), of("two", resumed)];
    let waiting = waiting_of(&both, Some(&events));
    assert_eq!(
        waiting.map(|waiting| waiting.text).as_deref(),
        Some("Resume the stage")
    );
}
