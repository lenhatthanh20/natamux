use natamux_proto::stages::catalog::full_pipeline;
use natamux_proto::stages::progress::{StageStatus, stage_progress};
use natamux_proto::tasks::task::PullRequestStatus;
use serde_json::{Map, json};

use super::*;

const NOW: i64 = 1_791_540_000_000;

fn task(id: &str, updated_at: &str) -> Task {
    Task {
        id: id.into(),
        state: TaskState::Running,
        stage: "context".into(),
        stages: vec![json!("context"), json!("spec")],
        updated_at: updated_at.into(),
        ..Task::default()
    }
}

fn ids(rows: &[Task]) -> Vec<&str> {
    rows.iter().map(|row| row.id.as_str()).collect()
}

fn full_pipelines() -> BTreeMap<String, Vec<Step>> {
    BTreeMap::from([(DEFAULT_REPO_ID.to_owned(), full_pipeline())])
}

#[test]
fn keeps_the_order_of_the_tasks_within_equal_rows_whatever_their_updated_at_says() {
    let tasks = [
        task("a", "2026-10-09T09:59:00Z"),
        task("b", "2026-10-09T09:59:30Z"),
        task("c", "2026-10-09T09:59:10Z"),
    ];
    let sections = board_sections(&tasks, &[], &full_pipelines(), NOW);
    assert_eq!(ids(&sections[0].open), ["a", "b", "c"]);
}

#[test]
fn still_shows_the_tasks_while_the_settings_are_not_loaded() {
    let tasks = [task("a", "2026-10-09T09:59:00Z")];
    let sections = board_sections(&tasks, &[], &BTreeMap::new(), NOW);
    assert_eq!(sections[0].open.len(), 1);
    assert_eq!(sections[0].title, DEFAULT_REPO_ID);
    let steps: Vec<&str> = sections[0].steps.iter().map(Step::id).collect();
    assert_eq!(steps, ["context", "spec"]);
}

#[test]
fn takes_the_tasks_made_with_the_stages_that_are_on_as_the_current_pipeline() {
    let mut pipeline = full_pipeline();
    for step in &mut pipeline {
        if let Step::Stage(stage) = step
            && stage.id == "plan"
        {
            stage.enabled = Some(false);
        }
    }
    let mut made = task("a", "2026-10-09T09:59:00Z");
    made.stages = step_refs_of(&active_steps(&pipeline))
        .iter()
        .filter_map(|reference| serde_json::to_value(reference).ok())
        .collect();
    let pipelines = BTreeMap::from([(DEFAULT_REPO_ID.to_owned(), pipeline)]);
    let sections = board_sections(&[made], &[], &pipelines, NOW);
    let titles: Vec<&str> = sections.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, [DEFAULT_REPO_ID]);
    assert!(sections[0].steps.iter().all(|step| step.id() != "plan"));
}

#[test]
fn shows_nothing_when_there_are_no_projects_and_no_tasks() {
    let none: [Task; 0] = [];
    assert!(board_sections(&none, &[], &BTreeMap::new(), NOW).is_empty());
}

fn branched() -> Task {
    let mut task = task("T-0001", "2026-10-09T09:59:00Z");
    task.stage = "implement".into();
    task.stages = vec![
        json!("plan"),
        json!({"id": "after-plan", "paths": [
            {"id": "small", "stages": ["implement", "testing"]},
            {"id": "big", "stages": ["agent-review"]}]}),
        json!("release"),
    ];
    task.paths = Map::from_iter([("after-plan".to_owned(), json!("small"))]);
    task
}

#[test]
fn counts_a_task_in_the_column_of_its_own_path_only_and_marks_the_other_path_not_taken() {
    let task = branched();
    let sections = board_sections(std::slice::from_ref(&task), &[], &BTreeMap::new(), NOW);
    let steps = &sections[0].steps;
    let columns = stage_columns(steps, &sections[0].open);
    let here = |id: &str| columns.iter().find(|c| c.stage_id == id).map(|c| c.here);
    assert_eq!(here("implement"), Some(1));
    assert_eq!(here("agent-review"), Some(0));
    let progress = stage_progress(&task, &[], steps);
    let review = progress.iter().find(|entry| entry.stage == "agent-review");
    assert_eq!(
        review.map(|entry| entry.status),
        Some(StageStatus::NotTaken)
    );
}

