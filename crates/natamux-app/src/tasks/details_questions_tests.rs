//! The questions of subtasks in the app's root view on the fake daemon: the count on the parent's
//! card opens Details at the question, and the answer box sends one answer, keeps a failed one,
//! and says when another answer came first.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::DetailsPanel;
use crate::app::dashboard::Dashboard;
use crate::app::fake_daemon;
use crate::app::test_driver::{click_on, is_focused, press, press_now, text_of, type_text};
use crate::app::view_rules::{DetailsView, WorkspaceTab};
use crate::app::window::flow_tests::{parts, root};
use crate::sidebar::card_rules::card_fold_key;
use crate::tasks::details_commands::PanelCommand;
use crate::text_view::text_box::TextBox;

const PARENT: &str = "T-0500";
const ASKING: &str = "T-0503";
const QUESTION: &str = "T-0503/q1";

/// The root view with the parent open in main.
fn parent_open(
    cx: &mut TestAppContext,
) -> (
    Entity<DetailsPanel>,
    Entity<Dashboard>,
    &mut VisualTestContext,
) {
    let (root, dashboard, cx) = root(cx);
    fake_daemon::shared().show_questions();
    cx.run_until_parked();
    dashboard.update(cx, |dashboard, cx| dashboard.open(PARENT, cx));
    cx.run_until_parked();
    let details = parts(&root, cx).details;
    (details, dashboard, cx)
}

fn run(details: &Entity<DetailsPanel>, command: PanelCommand, cx: &mut VisualTestContext) {
    let on = details.update(cx, |panel, cx| panel.on_command(cx));
    cx.update(|window, cx| on(command, window, cx));
    cx.run_until_parked();
}

/// The open questions of the asking subtask.
fn open_questions(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) -> usize {
    dashboard.read_with(cx, |dashboard, _| {
        let task = dashboard.data.task(ASKING).expect("a task");
        task.open_questions().len()
    })
}

/// The payload of the last answer the fake logged.
fn logged_answer() -> Option<String> {
    let events = fake_daemon::shared().list_events(ASKING).unwrap();
    let last = events
        .last()
        .filter(|stored| stored.event.kind == "question.answered")?;
    let answer = last.event.payload.get("answer")?;
    answer.as_str().map(str::to_owned)
}

#[gpui::test]
fn the_question_count_of_the_card_opens_details(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = parent_open(cx);
    dashboard.update(cx, |dashboard, cx| {
        dashboard.set_details_view(DetailsView::Progress, cx);
        dashboard.set_section("subtasks", false, cx);
    });
    cx.run_until_parked();
    click_on(cx, "questions-T-0500");
    cx.run_until_parked();
    dashboard.read_with(cx, |dashboard, _| {
        assert_eq!(dashboard.open_task.as_deref(), Some(PARENT));
        assert!(dashboard.details_shown());
        assert_eq!(dashboard.details_view_now(), DetailsView::Details);
        assert!(dashboard.view().section_open("subtasks", false));
    });
}

/// Draws, and runs what waits for the next frame: a pane takes its focus there.
fn frames(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.update(|window, cx| window.simulate_next_frame(cx));
        cx.run_until_parked();
    }
}

/// T-0519 M115: the terminal took the focus, and the typed answer went to its agent.
#[gpui::test]
fn the_question_count_gives_the_focus_to_the_answer_box(cx: &mut TestAppContext) {
    let (details, dashboard, cx) = parent_open(cx);
    frames(cx);
    dashboard.update(cx, |dashboard, cx| {
        dashboard.pick_tab(WorkspaceTab::Docs, cx)
    });
    frames(cx);
    click_on(cx, "questions-T-0500");
    frames(cx);
    type_text(cx, "Drop them.");
    let text = details.read_with(cx, |panel, _| panel.answer_box());
    let text = text.expect("the box is open");
    assert!(is_focused(&text, cx));
    assert_eq!(text_of(&text, cx), "Drop them.");
    let tab = dashboard.read_with(cx, |dashboard, _| dashboard.shown_workspace_tab());
    assert_eq!(tab, WorkspaceTab::Docs);

    // From the list the task opens on its terminals, which leave the focus to the box. A second
    // click keeps the typed text.
    dashboard.update(cx, |dashboard, cx| dashboard.back(cx));
    frames(cx);
    dashboard.update(cx, |dashboard, cx| {
        dashboard.show_question(PARENT, cx);
        let request = dashboard.shell_request.as_ref();
        assert!(request.is_some_and(|request| !request.focus));
    });
    frames(cx);
    let text = details.read_with(cx, |panel, _| panel.answer_box());
    let text = text.expect("the box is still open");
    assert!(is_focused(&text, cx));
    assert_eq!(text_of(&text, cx), "Drop them.");
}

