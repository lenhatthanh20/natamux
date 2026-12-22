//! Workflow tests T7 and T17 (plan 7.5): a title an input method commits, then Enter, adds one
//! task; Enter adds once; Mod+Enter and the Start a task button open Start a task with the title;
//! the project and template menus pick what Enter adds; the Labels field (T-0466) adds labels.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{
    AppContext as _, Entity, EntityInputHandler, Focusable, TestAppContext, VisualTestContext,
};
use natamux_proto::tasks::task::Task;

use super::AddTaskDialog;
use crate::app::dashboard::Dashboard;
use crate::app::fake_daemon;
use crate::app::test_driver::{activate, click_on, is_focused, press, text_of, type_text};
use crate::app::test_views::{self, Counted};
use crate::components::dialog::DialogLayer;
use crate::tasks::label_picker_rules::Suggestion;
use crate::workspaces::new_workspace_dialog::NewWorkspaceDialog;

#[gpui::test]
fn t7_an_ime_commit_then_enter_adds_one_task(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_app(cx, |_, _, cx| cx.new(|_| Counted { draws: 0 }));
    let before = dashboard.read_with(cx, |dashboard, _| dashboard.data.tasks.len());
    // As `open` does, keeping the dialog to reach its title box.
    let dialog = cx.update(|window, cx| {
        let dialog = cx.new(|cx| AddTaskDialog::new(dashboard.clone(), None, window, cx));
        let field = dialog.read(cx).title.focus_handle(cx);
        DialogLayer::open(dialog.clone(), window, cx);
        window.focus(&field, cx);
        dialog
    });
    cx.run_until_parked();
    let title = dialog.read_with(cx, |dialog, _| dialog.title.clone());
    // Telex: the marked steps of "việt", then the commit.
    title.editor().update_in(cx, |title, window, cx| {
        for step in ["v", "vi", "vie", "viê", "việ"] {
            title.replace_and_mark_text_in_range(None, step, None, window, cx);
        }
        title.replace_text_in_range(None, "việt", window, cx);
    });
    cx.run_until_parked();
    assert_eq!(text_of(&title, cx), "việt");

    press(cx, "enter");
    let added: Vec<String> = dashboard.read_with(cx, |dashboard, _| {
        let tasks = dashboard.data.tasks.iter();
        tasks
            .filter(|task| task.title == "việt")
            .map(|task| task.id.clone())
            .collect()
    });
    assert_eq!(added.len(), 1, "{added:?}");
    let after = dashboard.read_with(cx, |dashboard, _| dashboard.data.tasks.len());
    assert_eq!(after, before + 1);
    assert!(!cx.update(|_, cx| DialogLayer::is_open(cx)));
}

/// Opens the dialog as `n` does, and gives it.
fn open_dialog(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) -> Entity<AddTaskDialog> {
    cx.update(|window, cx| super::open(dashboard, None, window, cx));
    cx.run_until_parked();
    let view = cx.update(|_, cx| DialogLayer::top_view(cx)).expect("open");
    view.downcast::<AddTaskDialog>()
        .expect("the add task dialog")
}

fn titled(dashboard: &Entity<Dashboard>, title: &str, cx: &mut VisualTestContext) -> Vec<Task> {
    dashboard.read_with(cx, |dashboard, _| {
        let tasks = dashboard.data.tasks.iter();
        let titled = tasks.filter(|task| task.title == title);
        titled.map(|task| Task::clone(task)).collect()
    })
}

/// The title of the Start a task dialog on top, if that is the dialog on top.
fn start_title(cx: &mut VisualTestContext) -> Option<String> {
    let view = cx.update(|_, cx| DialogLayer::top_view(cx))?;
    let dialog = view.downcast::<NewWorkspaceDialog>().ok()?;
    let title = dialog.read_with(cx, |dialog, _| dialog.title_box().clone());
    Some(text_of(&title, cx))
}

#[gpui::test]
fn t17_enter_adds_once(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    open_dialog(&dashboard, cx);
    type_text(cx, "Fix it");
    // The second Enter comes while the first one waits for the daemon.
    press(cx, "enter enter");
    assert_eq!(titled(&dashboard, "Fix it", cx).len(), 1);
    assert!(!cx.update(|_, cx| DialogLayer::is_open(cx)));
}

#[gpui::test]
fn t17_mod_enter_opens_start_a_task_with_the_title(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    open_dialog(&dashboard, cx);
    type_text(cx, "Fix it");
    press(cx, "mod-enter");
    assert_eq!(start_title(cx).as_deref(), Some("Fix it"));
    assert!(titled(&dashboard, "Fix it", cx).is_empty());
}

