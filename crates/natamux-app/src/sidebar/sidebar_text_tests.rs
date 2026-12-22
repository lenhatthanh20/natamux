use natamux_proto::events::task_event::TaskEvent;
use serde_json::json;

use super::*;

fn labels() -> Vec<String> {
    ["Fix login", "Add export", "Add import", "Zoom"]
        .map(str::to_owned)
        .to_vec()
}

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

fn labels_of<C: Copy>(items: &[MenuItem<C>]) -> Vec<&'static str> {
    items
        .iter()
        .map(|menu_item| match menu_item {
            MenuItem::Item { label, .. } => *label,
            MenuItem::Separator => "-",
        })
        .collect()
}

// lib/__tests__/roving.test.ts

#[test]
fn finds_the_first_label_that_starts_with_the_text_after_the_current_one() {
    assert_eq!(type_ahead_target(&labels(), "a", 0), Some(1));
}

#[test]
fn goes_to_the_next_match_when_the_same_letter_is_pressed_again() {
    assert_eq!(type_ahead_target(&labels(), "a", 1), Some(2));
    assert_eq!(type_ahead_target(&labels(), "a", 2), Some(1));
}

#[test]
fn keeps_the_current_item_while_a_longer_word_still_matches_it() {
    assert_eq!(type_ahead_target(&labels(), "add i", 1), Some(2));
    assert_eq!(type_ahead_target(&labels(), "add e", 1), Some(1));
}

#[test]
fn returns_1_when_nothing_matches() {
    assert_eq!(type_ahead_target(&labels(), "q", 0), None);
    assert_eq!(type_ahead_target(&[], "a", 0), None);
}

#[test]
fn starts_a_new_word_after_a_pause() {
    assert_eq!(typed_word("ad", 1000, 1500, "d"), "add");
    assert_eq!(typed_word("ad", 1000, 1601, "z"), "z");
}

// lib/__tests__/workspace.test.ts

#[test]
fn quotes_the_question_or_says_where_to_answer() {
    let asked = |question: Option<&str>| WaitReason::Asked {
        question: question.map(str::to_owned),
    };
    assert_eq!(
        banner_text(&asked(Some("Which runner?"))),
        "The agent asks: Which runner?"
    );
    assert_eq!(
        banner_text(&asked(None)),
        "The agent is waiting for your answer in its terminal."
    );
    assert_eq!(row_text(&asked(None)), "Waiting for your answer");
}

#[test]
fn shows_the_reasons_of_a_failed_check_and_not_a_failed_try_that_the_agent_fixes() {
    let failed = WaitReason::CheckFailed {
        reasons: vec!["no tests".into(), "lint".into()],
    };
    assert_eq!(banner_text(&failed), "The checks failed: no tests; lint");
    assert_eq!(
        banner_text(&WaitReason::CheckFailed { reasons: vec![] }),
        "The checks of this stage failed."
    );
}

#[test]
fn says_the_agent_stopped_when_nothing_asked_since_it_started() {
    assert_eq!(
        banner_text(&WaitReason::Stopped),
        "The agent ended its turn. Reply in the terminal, or resume it."
    );
}

// lib/__tests__/pull-request.test.ts

#[test]
fn reads_the_number_from_the_address() {
    assert_eq!(pull_request_number("https://github.com/o/r/pull/12"), "#12");
    assert_eq!(pull_request_number("https://example.com/x"), "Pull request");
}

#[test]
fn says_the_state_and_the_checks() {
    let status = |state: &str, checks: &str| PullRequestStatus {
        state: state.into(),
        checks: checks.into(),
        ..PullRequestStatus::default()
    };
    assert_eq!(pull_request_summary(None), None);
    assert_eq!(
        pull_request_summary(Some(&status("open", "failing"))).as_deref(),
        Some("open, checks fail")
    );
    assert_eq!(
        pull_request_summary(Some(&status("merged", "none"))).as_deref(),
        Some("merged")
    );
}

