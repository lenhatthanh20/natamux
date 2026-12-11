use natamux_proto::projects::repo::Repo;

use super::*;

fn task(id: &str, state: TaskState) -> Task {
    Task {
        id: id.into(),
        title: format!("Title of {id}"),
        state,
        ..Task::default()
    }
}

fn ids(tasks: &[&Task]) -> Vec<String> {
    tasks.iter().map(|task| task.id.clone()).collect()
}

#[test]
fn lists_tasks_that_moved_into_a_state_that_needs_the_user() {
    let before = states_by_id(&[
        task("T-0001", TaskState::Running),
        task("T-0002", TaskState::Running),
        task("T-0003", TaskState::Review),
        task("T-0004", TaskState::Running),
    ]);
    let now = [
        task("T-0001", TaskState::NeedsInput),
        task("T-0002", TaskState::Running),
        task("T-0003", TaskState::Failed),
        task("T-0004", TaskState::Review),
        task("T-0005", TaskState::Failed),
    ];
    assert_eq!(
        ids(&tasks_that_started_waiting(&before, &now)),
        ["T-0001", "T-0004"]
    );
}

#[test]
fn lists_nothing_the_first_time() {
    let now = [task("T-0001", TaskState::Review)];
    assert!(tasks_that_started_waiting(&States::new(), &now).is_empty());
}

fn at_stage(id: &str, state: TaskState, stage: &str) -> Task {
    Task {
        stage: stage.into(),
        repo: Some("repo-1".into()),
        ..task(id, state)
    }
}

fn repos() -> Vec<Repo> {
    vec![Repo {
        id: "repo-1".into(),
        name: "natamux".into(),
        path: "/src/natamux".into(),
        worktrees_dir: None,
    }]
}

#[test]
fn titles_the_note_with_the_task_and_says_what_happened_where() {
    assert_eq!(
        notification_for(&at_stage("T-0001", TaskState::Review, "spec"), &repos()),
        Notification {
            title: "Title of T-0001".into(),
            body: "Spec waits for your approval\nT-0001 · natamux".into()
        }
    );
}

fn staged(state: TaskState) -> String {
    let task = at_stage("T-0001", state, "test-spec");
    notification_for(&task, &repos()).body
}

fn bare(state: TaskState) -> String {
    notification_for(&task("T-0002", state), &repos()).body
}

#[test]
fn says_why_each_state_rings_with_its_stage() {
    assert_eq!(
        staged(TaskState::NeedsInput),
        "Needs your input at Test spec\nT-0001 · natamux"
    );
    assert_eq!(
        staged(TaskState::Failed),
        "Failed at Test spec\nT-0001 · natamux"
    );
    assert_eq!(
        staged(TaskState::Blocked),
        "Blocked at Test spec\nT-0001 · natamux"
    );
    assert_eq!(staged(TaskState::Done), "Done\nT-0001 · natamux");
}

#[test]
fn leaves_out_the_stage_and_the_project_it_does_not_know() {
    assert_eq!(bare(TaskState::NeedsInput), "Needs your input\nT-0002");
    assert_eq!(bare(TaskState::Review), "Waits for your review\nT-0002");
    assert_eq!(bare(TaskState::Failed), "Failed\nT-0002");
    assert_eq!(bare(TaskState::Blocked), "Blocked\nT-0002");
    let gone = Task {
        repo: Some("removed".into()),
        ..task("T-0003", TaskState::Done)
    };
    assert_eq!(notification_for(&gone, &repos()).body, "Done\nT-0003");
}

#[test]
fn rings_for_tasks_that_started_waiting_and_then_for_tasks_that_finished() {
    let before = states_by_id(&[
        task("T-0001", TaskState::Running),
        task("T-0002", TaskState::Review),
        task("T-0003", TaskState::Running),
    ]);
    let now = [
        task("T-0001", TaskState::Done),
        task("T-0002", TaskState::Running),
        task("T-0003", TaskState::NeedsInput),
    ];
    let ids: Vec<String> = rings(&before, &now, &[])
        .into_iter()
        .map(|ring| ring.task_id)
        .collect();
    assert_eq!(ids, ["T-0003", "T-0001"]);
}

fn with_lanes(state: TaskState, lanes: serde_json::Value) -> Task {
    Task {
        lanes: lanes.as_object().cloned().unwrap_or_default(),
        ..at_stage("T-0001", state, "implement")
    }
}