#[gpui::test]
fn t17_the_start_button_opens_start_a_task_with_the_title(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let dialog = open_dialog(&dashboard, cx);
    type_text(cx, "Fix it");
    let start = dialog.read_with(cx, |dialog, _| dialog.start_focus.clone());
    cx.update(|window, cx| window.focus(&start, cx));
    cx.run_until_parked();
    activate(cx);
    assert_eq!(start_title(cx).as_deref(), Some("Fix it"));
    assert!(titled(&dashboard, "Fix it", cx).is_empty());
}

#[gpui::test]
fn t17_the_project_and_template_menus_pick_what_enter_adds(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let dialog = open_dialog(&dashboard, cx);
    // Title, Labels, Project, Template, Start a task, Add: two projects and two templates.
    assert_eq!(cx.update(|_, cx| DialogLayer::top_ring(cx).len()), 6);
    // Review T-0466 finding 1: a picked label is kept when a template is picked too.
    press(cx, "tab");
    type_text(cx, "hotfix");
    press(cx, "enter tab");
    activate(cx);
    click_on(cx, "MENU_ITEM-natamux-site");
    press(cx, "tab");
    activate(cx);
    click_on(cx, "MENU_ITEM-Bug report");
    let picked = dialog.read_with(cx, |dialog, _| {
        (dialog.repo.clone(), dialog.template.clone())
    });
    assert_eq!(
        picked,
        (Some("natamux-site".to_string()), Some("bug".to_string()))
    );
    press(cx, "shift-tab shift-tab shift-tab");
    type_text(cx, "Crash");
    press(cx, "enter");
    let added = titled(&dashboard, "Crash", cx);
    assert_eq!(added.len(), 1, "{added:?}");
    assert_eq!(added[0].repo.as_deref(), Some("natamux-site"));
    let template = fake_daemon::shared().list_templates().unwrap();
    let bug = template.iter().find(|t| t.id == "bug").unwrap();
    let mut labels = bug.labels.clone();
    labels.push("hotfix".into());
    assert_eq!(added[0].labels, labels);
}

/// T-0515 M4: a picked template shows its labels in the Labels field, and the task gets just what
/// the field holds.
#[gpui::test]
fn the_labels_of_a_template_show_and_can_be_replaced(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let dialog = open_dialog(&dashboard, cx);
    type_text(cx, "Lake");
    press(cx, "tab tab tab");
    activate(cx);
    click_on(cx, "MENU_ITEM-Bug report");
    let picker = dialog.read_with(cx, |dialog, _| dialog.labels.clone());
    let shown = |cx: &mut VisualTestContext| picker.read_with(cx, |view, cx| view.labels(cx));
    assert_eq!(shown(cx), ["bug"]);
    press(cx, "shift-tab shift-tab backspace");
    type_text(cx, "sky");
    press(cx, "enter shift-tab enter");
    let added = titled(&dashboard, "Lake", cx);
    assert_eq!(added.len(), 1, "{added:?}");
    assert_eq!(added[0].labels, ["sky"]);
    assert_eq!(added[0].priority, "high");
    assert_eq!(
        added[0].description,
        "What happens, and what should happen."
    );
}

/// T-0466 acceptance 3 and 3a: the Labels field lists the labels of every task, "rev" + Enter
/// adds `review`, a new name gets a Create row, Backspace in the empty box removes the last chip,
/// and the task is made with the labels.
#[gpui::test]
fn the_labels_field_adds_known_and_new_labels(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let dialog = open_dialog(&dashboard, cx);
    type_text(cx, "Labelled");
    press(cx, "tab");
    let picker = dialog.read_with(cx, |dialog, _| dialog.labels.clone());
    let rows = |cx: &mut VisualTestContext| picker.read_with(cx, |view, cx| view.rows(cx));
    let first = |cx: &mut VisualTestContext| rows(cx).first().cloned();
    assert!(rows(cx).iter().any(|row| row.name() == "implement"));
    type_text(cx, "rev");
    assert_eq!(
        first(cx),
        Some(Suggestion::Known {
            name: "review".into(),
            count: 2,
        })
    );
    press(cx, "enter");
    type_text(cx, "hotfix");
    assert_eq!(first(cx), Some(Suggestion::Create("hotfix".into())));
    press(cx, "enter");
    type_text(cx, "ui");
    press(cx, "enter backspace");
    // Added labels leave the list.
    assert!(!rows(cx).iter().any(|row| row.name() == "review"));
    press(cx, "shift-tab enter");
    let added = titled(&dashboard, "Labelled", cx);
    assert_eq!(added.len(), 1, "{added:?}");
    assert_eq!(added[0].labels, ["review", "hotfix"]);
}