/// Clicks the question count of `parent`: its box opens with the focus. Gives the box.
#[track_caller]
fn seek(
    parent: &str,
    details: &Entity<DetailsPanel>,
    dashboard: &Entity<Dashboard>,
    cx: &mut VisualTestContext,
) -> TextBox {
    dashboard.update(cx, |dashboard, cx| dashboard.show_question(parent, cx));
    frames(cx);
    let text = details.read_with(cx, |panel, _| panel.answer_box());
    let text = text.expect("the box is open");
    assert!(is_focused(&text, cx));
    text
}

/// T-0519 review 10: the count of another parent dropped the answer half typed for the first.
#[gpui::test]
fn the_question_count_of_another_parent_keeps_the_typed_answer(cx: &mut TestAppContext) {
    let (details, dashboard, cx) = parent_open(cx);
    // The opened task focuses its terminal on the next frame: that comes first.
    frames(cx);
    fake_daemon::shared().show_second_parent();
    cx.run_until_parked();

    seek(PARENT, &details, &dashboard, cx);
    type_text(cx, "draft-a");
    let second = seek("T-0600", &details, &dashboard, cx);
    assert_eq!(text_of(&second, cx), "");
    type_text(cx, "draft-b");
    let first = seek(PARENT, &details, &dashboard, cx);
    assert_eq!(text_of(&first, cx), "draft-a");
    let second = seek("T-0600", &details, &dashboard, cx);
    assert_eq!(text_of(&second, cx), "draft-b");

    // The question of a box that waits closes elsewhere: a toast keeps its text too.
    let answered = fake_daemon::shared().answer_question(QUESTION, "Keep them.");
    assert!(answered.unwrap().answered);
    cx.run_until_parked();
    dashboard.read_with(cx, |dashboard, _| {
        let toast = dashboard.toasts.toasts.last().expect("a toast");
        assert_eq!(toast.detail.as_deref(), Some("Your answer: draft-a"));
    });
    assert!(is_focused(&second, cx));
    assert_eq!(text_of(&second, cx), "draft-b");
}

/// An answer on its way fails while the box of another parent is open: its text is still there.
#[gpui::test]
fn a_failed_send_keeps_the_text_behind_another_box(cx: &mut TestAppContext) {
    let (details, dashboard, cx) = parent_open(cx);
    // The opened task focuses its terminal on the next frame: that comes first.
    frames(cx);
    fake_daemon::shared().show_second_parent();
    cx.run_until_parked();
    seek(PARENT, &details, &dashboard, cx);
    type_text(cx, "draft-a");
    fake_daemon::shared().fail_next("answer_question");
    press_now(cx, "mod-enter");
    seek("T-0600", &details, &dashboard, cx);
    let first = seek(PARENT, &details, &dashboard, cx);
    assert_eq!(text_of(&first, cx), "draft-a");
    assert_eq!(open_questions(&dashboard, cx), 1);
}

#[gpui::test]
fn the_question_count_shows_on_a_closed_card_too(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = parent_open(cx);
    dashboard.update(cx, |dashboard, cx| {
        dashboard.set_details_view(DetailsView::Progress, cx);
        dashboard.back(cx);
        dashboard.set_fold(&card_fold_key(PARENT), false, cx);
    });
    cx.run_until_parked();
    // The chips line is of the open card only.
    assert!(cx.debug_bounds("chips-T-0500").is_none());
    click_on(cx, "questions-T-0500");
    cx.run_until_parked();
    dashboard.read_with(cx, |dashboard, _| {
        assert_eq!(dashboard.open_task.as_deref(), Some(PARENT));
        assert_eq!(dashboard.details_view_now(), DetailsView::Details);
    });
}