#[test]
fn rings_again_when_another_terminal_of_a_waiting_task_starts_to_wait() {
    let one = with_lanes(
        TaskState::NeedsInput,
        serde_json::json!({ "implement": "needs-input", "self-check": "running" }),
    );
    let two = with_lanes(
        TaskState::NeedsInput,
        serde_json::json!({ "implement": "needs-input", "self-check": "needs-input" }),
    );
    let ring = rings(&states_by_id(&[one]), std::slice::from_ref(&two), &repos());
    assert_eq!(ring.len(), 1);
    assert_eq!(ring[0].stage.as_deref(), Some("self-check"));
    assert_eq!(
        ring[0].note.body,
        "Needs your input at Self check\nT-0001 \u{b7} natamux"
    );
    assert!(rings(&states_by_id(std::slice::from_ref(&two)), &[two], &repos()).is_empty());
}

#[test]
fn rings_with_the_task_stage_when_the_task_has_no_lanes() {
    let before = states_by_id(&[at_stage("T-0001", TaskState::Running, "spec")]);
    let now = [at_stage("T-0001", TaskState::NeedsInput, "spec")];
    let ring = rings(&before, &now, &repos());
    assert_eq!(ring.len(), 1);
    assert_eq!(ring[0].stage.as_deref(), Some("spec"));
}

#[test]
fn names_the_terminal_and_tags_the_note_with_it() {
    let note = Notification {
        title: "Fix it".into(),
        body: "Needs your input at Self check\nT-0001 \u{b7} natamux".into(),
    };
    assert_eq!(
        with_terminal(&note, "17").body,
        "Needs your input at Self check \u{b7} Terminal 17\nT-0001 \u{b7} natamux"
    );
    assert_eq!(note_tag("T-0001", Some("17")), "T-0001#17");
    assert_eq!(tag_target("T-0001#17"), ("T-0001", Some("17")));
    assert_eq!(tag_target("T-0001"), ("T-0001", None));
    assert_eq!(note_tag("T-0001", None), "T-0001");
}

#[test]
fn keeps_the_note_to_two_lines_when_a_name_has_a_line_break() {
    let mut repos = repos();
    repos[0].name = "nata\nmux\r\nweb".into();
    let task = Task {
        id: "T-00\n01".into(),
        ..at_stage("T-0001", TaskState::Done, "spec")
    };
    assert_eq!(
        notification_for(&task, &repos).body,
        "Done\nT-00 01 · nata mux  web"
    );
}

fn ring_list(count: usize) -> Vec<(String, Notification)> {
    (0..count)
        .map(|n| {
            let done = task(&format!("T-000{n}"), TaskState::Done);
            (done.id.clone(), notification_for(&done, &[]))
        })
        .collect()
}

#[test]
fn plays_one_sound_for_a_batch_of_rings_and_none_for_no_ring() {
    assert!(!plays_sound(&ring_list(0)));
    assert!(plays_sound(&ring_list(1)));
    assert!(plays_sound(&ring_list(3)));
}

#[test]
fn shows_no_dock_badge_when_nothing_waits() {
    assert_eq!(badge_label(0), None);
    assert_eq!(badge_label(1).as_deref(), Some("1"));
    assert_eq!(badge_label(42).as_deref(), Some("42"));
}

#[test]
fn asks_for_permission_with_a_note_that_opens_no_task() {
    let note = turned_on();
    assert_eq!(note.title.as_ref(), "Notifications are on");
    assert!(!note.tag.starts_with("T-"));
    assert!(note.actions.is_empty());
}

#[test]
fn lists_tasks_that_became_done_not_cancelled_ones() {
    let before = states_by_id(&[
        task("T-0001", TaskState::Review),
        task("T-0002", TaskState::Running),
        task("T-0003", TaskState::Done),
    ]);
    let now = [
        task("T-0001", TaskState::Done),
        task("T-0002", TaskState::Cancelled),
        task("T-0003", TaskState::Done),
        task("T-0004", TaskState::Done),
    ];
    assert_eq!(ids(&tasks_that_finished(&before, &now)), ["T-0001"]);
}

fn waiting(id: &str, title: &str) -> Task {
    Task {
        title: title.into(),
        ..task(id, TaskState::NeedsInput)
    }
}

fn first() -> Task {
    waiting("T-0001", "Fix the token refresh race in the login flow")
}

#[test]
fn says_nothing_for_the_tasks_that_wait_when_the_page_opens() {
    let mut announcer = NeedsYouAnnouncer::default();
    announcer.update(&[first()], true);
    assert_eq!(announcer.text(), "");
}

#[test]
fn says_nothing_for_the_tasks_that_wait_when_the_task_list_first_loads() {
    let mut announcer = NeedsYouAnnouncer::default();
    announcer.update::<Task>(&[], false);
    announcer.update(&[first()], true);
    assert_eq!(announcer.text(), "");
}