fn group_task(lane: TaskState) -> Task {
    let mut task = task("T-0002", "2026-10-09T09:59:00Z");
    task.stage = "build".into();
    task.state = TaskState::Review;
    task.stages = vec![json!({"id": "build", "parallel": ["test-spec", "implement"]})];
    task.lanes = Map::from_iter([
        ("test-spec".to_owned(), json!("done")),
        ("implement".to_owned(), json!(lane)),
    ]);
    task
}

#[test]
fn counts_a_group_stage_until_its_lane_is_done() {
    let task = group_task(TaskState::Review);
    let steps = resolve_steps(&steps_of(&task), &[]);
    let columns = stage_columns(&steps, &[task]);
    let column = |id: &str| columns.iter().find(|c| c.stage_id == id).cloned();
    let test_spec = column("test-spec").map(|c| (c.here, c.waiting));
    let implement = column("implement").map(|c| (c.here, c.waiting));
    assert_eq!(test_spec, Some((0, 0)));
    assert_eq!(implement, Some((1, 1)));
}

#[test]
fn counts_the_tasks_that_wait_for_the_user_in_a_plain_stage() {
    let mut waiting = task("a", "2026-10-09T09:59:00Z");
    waiting.state = TaskState::NeedsInput;
    let working = task("b", "2026-10-09T09:59:00Z");
    let steps = resolve_steps(&steps_of(&waiting), &[]);
    let columns = stage_columns(&steps, &[waiting, working]);
    assert_eq!((columns[0].here, columns[0].waiting), (2, 1));
    assert_eq!((columns[1].here, columns[1].waiting), (0, 0));
}

#[test]
fn sorts_waiting_tasks_first_then_the_furthest_stage() {
    let mut late = task("late", "2026-10-09T09:59:00Z");
    late.stage = "spec".into();
    let early = task("early", "2026-10-09T09:59:00Z");
    let mut waiting = task("waiting", "2026-10-09T09:59:00Z");
    waiting.state = TaskState::Review;
    let steps = resolve_steps(&steps_of(&late), &[]);
    let rows = sort_rows(&[early, late, waiting], &steps, NOW);
    assert_eq!(ids(&rows), ["waiting", "late", "early"]);
}

#[test]
fn puts_a_quiet_task_with_the_waiting_ones() {
    let mut quiet = task("quiet", "2026-10-09T09:00:00Z");
    quiet.stage = "context".into();
    let mut ahead = task("ahead", "2026-10-09T09:59:30Z");
    ahead.stage = "spec".into();
    let now = natamux_ms("2026-10-09T10:00:00Z");
    let steps = resolve_steps(&steps_of(&quiet), &[]);
    assert_eq!(
        ids(&sort_rows(&[ahead, quiet], &steps, now)),
        ["quiet", "ahead"]
    );
}

fn natamux_ms(iso: &str) -> i64 {
    crate::tasks::task_time::parse_iso_ms(iso).unwrap_or_default()
}

#[test]
fn leaves_cancelled_tasks_out_and_splits_done_ones() {
    let mut done = task("done", "2026-10-09T09:59:00Z");
    done.state = TaskState::Done;
    let mut cancelled = task("cancelled", "2026-10-09T09:59:00Z");
    cancelled.state = TaskState::Cancelled;
    let open = task("open", "2026-10-09T09:59:00Z");
    let sections = board_sections(&[done, cancelled, open], &[], &BTreeMap::new(), NOW);
    assert_eq!(ids(&sections[0].open), ["open"]);
    assert_eq!(ids(&sections[0].done), ["done"]);
}

#[test]
fn makes_an_earlier_pipeline_section_for_tasks_with_other_stages() {
    let current = full_pipeline();
    let mut fresh = task("fresh", "2026-10-09T09:59:00Z");
    fresh.stages = step_refs_of(&active_steps(&current))
        .iter()
        .filter_map(|reference| serde_json::to_value(reference).ok())
        .collect();
    let old = task("old", "2026-10-09T09:59:00Z");
    let repos = [RepoRef {
        id: DEFAULT_REPO_ID.into(),
        name: "Natamux".into(),
    }];
    let sections = board_sections(&[old, fresh], &repos, &full_pipelines(), NOW);
    let titles: Vec<&str> = sections.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, ["Natamux", "Natamux, earlier pipeline"]);
    assert_eq!(ids(&sections[0].open), ["fresh"]);
}