#[gpui::test]
fn the_answer_box_sends_the_answer_and_closes(cx: &mut TestAppContext) {
    let (details, dashboard, cx) = parent_open(cx);
    run(&details, PanelCommand::ToggleAnswer(QUESTION.into()), cx);
    let text = details.read_with(cx, |panel, _| panel.answer_box());
    let text = text.expect("the box is open");
    assert!(is_focused(&text, cx));

    assert!(cx.debug_bounds("questions-T-0500").is_some());
    // An empty answer is not sent.
    press(cx, "mod-enter");
    assert_eq!(open_questions(&dashboard, cx), 1);

    type_text(cx, "Drop them.");
    press(cx, "mod-enter");
    cx.run_until_parked();
    assert_eq!(logged_answer().as_deref(), Some("Drop them."));
    assert_eq!(open_questions(&dashboard, cx), 0);
    assert!(details.read_with(cx, |panel, _| panel.answer_box().is_none()));
    // The box is gone: the panel has the focus, so the shortcuts still work.
    assert!(is_focused(&details, cx));
    // The user's own answer is no answer from elsewhere.
    assert!(dashboard.read_with(cx, |dashboard, _| dashboard.toasts.toasts.is_empty()));
    // The card of the parent counts none now.
    assert!(cx.debug_bounds("questions-T-0500").is_none());
}

#[gpui::test]
fn a_failed_send_keeps_the_box_and_its_text(cx: &mut TestAppContext) {
    let (details, dashboard, cx) = parent_open(cx);
    run(&details, PanelCommand::ToggleAnswer(QUESTION.into()), cx);
    type_text(cx, "Drop them.");
    fake_daemon::shared().fail_next("answer_question");
    press(cx, "mod-enter");
    cx.run_until_parked();
    let text = details.read_with(cx, |panel, _| panel.answer_box());
    assert_eq!(text_of(&text.expect("still open"), cx), "Drop them.");
    assert_eq!(open_questions(&dashboard, cx), 1);
}

#[gpui::test]
fn an_answer_from_elsewhere_closes_the_box_and_keeps_the_text(cx: &mut TestAppContext) {
    let (details, dashboard, cx) = parent_open(cx);
    run(&details, PanelCommand::ToggleAnswer(QUESTION.into()), cx);
    type_text(cx, "Drop them.");
    let first = fake_daemon::shared().answer_question(QUESTION, "Keep them.");
    assert!(first.unwrap().answered);
    cx.run_until_parked();
    assert!(details.read_with(cx, |panel, _| panel.answer_box().is_none()));
    assert!(is_focused(&details, cx));
    dashboard.read_with(cx, |dashboard, _| {
        let toast = dashboard.toasts.toasts.last().expect("a toast");
        assert_eq!(toast.text, "Too late. The question is closed already.");
        assert_eq!(toast.detail.as_deref(), Some("Your answer: Drop them."));
    });
}

#[gpui::test]
fn a_late_answer_says_who_was_first_and_keeps_the_text(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = parent_open(cx);
    let sent = dashboard.update(cx, |dashboard, cx| {
        dashboard.answer_question(PARENT, "T-0503/q0", "Drop them.".into(), cx)
    });
    sent.detach();
    cx.run_until_parked();
    dashboard.read_with(cx, |dashboard, _| {
        let toast = dashboard.toasts.toasts.last().expect("a toast");
        assert_eq!(toast.text, "Too late, nothing was sent. T-0500 answered.");
        assert_eq!(toast.detail.as_deref(), Some("Your answer: Drop them."));
    });
}

#[gpui::test]
fn the_parent_link_of_an_open_subtask_opens_the_parent(cx: &mut TestAppContext) {
    let (details, dashboard, cx) = parent_open(cx);
    dashboard.update(cx, |dashboard, cx| dashboard.open(ASKING, cx));
    cx.run_until_parked();
    run(&details, PanelCommand::OpenTask(PARENT.into()), cx);
    let shown = dashboard.read_with(cx, |dashboard, _| {
        dashboard.details_task().map(|task| task.id.clone())
    });
    assert_eq!(shown.as_deref(), Some(PARENT));
}
