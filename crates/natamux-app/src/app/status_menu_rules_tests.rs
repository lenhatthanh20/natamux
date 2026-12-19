use super::*;

/// 2026-12-19T12:05:00Z: a task running with no change for 10 minutes is quiet.
const NOW: i64 = 1_797_681_900_000;

fn task(id: &str, state: TaskState, updated_at: &str) -> Arc<Task> {
    Arc::new(Task {
        id: id.into(),
        title: format!("Title of {id}"),
        state,
        stage: "implement".into(),
        workspace: Some(format!("/w/{id}")),
        updated_at: updated_at.into(),
        ..Task::default()
    })
}

fn model(tasks: &[Arc<Task>], seen: &[(String, TaskState)]) -> MenuModel {
    menu_model(tasks, Attention::from(NOW), seen, &[], |state| {
        u32::from(state == TaskState::NeedsInput) + 1
    })
}

fn ids(section: &MenuSection) -> Vec<&str> {
    section.rows.iter().map(|row| row.id.as_str()).collect()
}

#[test]
fn groups_needs_you_running_and_unseen_in_order() {
    let tasks = [
        task("T-1", TaskState::Running, "2026-12-19T12:01:00.000Z"),
        task("T-2", TaskState::NeedsInput, "2026-12-19T09:00:00.000Z"),
        task("T-3", TaskState::Failed, "2026-12-19T08:00:00.000Z"),
        task("T-4", TaskState::Running, "2026-12-19T12:02:00.000Z"),
        task("T-5", TaskState::Idle, "2026-12-19T07:00:00.000Z"),
        task("T-6", TaskState::Idle, "2026-12-19T12:00:00.000Z"),
        task("T-7", TaskState::Done, "2026-12-19T12:00:00.000Z"),
        // Running but quiet since 08:30: it needs the user.
        task("T-8", TaskState::Running, "2026-12-19T08:30:00.000Z"),
    ];
    // T-5 and T-6 ended a turn the user has not seen; T-6 is newer.
    let seen = [
        ("T-5".to_owned(), TaskState::Running),
        ("T-6".to_owned(), TaskState::Running),
    ];
    let menu = model(&tasks, &seen);
    let sections: Vec<Section> = menu.sections.iter().map(|each| each.section).collect();
    assert_eq!(
        sections,
        [Section::NeedsYou, Section::Running, Section::Unseen]
    );
    // Oldest wait first; newest first for the others.
    assert_eq!(ids(&menu.sections[0]), ["T-3", "T-8", "T-2"]);
    assert_eq!(ids(&menu.sections[1]), ["T-4", "T-1"]);
    assert_eq!(ids(&menu.sections[2]), ["T-6", "T-5"]);
    assert_eq!((menu.needs_you, menu.running), (3, 2));
}

#[test]
fn leaves_out_tasks_without_a_workspace_and_empty_sections() {
    let mut bare = (*task("T-1", TaskState::NeedsInput, "2026-12-19T09:00:00.000Z")).clone();
    bare.workspace = None;
    let tasks = [
        Arc::new(bare),
        task("T-2", TaskState::Running, "2026-12-19T12:00:00.000Z"),
    ];
    let menu = model(&tasks, &[]);
    assert_eq!(menu.needs_you, 0);
    assert_eq!(menu.sections.len(), 1);
    assert_eq!(menu.sections[0].section, Section::Running);
}

#[test]
fn caps_a_section_at_8_rows_and_counts_the_rest() {
    let tasks: Vec<Arc<Task>> = (0..11)
        .map(|n| {
            task(
                &format!("T-{n:02}"),
                TaskState::Running,
                &format!("2026-12-19T12:00:{n:02}.000Z"),
            )
        })
        .collect();
    let menu = model(&tasks, &[]);
    let running = &menu.sections[0];
    assert_eq!(running.rows.len(), SECTION_CAP);
    assert_eq!(running.more, 3);
    assert_eq!(running.rows[0].id, "T-10");
    assert_eq!(menu.running, 11);
    assert_eq!(more_text(running.more), "3 more\u{2026}");
}

#[test]
fn a_row_has_the_cut_title_the_stage_name_and_the_state_colour() {
    let menu = model(
        &[task(
            "T-1",
            TaskState::NeedsInput,
            "2026-12-19T09:00:00.000Z",
        )],
        &[],
    );
    let row = &menu.sections[0].rows[0];
    assert_eq!(row.title, "Title of T-1");
    assert_eq!(row.stage, "Implement");
    assert_eq!(row.color, 2);
}

#[test]
fn cuts_a_long_title_to_40_characters_with_an_ellipsis() {
    assert_eq!(cut_title("short"), "short");
    let exact = "a".repeat(TITLE_CHARS);
    assert_eq!(cut_title(&exact), exact);
    let long = "é".repeat(TITLE_CHARS + 5);
    let cut = cut_title(&long);
    assert_eq!(cut.chars().count(), TITLE_CHARS);
    assert!(cut.ends_with('\u{2026}'));
}

#[test]
fn the_header_names_only_the_counts_above_zero() {
    let header = |needs_you, running| {
        MenuModel {
            needs_you,
            running,
            sections: Vec::new(),
        }
        .header_text()
    };
    assert_eq!(header(0, 0), "Natamux \u{b7} All quiet");
    assert_eq!(header(1, 0), "Natamux \u{b7} 1 needs you");
    assert_eq!(header(2, 3), "Natamux \u{b7} 2 need you \u{b7} 3 running");
    assert_eq!(header(0, 3), "Natamux \u{b7} 3 running");
}

/// Regression (T-0488): a fixed tab stop let a long title pass it, so its stage stuck to it.
#[test]
fn the_right_tab_clears_a_long_left_part() {
    let rows = [(120., 60.), (420., 90.), (80., 25.)];
    let tab = right_tab(&rows);
    for (left, right) in rows {
        assert!(tab >= left + RIGHT_GAP + right);
    }
}

#[test]
fn the_right_tab_is_the_widest_row() {
    assert_eq!(right_tab(&[(100., 20.), (90., 40.)]), 90. + RIGHT_GAP + 40.);
}

#[test]
fn the_right_tab_of_no_rows_is_zero() {
    assert_eq!(right_tab(&[]), 0.);
}