// Sidebar rules of WorkspaceList.tsx and WorkspaceRow.tsx

#[test]
fn offers_add_subtask_only_to_a_task_with_no_parent() {
    let parent = task(TaskState::Running);
    assert!(labels_of(&row_menu(&parent, false)).contains(&"Add subtask…"));
    let child = Task {
        parent_id: Some("T-0009".into()),
        ..task(TaskState::Running)
    };
    assert!(!labels_of(&row_menu(&child, false)).contains(&"Add subtask…"));
}

#[test]
fn row_menu_puts_the_destructive_items_last() {
    assert_eq!(
        labels_of(&row_menu(&task(TaskState::Done), true)),
        [
            "View changes",
            "Rename",
            "Add subtask…",
            "Labels…",
            "Unpin",
            "Copy branch name",
            "Copy folder path",
            "-",
            "Remove workspace",
            "Delete task"
        ]
    );
}

#[test]
fn offers_cancel_task_before_remove_workspace_only_while_the_task_is_not_finished() {
    let menu = labels_of(&row_menu(&task(TaskState::Running), false));
    let cancel = menu.iter().position(|label| *label == "Cancel task");
    assert_eq!(
        cancel,
        menu.iter().position(|label| *label == "-").map(|i| i + 1)
    );
    assert_eq!(menu[cancel.unwrap() + 1], "Remove workspace");
    let bare = Task {
        workspace: None,
        parent_id: Some("T-0002".into()),
        ..task(TaskState::Draft)
    };
    assert!(labels_of(&row_menu(&bare, false)).contains(&"Cancel task"));
    for state in [TaskState::Done, TaskState::Cancelled] {
        assert!(!labels_of(&row_menu(&task(state), false)).contains(&"Cancel task"));
    }
}

#[test]
fn offers_view_changes_only_with_a_workspace() {
    let no_workspace = Task {
        workspace: None,
        ..task(TaskState::Draft)
    };
    assert!(!labels_of(&row_menu(&no_workspace, false)).contains(&"View changes"));
    assert_eq!(
        labels_of(&row_menu(&task(TaskState::Running), false))[0],
        "View changes"
    );
}

/// T-0466: every task, a subtask and a finished one too, can change its labels.
#[test]
fn offers_labels_with_the_tag_icon_to_every_task() {
    let child = Task {
        parent_id: Some("T-0009".into()),
        ..task(TaskState::Done)
    };
    let item = MenuItem::Item {
        id: "task.labels",
        label: "Labels…",
        icon: "tag",
        command: RowCommand::Labels,
        danger: false,
        disabled: false,
        hint: None,
    };
    for task in [task(TaskState::Running), child] {
        assert!(row_menu(&task, false).contains(&item), "{}", task.id);
    }
}

#[test]
fn copy_branch_name_is_off_without_a_branch() {
    let no_branch = Task {
        branch: None,
        ..task(TaskState::Draft)
    };
    let copy = row_menu(&no_branch, false)
        .into_iter()
        .find(|menu_item| {
            matches!(
                menu_item,
                MenuItem::Item {
                    command: RowCommand::CopyBranch,
                    ..
                }
            )
        })
        .unwrap();
    assert!(matches!(copy, MenuItem::Item { disabled: true, .. }));
}

fn project_input() -> ProjectMenuInput {
    ProjectMenuInput {
        known: true,
        blurred: false,
        finished: 0,
        removing_finished: false,
        workspaces: 0,
        first: true,
        last: true,
    }
}

#[test]
fn project_menu_offers_remove_finished_only_while_the_group_has_some() {
    assert_eq!(
        labels_of(&project_menu(project_input())),
        [
            "Start a task",
            "Settings",
            "Rename…",
            "Blur names",
            "-",
            "Remove project"
        ]
    );
    let with_finished = ProjectMenuInput {
        finished: 2,
        blurred: true,
        ..project_input()
    };
    assert_eq!(
        labels_of(&project_menu(with_finished)),
        [
            "Start a task",
            "Settings",
            "Rename…",
            "Show names",
            "-",
            "Remove finished workspaces",
            "-",
            "Remove project"
        ]
    );
}