#[test]
fn names_a_task_that_starts_to_wait_politely() {
    let mut announcer = NeedsYouAnnouncer::default();
    announcer.update(&[first()], true);
    announcer.update(&[first(), waiting("T-0002", "Add CSV export")], true);
    assert_eq!(announcer.text(), "Add CSV export needs you");
}

#[test]
fn names_every_task_that_starts_to_wait_at_once() {
    let mut announcer = NeedsYouAnnouncer::default();
    announcer.update(&[first()], true);
    announcer.update(
        &[
            first(),
            waiting("T-0002", "Add CSV export"),
            waiting("T-0003", "Fix login"),
        ],
        true,
    );
    assert_eq!(
        announcer.text(),
        "Add CSV export needs you. Fix login needs you"
    );
}

#[test]
fn says_nothing_new_when_a_task_stops_waiting() {
    let mut announcer = NeedsYouAnnouncer::default();
    announcer.update(&[first(), waiting("T-0002", "Add CSV export")], true);
    announcer.update(&[first()], true);
    assert_eq!(announcer.text(), "");
}

#[test]
fn names_a_task_again_when_it_stops_waiting_and_then_waits_again() {
    let mut announcer = NeedsYouAnnouncer::default();
    let later = waiting("T-0002", "Ship docs");
    let other = waiting("T-0003", "Fix login");
    announcer.update(&[first()], true);
    announcer.update(&[first(), later.clone()], true);
    announcer.update(&[first(), other.clone()], true);
    assert_eq!(announcer.text(), "Fix login needs you");
    announcer.update(&[first(), other, later], true);
    assert_eq!(announcer.text(), "Ship docs needs you");
}

// T-0304: an agent that ends its turn with a report rings, so the user goes to read it.
#[test]
fn rings_once_when_an_agent_ends_its_turn_without_a_question() {
    let one = with_lanes(
        TaskState::Running,
        serde_json::json!({ "implement": "running" }),
    );
    let two = with_lanes(TaskState::Idle, serde_json::json!({ "implement": "idle" }));
    let ring = rings(&states_by_id(&[one]), std::slice::from_ref(&two), &repos());
    assert_eq!(ring.len(), 1);
    assert_eq!(ring[0].stage.as_deref(), Some("implement"));
    assert_eq!(
        ring[0].note.body,
        "Finished its turn at Implement\nT-0001 \u{b7} natamux"
    );
    assert!(rings(&states_by_id(std::slice::from_ref(&two)), &[two], &repos()).is_empty());
}

#[test]
fn rings_for_an_idle_task_with_no_lanes_but_not_for_one_seen_first() {
    let before = states_by_id(&[at_stage("T-0001", TaskState::Running, "spec")]);
    let now = [
        at_stage("T-0001", TaskState::Idle, "spec"),
        at_stage("T-0002", TaskState::Idle, "spec"),
    ];
    let ring = rings(&before, &now, &repos());
    assert_eq!(ring.len(), 1);
    assert_eq!(ring[0].task_id, "T-0001");
    assert_eq!(
        ring[0].note.body,
        "Finished its turn at Spec\nT-0001 \u{b7} natamux"
    );
}

#[test]
fn an_idle_task_does_not_count_as_needing_the_user() {
    let before = states_by_id(&[task("T-0001", TaskState::Running)]);
    let now = [task("T-0001", TaskState::Idle)];
    assert!(tasks_that_started_waiting(&before, &now).is_empty());
    assert!(!needs_me(TaskState::Idle));
}

// An idle task whose report was not read yet keeps a count on the Dock until it is opened.
#[test]
fn counts_idle_tasks_not_seen_since_their_turn_ended() {
    let seen = vec![
        ("T-0001".to_string(), TaskState::Running),
        ("T-0002".to_string(), TaskState::Idle),
        ("T-0003".to_string(), TaskState::Running),
    ];
    let tasks = [
        task("T-0001", TaskState::Idle),
        task("T-0002", TaskState::Idle),
        task("T-0003", TaskState::NeedsInput),
        task("T-0004", TaskState::Idle),
    ];
    assert_eq!(unread_turn_ends(&tasks, &seen), 1);
}

#[test]
fn reads_a_lane_state_like_serde_does() {
    let lanes = serde_json::json!({
        "a": "needs-input", "b": "idle", "c": "from-the-future", "d": 7, "e": "done"
    });
    for (stage, lane) in lanes.as_object().into_iter().flatten() {
        let old = serde_json::from_value::<TaskState>(lane.clone()).ok();
        assert_eq!(lane_state(lane), old, "{stage}");
    }
}