/// T-0473: Start a task opens with the labels picked in Add task.
#[gpui::test]
fn t17_mod_enter_keeps_the_picked_labels(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    open_dialog(&dashboard, cx);
    type_text(cx, "Fix it");
    press(cx, "tab");
    type_text(cx, "hotfix");
    press(cx, "enter");
    type_text(cx, "UI");
    press(cx, "mod-enter");
    assert_eq!(start_title(cx).as_deref(), Some("Fix it"));
    let view = cx.update(|_, cx| DialogLayer::top_view(cx)).expect("open");
    let dialog = view.downcast::<NewWorkspaceDialog>().expect("start a task");
    let picker = dialog.read_with(cx, |dialog, _| dialog.label_picker().clone());
    let labels = picker.read_with(cx, |picker, cx| picker.labels(cx));
    assert_eq!(labels, ["hotfix", "ui"]);
}

/// T-0473 manual test M1.3: Esc with the label list open closes only the list and keeps the
/// typed text; the next Esc closes the dialog.
#[gpui::test]
fn esc_in_the_labels_field_closes_the_list_first(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let dialog = open_dialog(&dashboard, cx);
    press(cx, "tab");
    type_text(cx, "b");
    let picker = dialog.read_with(cx, |dialog, _| dialog.labels.clone());
    let shown = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| picker.read(cx).list_visible(window, cx))
    };
    assert!(shown(cx));
    press(cx, "escape");
    cx.run_until_parked();
    assert!(!shown(cx));
    assert!(cx.update(|_, cx| DialogLayer::is_open(cx)));
    let typed = picker.read_with(cx, |picker, cx| picker.input_box().text(cx));
    assert_eq!(typed, "b");
    press(cx, "escape");
    cx.run_until_parked();
    assert!(!cx.update(|_, cx| DialogLayer::is_open(cx)));
}

/// Regression (T-0472 F10, M1/M3): a typed label that cannot be saved stops Enter and Mod+Enter.
/// The box keeps the text and shows the error, and no task or Start a task dialog appears.
#[gpui::test]
fn a_typed_label_over_the_limit_blocks_add_and_start(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let dialog = open_dialog(&dashboard, cx);
    type_text(cx, "Fix it");
    press(cx, "tab");
    let long = "x".repeat(30);
    type_text(cx, &long);
    let picker = dialog.read_with(cx, |dialog, _| dialog.labels.clone());
    press(cx, "mod-enter");
    cx.run_until_parked();
    assert!(start_title(cx).is_none());
    press(cx, "shift-tab");
    press(cx, "enter");
    cx.run_until_parked();
    assert!(titled(&dashboard, "Fix it", cx).is_empty());
    let typed = picker.read_with(cx, |picker, cx| picker.input_box().text(cx));
    assert_eq!(typed, long);
    assert!(picker.read_with(cx, |picker, _| picker.error().is_some()));
    let input = picker.read_with(cx, |picker, _| picker.input_box().clone());
    assert!(is_focused(&input, cx));
}

/// Regression (T-0514 M2): Enter with an empty title added nothing and said nothing. The footer
/// says why Add is off, as Start a task does, and goes once a title is typed.
#[gpui::test]
fn an_empty_title_says_why_add_is_off(cx: &mut TestAppContext) {
    let (_, dashboard, cx) = test_views::init_opener(cx);
    let dialog = open_dialog(&dashboard, cx);
    let before = dashboard.read_with(cx, |dashboard, _| dashboard.data.tasks.len());
    press(cx, "enter");
    cx.run_until_parked();
    assert!(cx.update(|_, cx| DialogLayer::is_open(cx)));
    assert_eq!(
        dialog.read_with(cx, |dialog, cx| dialog.blocked_reason(cx)),
        Some("Type a title first")
    );
    assert!(cx.debug_bounds("DIALOG_NOTE").is_some(), "no note");
    let after = dashboard.read_with(cx, |dashboard, _| dashboard.data.tasks.len());
    assert_eq!(after, before);
    type_text(cx, "Fix it");
    cx.run_until_parked();
    assert!(cx.debug_bounds("DIALOG_NOTE").is_none(), "the note stays");
}

#[test]
fn the_title_box_matches_the_labels_box() {
    // T-0493: same height, radius and padding as the Labels box, and the focus border.
    let source = include_str!("add_task_dialog.rs");
    for part in [
        ".h(rems_from_px(FIELD_HEIGHT))",
        ".px(rems_from_px(FIELD_PAD_X))",
        ".rounded(rems_from_px(FIELD_RADIUS))",
        "self.title.focus_handle(cx).contains_focused(window, cx)",
        "colors.border_focused",
    ] {
        assert!(source.contains(part), "the Title box lacks {part}");
    }
    let labels = include_str!("label_picker.rs");
    for part in [
        ".min_h(rems_from_px(FIELD_HEIGHT))",
        ".px(rems_from_px(FIELD_PAD_X))",
        ".rounded(rems_from_px(FIELD_RADIUS))",
    ] {
        assert!(labels.contains(part), "the Labels box lacks {part}");
    }
}