#[test]
fn project_menu_moves_a_project_only_where_it_can_go() {
    let middle = ProjectMenuInput {
        first: false,
        last: false,
        ..project_input()
    };
    let labels = labels_of(&project_menu(middle));
    assert_eq!(
        &labels[..6],
        &[
            "Start a task",
            "Settings",
            "Rename…",
            "Blur names",
            "Move up",
            "Move down"
        ]
    );
    let top = ProjectMenuInput {
        last: false,
        ..project_input()
    };
    let labels = labels_of(&project_menu(top));
    assert!(labels.contains(&"Move down") && !labels.contains(&"Move up"));
    let bottom = ProjectMenuInput {
        first: false,
        ..project_input()
    };
    let labels = labels_of(&project_menu(bottom));
    assert!(labels.contains(&"Move up") && !labels.contains(&"Move down"));
    let gone = ProjectMenuInput {
        known: false,
        ..middle
    };
    let labels = labels_of(&project_menu(gone));
    assert!(!labels.contains(&"Move up") && !labels.contains(&"Move down"));
}

#[test]
fn remove_project_is_off_while_the_project_has_workspaces() {
    let busy = ProjectMenuInput {
        workspaces: 1,
        ..project_input()
    };
    let last = project_menu(busy).pop().unwrap();
    assert!(matches!(
        last,
        MenuItem::Item {
            command: ProjectCommand::RemoveProject,
            disabled: true,
            hint: Some("Remove its workspaces first"),
            ..
        }
    ));
}

#[test]
fn a_project_that_is_gone_only_has_the_actions_on_its_workspaces() {
    let gone = ProjectMenuInput {
        known: false,
        finished: 1,
        removing_finished: true,
        ..project_input()
    };
    let items = project_menu(gone);
    assert_eq!(
        labels_of(&items),
        ["Blur names", "-", "Remove finished workspaces"]
    );
    assert!(matches!(items[2], MenuItem::Item { disabled: true, .. }));
}

#[test]
fn names_a_blurred_project_this_project() {
    assert_eq!(shown_name("natamux", true), "this project");
    assert_eq!(shown_name("natamux", false), "natamux");
    assert_eq!(workspace_count(1), "1 workspace");
    assert_eq!(workspace_count(3), "3 workspaces");
}

#[test]
fn a_card_shows_the_question_or_waits_for_it() {
    let waiting = task(TaskState::NeedsInput);
    assert_eq!(
        card_line(&waiting, None).as_deref(),
        Some("Waiting for your answer")
    );
    assert_eq!(
        card_line(&waiting, Some(&[asked("Which runner?")])).as_deref(),
        Some("The agent asks: Which runner?")
    );
    assert_eq!(card_line(&task(TaskState::Blocked), Some(&[])), None);
    assert_eq!(
        card_line(&task(TaskState::Failed), Some(&[])).as_deref(),
        Some("The agent ended its turn. Reply in the terminal, or resume it.")
    );
}

#[test]
fn shows_the_step_only_with_two_steps_or_more() {
    assert_eq!(step_text(1, 1), None);
    assert_eq!(step_text(3, 5).as_deref(), Some("3/5"));
}

#[test]
fn short_reason_is_a_word_for_each_attention_state() {
    let said = |state, stage, blurred| short_reason(state, stage, blurred);
    let plan = Some("Plan");
    assert_eq!(
        said(TaskState::NeedsInput, plan, false).as_deref(),
        Some("Answer")
    );
    assert_eq!(
        said(TaskState::Blocked, plan, false).as_deref(),
        Some("Blocked")
    );
    assert_eq!(
        said(TaskState::Failed, plan, false).as_deref(),
        Some("Plan failed")
    );
    assert_eq!(
        said(TaskState::Failed, None, false).as_deref(),
        Some("Failed")
    );
    assert_eq!(
        said(TaskState::Failed, plan, true).as_deref(),
        Some("Failed")
    );
    assert_eq!(said(TaskState::Running, plan, false), None);
    assert_eq!(said(TaskState::Done, None, false), None);
}