#[test]
fn a_look_at_one_changed_task_rings_as_a_look_at_the_whole_list() {
    let lanes = |state: TaskState, lanes: serde_json::Value| Task {
        id: "T-0002".into(),
        ..with_lanes(state, lanes)
    };
    let before = [
        at_stage("T-0001", TaskState::Running, "spec"),
        lanes(
            TaskState::NeedsInput,
            serde_json::json!({ "implement": "needs-input", "self-check": "running" }),
        ),
        at_stage("T-0003", TaskState::Review, "plan"),
    ];
    // Each change of one task: a new wait, a second terminal that waits, a turn end, done, a
    // task seen for the first time, and no change at all.
    let changes = [
        at_stage("T-0001", TaskState::NeedsInput, "spec"),
        lanes(
            TaskState::NeedsInput,
            serde_json::json!({ "implement": "needs-input", "self-check": "idle" }),
        ),
        lanes(
            TaskState::NeedsInput,
            serde_json::json!({ "implement": "needs-input", "self-check": "review" }),
        ),
        at_stage("T-0003", TaskState::Done, "plan"),
        at_stage("T-0001", TaskState::Idle, "spec"),
        at_stage("T-0004", TaskState::Failed, "spec"),
        at_stage("T-0003", TaskState::Review, "plan"),
    ];
    let mut rang = 0;
    for changed in changes {
        let mut now = before.to_vec();
        match now.iter_mut().find(|task| task.id == changed.id) {
            Some(held) => *held = changed.clone(),
            None => now.push(changed.clone()),
        }
        let whole = rings(&states_by_id(&before), &now, &repos());
        let mut previous = states_by_id(&before);
        let was = look_at_one(&mut previous, &changed);
        let one = rings(&was, std::slice::from_ref(&changed), &repos());
        assert_eq!(one, whole, "{} {:?}", changed.id, changed.state);
        assert_eq!(previous, states_by_id(&now), "{}", changed.id);
        rang += one.len();
    }
    assert_eq!(rang, 5);
}

// T-0390: a turn that background work started.
fn with_result(task: Task, at: &str) -> Task {
    Task {
        background_result_at: Some(at.into()),
        ..task
    }
}

#[test]
fn rings_a_background_result_only_when_asked_to() {
    let before = states_by_id(&[at_stage("T-0001", TaskState::Running, "implement")]);
    let now = [with_result(
        at_stage("T-0001", TaskState::Running, "implement"),
        "2026-11-26T09:00:00.000Z",
    )];

    assert!(rings_with(&before, &now, &repos(), false).is_empty());
    let ring = rings_with(&before, &now, &repos(), true);
    assert_eq!(ring.len(), 1);
    assert_eq!(ring[0].stage.as_deref(), Some("implement"));
    assert!(ring[0].note.body.starts_with("New background result at "));
    assert!(rings_with(&states_by_id(&now), &now, &repos(), true).is_empty());
}

#[test]
fn a_turn_end_of_a_loop_rings_only_as_a_background_result() {
    let before = states_by_id(&[at_stage("T-0001", TaskState::Running, "implement")]);
    let idle = at_stage("T-0001", TaskState::Idle, "implement");
    let looped = [with_result(idle.clone(), "2026-11-26T09:00:00.000Z")];

    assert!(rings_with(&before, &looped, &repos(), false).is_empty());
    assert_eq!(rings_with(&before, &looped, &repos(), true).len(), 1);
    // A turn end the user started still rings as before.
    assert_eq!(rings_with(&before, &[idle], &repos(), false).len(), 1);
}

#[test]
fn counts_each_task_with_news_once() {
    let at = "2026-11-26T09:00:00.000Z";
    let tasks = [
        with_result(task("T-0001", TaskState::Idle), at),
        with_result(task("T-0002", TaskState::Running), at),
        task("T-0003", TaskState::Running),
    ];
    let seen = vec![
        ("T-0001".to_owned(), TaskState::Running),
        ("T-0002".to_owned(), TaskState::Running),
        ("T-0003".to_owned(), TaskState::Running),
        // Only the first entry of an id counts. T-0001 counts through its result anyway.
        ("T-0001".to_owned(), TaskState::Idle),
    ];
    let results: Vec<(String, String)> = ["T-0001", "T-0002", "T-0003"]
        .iter()
        .map(|id| (id.to_string(), String::new()))
        // The first T-0002 entry decides: an unseen result, though the later one matches.
        .chain([("T-0002".to_string(), at.to_string())])
        .collect();

    assert_eq!(unread_count(&tasks, &seen, &results), 2);
}
