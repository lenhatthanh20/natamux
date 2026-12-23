use super::*;

#[test]
fn details_view_for_shows_progress_in_a_workspace_and_the_task_beside_the_list() {
    assert_eq!(details_view_for(None, true), DetailsView::Progress);
    assert_eq!(details_view_for(None, false), DetailsView::Details);
    assert_eq!(
        details_view_for(Some(DetailsView::Files), true),
        DetailsView::Files
    );
}

#[test]
fn with_tab_remembers_the_last_tab_of_each_workspace() {
    let first = with_tab(&[], "T-0001", WorkspaceTab::Changes);
    let both = with_tab(&first, "T-0002", WorkspaceTab::Docs);
    assert_eq!(
        both,
        vec![
            ("T-0001".to_owned(), WorkspaceTab::Changes),
            ("T-0002".to_owned(), WorkspaceTab::Docs)
        ]
    );
    let again = with_tab(&first, "T-0001", WorkspaceTab::Terminal);
    assert_eq!(again, vec![("T-0001".to_owned(), WorkspaceTab::Terminal)]);
}

fn seen(entries: &[(&str, TaskState)]) -> Entries<TaskState> {
    entries
        .iter()
        .map(|&(id, state)| (id.to_owned(), state))
        .collect()
}

#[test]
fn counts_a_task_as_unseen_only_when_its_state_differs_from_the_recorded_one() {
    let recorded = seen(&[("T-0001", TaskState::Running)]);
    assert!(is_unseen(&recorded, "T-0001", TaskState::Review));
    assert!(!is_unseen(&recorded, "T-0001", TaskState::Running));
}

#[test]
fn does_not_mark_a_task_that_was_never_recorded() {
    assert!(!is_unseen(&[], "T-0001", TaskState::Review));
}

#[test]
fn records_a_baseline_without_changing_what_was_recorded() {
    let next = with_seen(
        &seen(&[("T-0001", TaskState::Running)]),
        &[("T-0001", TaskState::Review), ("T-0002", TaskState::Ready)],
        false,
    );
    assert_eq!(
        next,
        seen(&[("T-0001", TaskState::Running), ("T-0002", TaskState::Ready)])
    );
}

#[test]
fn overwrites_the_record_when_the_user_looked_at_the_task() {
    let next = with_seen(
        &seen(&[("T-0001", TaskState::Running)]),
        &[("T-0001", TaskState::Review)],
        true,
    );
    assert_eq!(next, seen(&[("T-0001", TaskState::Review)]));
}

#[test]
fn with_seen_overwrite_with_the_same_state_still_moves_the_entry_to_the_end() {
    let seen = vec![
        ("T-1".to_owned(), TaskState::Idle),
        ("T-2".to_owned(), TaskState::Idle),
    ];
    let same_last = with_seen(&seen, &[("T-2", TaskState::Idle)], true);
    assert_eq!(same_last, seen);
    let same_first = with_seen(&seen, &[("T-1", TaskState::Idle)], true);
    assert_eq!(same_first[1].0, "T-1");
}

#[test]
fn with_seen_keeps_the_newest_1000() {
    let tasks: Vec<(String, TaskState)> = (0..1005)
        .map(|index| (format!("T-{index}"), TaskState::Ready))
        .collect();
    let refs: Vec<(&str, TaskState)> = tasks
        .iter()
        .map(|(id, state)| (id.as_str(), *state))
        .collect();
    let next = with_seen(&[], &refs, false);
    assert_eq!(next.len(), 1000);
    assert!(find(&next, "T-4").is_none());
    assert!(find(&next, "T-1004").is_some());
}

fn task(id: &str, state: TaskState, workspace: bool) -> Task {
    Task {
        id: id.into(),
        state,
        workspace: workspace.then(|| format!("/work/{id}")),
        ..Task::default()
    }
}

#[test]
fn the_open_task_is_seen_again_when_it_changes() {
    let seen = vec![("T-0001".to_owned(), TaskState::Running)];
    let tasks = [task("T-0001", TaskState::Review, true)];
    let next = seen_after_list(&seen, &tasks, Some("T-0001"));
    assert!(!is_unseen(&next, "T-0001", TaskState::Review));
    // Not open: the change shows as unseen.
    let next = seen_after_list(&seen, &tasks, None);
    assert!(is_unseen(&next, "T-0001", TaskState::Review));
}

#[test]
fn the_baseline_records_only_tasks_with_a_workspace() {
    let tasks = [
        task("T-0001", TaskState::Draft, false),
        task("T-0002", TaskState::Running, true),
    ];
    let next = seen_after_list(&[], &tasks, None);
    assert_eq!(next, vec![("T-0002".to_owned(), TaskState::Running)]);
    // The backlog task gets a workspace and runs: it starts out seen.
    let running = [task("T-0001", TaskState::Running, true)];
    let next = seen_after_list(&next, &running, None);
    assert!(!is_unseen(&next, "T-0001", TaskState::Running));
}