#[test]
fn the_row_tooltip_joins_what_the_row_no_longer_shows() {
    let tip = RowTip {
        project: None,
        id: "T-0151",
        step: Some("3/8"),
        stage: Some("Plan"),
        subtasks: Some("1/2"),
        activity: Some("Editing catalog.ts"),
        pr: Some("https://github.com/o/r/pull/12"),
        pr_summary: Some("open, checks pass"),
        agent: Some("Claude Code"),
        reason: Some("It could not read src/catalog.ts."),
    };
    let line = "T-0151 · 3/8 Plan · 1/2 subtasks · Editing catalog.ts · #12 (open, checks pass)";
    assert_eq!(
        row_tooltip(&tip, false),
        format!("{line} · Claude Code\nIt could not read src/catalog.ts.")
    );
    let bare = RowTip {
        id: "T-0001",
        ..RowTip::default()
    };
    assert_eq!(row_tooltip(&bare, false), "T-0001");
    let pinned = RowTip {
        project: Some("natamux"),
        ..bare
    };
    assert_eq!(row_tooltip(&pinned, false), "natamux · T-0001");
}

#[test]
fn the_row_tooltip_masks_a_blurred_project() {
    let tip = RowTip {
        id: "T-0151",
        step: Some("3/8"),
        stage: Some("Plan"),
        activity: Some("Editing catalog.ts"),
        reason: Some("secret question"),
        ..RowTip::default()
    };
    let text = row_tooltip(&tip, true);
    assert!(text.starts_with("••••••"), "{text}");
    for secret in ["T-0151", "Plan", "catalog", "secret"] {
        assert!(!text.contains(secret), "{secret} leaked in {text}");
    }
    assert!(text.contains("3/8"));
}

#[test]
fn a_task_that_needs_input_has_answer_first_in_its_menu() {
    let menu = labels_of(&row_menu(&task(TaskState::NeedsInput), false));
    assert_eq!(menu[0], "Answer");
    assert!(!labels_of(&row_menu(&task(TaskState::Failed), false)).contains(&"Answer"));
}

#[test]
fn keeps_a_new_title_only_when_it_changes() {
    assert_eq!(renamed_title("  New  ", "Old").as_deref(), Some("New"));
    assert_eq!(renamed_title("   ", "Old"), None);
    assert_eq!(renamed_title("Old ", "Old"), None);
}

#[test]
fn says_what_removing_a_project_keeps() {
    assert_eq!(
        remove_project_title("natamux"),
        "Remove natamux from Natamux?"
    );
    assert!(remove_project_description("/src/natamux").contains("/src/natamux"));
}

fn ids_of<C>(items: &[MenuItem<C>]) -> Vec<&'static str> {
    items
        .iter()
        .filter_map(|menu_item| match menu_item {
            MenuItem::Item { id, .. } => Some(*id),
            MenuItem::Separator => None,
        })
        .collect()
}

#[test]
fn every_row_and_project_menu_item_is_a_command_of_the_registry() {
    let running = task(TaskState::Running);
    let mut ids = ids_of(&row_menu(&running, false));
    ids.extend(ids_of(&row_menu(&running, true)));
    let full = ProjectMenuInput {
        finished: 2,
        first: false,
        last: false,
        ..project_input()
    };
    ids.extend(ids_of(&project_menu(full)));
    let blurred = ProjectMenuInput {
        blurred: true,
        ..full
    };
    ids.extend(ids_of(&project_menu(blurred)));
    for id in ids {
        assert!(
            crate::app::commands::command_by_id(id).is_some(),
            "{id} is not in the registry"
        );
    }
}