#[test]
fn keys_the_sets_by_the_stages_a_task_carries() {
    let a = task("a", "x");
    let mut b = task("b", "x");
    assert_eq!(steps_key(&a), steps_key(&b));
    b.stages.push(json!("release"));
    assert_ne!(steps_key(&a), steps_key(&b));
}

#[test]
fn groups_many_tasks_by_their_stages_in_the_order_the_sets_first_show() {
    let with = |id: &str, extra: &str| {
        let mut made = task(id, "x");
        made.stages.push(json!(extra));
        made
    };
    let tasks = [
        with("a", "plan"),
        with("b", "release"),
        with("c", "plan"),
        with("d", "release"),
        with("e", "plan"),
    ];
    let sections = board_sections(&tasks, &[], &BTreeMap::new(), NOW);
    assert_eq!(sections.len(), 2);
    assert_eq!(ids(&sections[0].open), ["a", "c", "e"]);
    assert_eq!(ids(&sections[1].open), ["b", "d"]);
    assert_eq!(sections[1].title, "default, earlier pipeline");
}

#[test]
fn labels_the_next_button_by_state() {
    assert_eq!(next_label(TaskState::NeedsInput), Some("Answer"));
    assert_eq!(next_label(TaskState::Review), Some("Review"));
    assert_eq!(next_label(TaskState::Failed), Some("Open"));
    assert_eq!(next_label(TaskState::Blocked), Some("Open"));
    assert_eq!(next_label(TaskState::Running), None);
}

#[test]
fn shows_the_button_when_the_task_waits_and_the_activity_when_it_works() {
    let mut waiting = task("a", "2026-10-09T09:59:30Z");
    waiting.state = TaskState::NeedsInput;
    let running = task("b", "2026-10-09T09:59:30Z");
    let now = natamux_ms("2026-10-09T10:00:00Z");
    assert_eq!(next_button(&waiting, now), Some("Answer"));
    assert_eq!(next_button(&running, now), None);
    assert_eq!(next_text(&running, Some("Editing x.rs")), "Editing x.rs");
    assert_eq!(next_text(&running, None), "Working");
    assert_eq!(next_text(&waiting, Some("x")), "");
}

#[test]
fn offers_to_open_a_task_at_rest_whose_pull_request_needs_the_user() {
    let mut idle = task("a", "2026-10-09T09:59:30Z");
    idle.state = TaskState::Idle;
    let now = natamux_ms("2026-10-09T10:00:00Z");
    assert_eq!(next_button(&idle, now), None);
    idle.pr = Some("https://github.com/o/r/pull/12".into());
    idle.pr_status = Some(PullRequestStatus {
        state: "open".into(),
        checks: "failing".into(),
        ..PullRequestStatus::default()
    });
    assert_eq!(next_button(&idle, now), Some("Open"));
}

#[test]
fn draws_no_line_between_the_stages_of_a_group_or_of_two_paths() {
    let task = group_task(TaskState::Running);
    let steps = resolve_steps(&steps_of(&task), &[]);
    let progress = stage_progress(&task, &[], &steps);
    let links = cell_links(&progress);
    assert_eq!(links[0].1, LinkKind::Hidden);
    assert_eq!(links[1].0, LinkKind::Hidden);

    let branched = branched();
    let steps = resolve_steps(&steps_of(&branched), &[]);
    let progress = stage_progress(&branched, &[], &steps);
    let at = |id: &str| progress.iter().position(|entry| entry.stage == id);
    let links = cell_links(&progress);
    let (testing, review) = (at("testing"), at("agent-review"));
    assert!(testing.is_some() && review.is_some());
    assert_eq!(links[testing.unwrap_or(0)].1, LinkKind::Hidden);
    assert_eq!(links[review.unwrap_or(0)].0, LinkKind::Hidden);
}

#[test]
fn a_section_of_shared_tasks_holds_the_tasks_it_was_given_not_copies() {
    let mut done = task("done", "2026-10-09T09:00:00Z");
    done.state = TaskState::Done;
    let shared = [task("open", "2026-10-09T09:00:00Z"), done].map(Arc::new);
    let sections = board_sections(&shared, &[], &BTreeMap::new(), NOW);
    assert_eq!(sections.len(), 1);
    assert!(Arc::ptr_eq(&sections[0].open[0], &shared[0]));
    assert!(Arc::ptr_eq(&sections[0].done[0], &shared[1]));
}