// A task seen idle runs again while not open: its next turn end must show as unseen.
#[test]
fn a_task_that_runs_again_shows_its_next_turn_end_as_unseen() {
    let seen = vec![("T-0001".to_owned(), TaskState::Idle)];
    let next = seen_after_list(&seen, &[task("T-0001", TaskState::Running, true)], None);
    assert!(!is_unseen(&next, "T-0001", TaskState::Running));
    let next = seen_after_list(&next, &[task("T-0001", TaskState::Idle, true)], None);
    assert!(is_unseen(&next, "T-0001", TaskState::Idle));
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn puts_the_newest_first_and_lists_each_workspace_once() {
    assert_eq!(
        with_recent(&ids(&["T-0002", "T-0001"]), "T-0001"),
        ids(&["T-0001", "T-0002"])
    );
    assert_eq!(with_recent(&[], "T-0003"), ids(&["T-0003"]));
}

#[test]
fn keeps_the_newest_20() {
    let mut recent: Vec<String> = Vec::new();
    for index in 0..25 {
        recent = with_recent(&recent, &format!("T-{index}"));
    }
    assert_eq!(recent.len(), 20);
    assert_eq!(recent[0], "T-24");
    assert!(!recent.contains(&"T-0".to_owned()));
}

#[test]
fn opening_another_task_asks_for_its_first_agent_terminal() {
    let pending = ShellRequest {
        task_id: "T-1".into(),
        name: Some("5".into()),
        focus: true,
    };
    let other = request_on_open(Some("T-1"), Some(&pending), "T-2");
    assert_eq!(
        other,
        Some(ShellRequest {
            task_id: "T-2".into(),
            name: None,
            focus: true,
        })
    );
    assert_eq!(
        request_on_open(None, None, "T-2").map(|request| request.name),
        Some(None)
    );
}

#[test]
fn opening_the_same_task_again_keeps_its_request() {
    let pending = ShellRequest {
        task_id: "T-1".into(),
        name: Some("5".into()),
        focus: true,
    };
    assert_eq!(
        request_on_open(Some("T-1"), Some(&pending), "T-1"),
        Some(pending)
    );
    assert_eq!(request_on_open(Some("T-1"), None, "T-1"), None);
}

#[test]
fn toggle_pin_pins_and_unpins() {
    let pinned = toggle_pin(&ids(&["T-0001"]), "T-0002");
    assert_eq!(pinned, ids(&["T-0001", "T-0002"]));
    assert_eq!(toggle_pin(&pinned, "T-0001"), ids(&["T-0002"]));
}

#[test]
fn parse_pinned_keeps_strings_and_drops_the_rest() {
    assert_eq!(
        parse_pinned(Some(r#"["T-1", 2, "T-3"]"#)),
        ids(&["T-1", "T-3"])
    );
    assert!(parse_pinned(Some(r#"{"a":1}"#)).is_empty());
    assert!(parse_pinned(Some("not json")).is_empty());
    assert!(parse_pinned(None).is_empty());
}

#[test]
fn with_maximized_adds_a_task_once_removes_it_and_drops_the_oldest() {
    let one = with_maximized(&[], "T-1", true);
    assert_eq!(one, ids(&["T-1"]));
    assert_eq!(with_maximized(&one, "T-1", true), ids(&["T-1"]));
    assert!(with_maximized(&one, "T-1", false).is_empty());
    assert!(with_maximized(&[], "T-1", false).is_empty());
    let full: Vec<String> = (0..MAX_REMEMBERED_DETAILS)
        .map(|n| format!("T-{n}"))
        .collect();
    let next = with_maximized(&full, "T-new", true);
    assert_eq!(next.len(), MAX_REMEMBERED_DETAILS);
    assert_eq!(next.first().map(String::as_str), Some("T-1"));
    assert_eq!(next.last().map(String::as_str), Some("T-new"));
}

#[test]
fn view_json_keeps_the_maximized_tasks() {
    use crate::app::view_state::ViewState;
    let mut view = ViewState::default();
    assert!(!view.is_maximized("T-1"));
    view.set_maximized("T-1", true);
    let back = ViewState::parse(&view.to_json());
    assert!(back.is_maximized("T-1"));
    assert_eq!(back.maximized, ids(&["T-1"]));
    let bad = ViewState::parse(r#"{"maximized": {"T-1": true}}"#);
    assert!(bad.maximized.is_empty());
    assert!(ViewState::parse("{}").maximized.is_empty());
    let many: Vec<String> = (0..=MAX_REMEMBERED_DETAILS)
        .map(|n| format!("T-{n}"))
        .collect();
    let text = serde_json::json!({ "maximized": many }).to_string();
    let capped = ViewState::parse(&text).maximized;
    assert_eq!(capped.len(), MAX_REMEMBERED_DETAILS);
    assert_eq!(capped.first().map(String::as_str), Some("T-1"));
}

// T-0304: a maximized task opens on the terminal looked at last, also after a restart.
#[test]
fn view_json_keeps_the_terminal_each_task_showed_last() {
    use crate::app::view_state::ViewState;
    let mut view = ViewState::default();
    assert_eq!(view.terminal_of("T-1"), None);
    view.remember_terminal("T-1", "8");
    view.remember_terminal("T-2", "3");
    view.remember_terminal("T-1", "9");
    let back = ViewState::parse(&view.to_json());
    assert_eq!(back.terminal_of("T-1"), Some("9"));
    assert_eq!(back.terminal_of("T-2"), Some("3"));
    let newest = back.terminals.last().map(|(id, _)| id.as_str());
    assert_eq!(newest, Some("T-1"));
    let bad = ViewState::parse(r#"{"terminals": {"T-1": 9, "T-2": "2"}}"#);
    assert_eq!(bad.terminal_of("T-1"), None);
    assert_eq!(bad.terminal_of("T-2"), Some("2"));
}

/// `with_seen` as it was before T-0438: a scan and a copy of the list per task.
fn old_with_seen(
    current: &[(String, TaskState)],
    tasks: &[(&str, TaskState)],
    overwrite: bool,
) -> Entries<TaskState> {
    let mut next = current.to_vec();
    for &(id, state) in tasks {
        let recorded = find(&next, id);
        let in_place = recorded == Some(&state) && next.last().is_some_and(|(last, _)| last == id);
        if !in_place && (overwrite || recorded.is_none()) {
            next = with_entry(&next, id, state, MAX_REMEMBERED_SEEN);
        }
    }
    next
}

/// `seen_after_list` as it was before T-0438.
fn old_seen_after_list(
    current: &[(String, TaskState)],
    tasks: &[Task],
    open: Option<&str>,
) -> Entries<TaskState> {
    let baseline: Vec<(&str, TaskState)> = tasks
        .iter()
        .filter(|task| task.workspace.is_some())
        .map(|task| (task.id.as_str(), task.state))
        .collect();
    let next = old_with_seen(current, &baseline, false);
    let running: Vec<(&str, TaskState)> = baseline
        .iter()
        .filter(|&&(id, state)| {
            state == TaskState::Running && find(&next, id).is_some_and(|seen| *seen != state)
        })
        .copied()
        .collect();
    let next = old_with_seen(&next, &running, true);
    match open.and_then(|id| tasks.iter().find(|task| task.id == id)) {
        Some(task) => old_with_seen(&next, &[(task.id.as_str(), task.state)], true),
        None => next,
    }
}

/// A small random source, so a failed run can be run again from its seed.
fn roll(seed: &mut u64, sides: usize) -> usize {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed % sides as u64) as usize
}

#[test]
fn the_one_pass_seen_states_equal_the_old_scan_also_past_the_limit_and_with_twice_an_id() {
    let states = [TaskState::Running, TaskState::Review, TaskState::Idle];
    for round in 1..=8_u64 {
        let mut seed = round.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let size = [5, 900, 1_100][roll(&mut seed, 3)];
        let mut current: Entries<TaskState> = (0..size)
            .map(|index| {
                let id = format!("T-{}", roll(&mut seed, 2_000) + index % 2);
                (id, states[index % 3])
            })
            .collect();
        // A file may hold an id twice.
        if let Some(first) = current.first().cloned() {
            current.push(first);
        }
        let tasks: Vec<Task> = (0..roll(&mut seed, 1_300))
            .map(|index| {
                let state = states[roll(&mut seed, 3)];
                task(
                    &format!("T-{}", roll(&mut seed, 3_000)),
                    state,
                    index % 7 != 0,
                )
            })
            .collect();
        let open = tasks.get(roll(&mut seed, 10)).map(|task| task.id.clone());
        assert_eq!(
            seen_after_list(&current, &tasks, open.as_deref()),
            old_seen_after_list(&current, &tasks, open.as_deref()),
            "round {round}"
        );
        let pairs: Vec<(&str, TaskState)> = tasks
            .iter()
            .map(|task| (task.id.as_str(), task.state))
            .collect();
        for overwrite in [false, true] {
            assert_eq!(
                with_seen(&current, &pairs, overwrite),
                old_with_seen(&current, &pairs, overwrite),
                "round {round}, overwrite {overwrite}"
            );
        }
    }
}
