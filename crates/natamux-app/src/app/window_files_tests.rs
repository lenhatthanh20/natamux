#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::TestAppContext;

use super::*;
use crate::app::window::flow_tests::root;
use crate::components::confirm::ConfirmDialog;
use crate::components::dialog::DialogLayer;
use crate::files::file_drafts::quit_question;

fn pair(task: &str, path: &str) -> (String, String) {
    (task.to_string(), path.to_string())
}

#[test]
fn a_plain_quit_with_no_drafts_asks_the_plain_question() {
    let text = quit_text(None, true).expect("a question");
    assert_eq!(text.title.as_ref(), "Quit Natamux?");
    assert_eq!(text.description.as_ref(), PLAIN_QUIT);
    assert!(text.rows.is_empty());
}

#[test]
fn a_restart_or_tool_run_with_no_drafts_asks_nothing() {
    assert_eq!(quit_text(None, false), None);
}

#[test]
fn drafts_ask_the_drafts_question_also_when_not_plain() {
    let drafts = quit_question(&[pair("T-0001", "src/a.rs")], &[]);
    for plain in [true, false] {
        let text = quit_text(drafts.clone(), plain).expect("a question");
        assert_eq!(text.title.as_ref(), "Quit and drop your changes?");
        let description = "These edits are not saved. Quitting drops them.";
        assert_eq!(text.description.as_ref(), description);
        assert_eq!(text.rows, vec![("T-0001".into(), "src/a.rs".into())]);
    }
}

fn task(id: &str, state: TaskState) -> Task {
    Task {
        id: id.into(),
        title: format!("Title of {id}"),
        state,
        ..Task::default()
    }
}

#[test]
fn a_restart_names_every_task_with_an_agent_at_work() {
    let mut lane = task("T-0002", TaskState::NeedsInput);
    lane.lanes.insert("docs".into(), "running".into());
    let mut waiting = task("T-0003", TaskState::Review);
    waiting.background_since = Some("2026-10-08T09:00:00.000Z".into());
    let mut cancelled = task("T-0005", TaskState::Cancelled);
    cancelled.lanes.insert("docs".into(), "running".into());
    let tasks = [
        task("T-0001", TaskState::Running),
        lane,
        waiting,
        task("T-0004", TaskState::Idle),
        cancelled,
    ]
    .map(Arc::new);
    let text = restart_text(None, &tasks).expect("a question");
    assert_eq!(text.title.as_ref(), "Restart to update?");
    assert_eq!(text.confirm, "Restart now");
    let ids: Vec<&str> = text.rows.iter().map(|(id, _)| id.as_ref()).collect();
    assert_eq!(ids, ["T-0001", "T-0002", "T-0003"]);
    assert_eq!(text.rows[0].1.as_ref(), "Title of T-0001");
}

#[test]
fn a_restart_with_no_agent_at_work_and_no_drafts_asks_nothing() {
    let tasks = [
        Arc::new(task("T-0001", TaskState::Idle)),
        Arc::new(task("T-0002", TaskState::Done)),
    ];
    assert_eq!(restart_text(None, &tasks), None);
}

#[test]
fn a_restart_names_the_drafts_and_then_the_running_tasks() {
    let drafts = quit_question(&[pair("T-0009", "src/a.rs")], &[]);
    let only = restart_text(drafts.clone(), &[]).expect("a question");
    assert_eq!(only.title.as_ref(), "Restart and drop your changes?");
    assert_eq!(only.confirm, "Restart now");
    assert_eq!(only.rows, vec![("T-0009".into(), "src/a.rs".into())]);

    let tasks = [Arc::new(task("T-0001", TaskState::Running))];
    let both = restart_text(drafts, &tasks).expect("a question");
    assert_eq!(both.title, only.title);
    assert_ne!(both.description, only.description);
    let ids: Vec<&str> = both.rows.iter().map(|(id, _)| id.as_ref()).collect();
    assert_eq!(ids, ["T-0009", "T-0001"]);
}

#[gpui::test]
fn the_restart_question_names_a_running_task(cx: &mut TestAppContext) {
    let (root, _, cx) = root(cx);
    // No update is ready in a test, so this asks without `restart_to_update`.
    let asked = root.update_in(cx, |root, window, cx| {
        root.ask_before_restart(window, cx, |_, _| {})
    });
    assert!(asked);
    cx.run_until_parked();
    let view = cx.update(|_, cx| DialogLayer::top_view(cx));
    let Ok(dialog) = view.expect("a dialog").downcast::<ConfirmDialog>() else {
        panic!("not a confirm");
    };
    dialog.read_with(cx, |dialog, _| {
        assert_eq!(dialog.confirm.confirm_label.as_ref(), "Restart now");
        assert_eq!(dialog.confirm.cancel_label.as_ref(), "Cancel");
        let rows = &dialog.confirm.rows;
        assert!(rows.iter().any(|(id, _)| id.as_ref() == "T-0146"));
    });
}

#[gpui::test]
fn restart_to_update_with_no_ready_update_asks_nothing(cx: &mut TestAppContext) {
    let (root, _, cx) = root(cx);
    root.update_in(cx, |root, window, cx| root.restart_to_update(window, cx));
    cx.run_until_parked();
    assert!(cx.update(|_, cx| DialogLayer::top_view(cx)).is_none());
}