#[test]
fn the_board_memo_keeps_its_sections_until_an_input_changes() {
    let tasks = [
        task("a", "2026-10-09T09:00:00Z"),
        task("b", "2026-10-09T09:00:00Z"),
    ]
    .map(Arc::new);
    let early = Attention::from(0);
    let mut memo = BoardMemo::default();
    let first = memo.sections(&tasks, &[], full_pipelines(), early);
    let made: Vec<Section> = first.iter().map(|(section, _)| section.clone()).collect();
    assert_eq!(made, board_sections(&tasks, &[], &full_pipelines(), early));
    for (section, columns) in first.iter() {
        assert_eq!(*columns, stage_columns(&section.steps, &section.open));
    }
    // A later clock that turns no task quiet: the same sections, not made again.
    let again = memo.sections(&tasks, &[], full_pipelines(), Attention::from(1));
    assert!(Rc::ptr_eq(&first, &again));
    // A new pointer for a task, though its text is the same.
    let copied = [Arc::new((*tasks[0]).clone()), Arc::clone(&tasks[1])];
    let moved = memo.sections(&copied, &[], full_pipelines(), early);
    assert!(!Rc::ptr_eq(&first, &moved));
    // Other pipelines.
    let unread = memo.sections(&copied, &[], BTreeMap::new(), early);
    assert!(!Rc::ptr_eq(&moved, &unread));
    // A task that turns quiet.
    let quiet = memo.sections(&copied, &[], BTreeMap::new(), Attention::from(i64::MAX));
    assert!(!Rc::ptr_eq(&unread, &quiet));
}

fn section_of(key: &str, open: usize, done: usize) -> Section<Task> {
    let made = |prefix: &str, count: usize| -> Vec<Task> {
        (0..count)
            .map(|at| task(&format!("{prefix}{at}"), "2026-10-09T09:00:00Z"))
            .collect()
    };
    Section {
        key: key.into(),
        title: key.into(),
        steps: Vec::new(),
        open: made("open", open),
        done: made("done", done),
    }
}

#[test]
fn the_list_has_a_title_a_head_the_rows_and_the_disclosure_of_each_section() {
    use BoardItem::{Alert, Disclosure, Head, Row, Title};
    let sections = [section_of("a", 2, 1), section_of("b", 1, 0)];
    assert_eq!(
        board_items(&sections, &BTreeSet::new(), true),
        [
            Alert,
            Title(0),
            Head(0),
            Row(0, 0),
            Row(0, 1),
            Disclosure(0),
            Title(1),
            Head(1),
            Row(1, 0),
        ]
    );
    // The done tasks of an expanded section are rows after the open ones.
    let expanded = BTreeSet::from(["a".to_owned()]);
    let items = board_items(&sections, &expanded, false);
    assert_eq!(
        &items[..5],
        [Title(0), Head(0), Row(0, 0), Row(0, 1), Row(0, 2)]
    );
    assert_eq!(items[5], Disclosure(0));
    let ids: Vec<&str> = (0..4)
        .filter_map(|row| sections[0].row(row))
        .map(|task| task.id.as_str())
        .collect();
    assert_eq!(ids, ["open0", "open1", "done0"]);
    assert!(!Alert.in_box() && !Title(0).in_box());
    assert!(Head(0).in_box() && Row(0, 0).in_box() && Disclosure(0).in_box());
}

#[test]
fn a_row_builds_only_the_stage_cells_in_view() {
    // They fit: all of them, as they grow.
    assert_eq!(cell_range(5, 72., 0., 400.), 0..5);
    assert_eq!(cell_range(100, 72., 0., 720.), 0..10);
    // A cell cut at either edge is built too.
    assert_eq!(cell_range(100, 72., 100., 720.), 1..12);
    // Scrolled past the end, as before a clamp: from the clamped start to the end.
    assert_eq!(cell_range(100, 72., 10_000., 720.), 90..100);
    // The view grew at the end: the clamp moves the start left, and those cells are built.
    assert_eq!(cell_range(100, 72., 6_480., 1_000.), 86..100);
}
