//! Workflow tests T3 and the focus part of T6 (plan 7.5), in the app's root view on the fake
//! daemon: the single keys type into the text boxes of the details panel (its own, and the commit
//! box and doc edit box of the docked Changes and Docs views) and the sidebar tree and call no
//! daemon; outside a box `a` approves the selected task once; a focus moved with
//! `window.focus` turns `not_editing` of the cached details panel off and on.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use gpui::{Entity, FocusHandle, Focusable, TestAppContext, VisualTestContext};
use natamux_proto::tasks::task::TaskState;

use super::Root;
use crate::app::dashboard::{Dashboard, SavedView};
use crate::app::fake_daemon;
use crate::app::settings_rules::{SettingsFocus, SettingsPage};
use crate::app::shortcuts;
use crate::app::shots_files::doc_draft;
use crate::app::source::Source;
use crate::app::status_menu::Pick;
use crate::app::test_driver::{press, text_of, type_text};
use crate::app::test_views::{self, PROJECT};
use crate::app::view_rules::DetailsView;
use crate::components::dialog::DialogLayer;
use crate::sidebar::workspace_tree::WorkspaceTree;
use crate::tasks::details_panel::DetailsPanel;
use crate::tasks::task_view::TaskView;
use crate::text_view::text_box::TextBox;

/// The single keys of the lists and the details panel (`a r e i c n j k / ?`).
const SINGLE_KEYS: &str = "areicnjk/?";
/// In review in the fake, so `a` approves it.
pub(crate) const REVIEWED: &str = "T-0143";

/// The root view as `window::open` makes it, with the reviewed task chosen and its details shown.
/// Other flow tests that need Root's key handlers start here too.
pub(crate) fn root(
    cx: &mut TestAppContext,
) -> (Entity<Root>, Entity<Dashboard>, &mut VisualTestContext) {
    test_views::init(cx);
    cx.update(shortcuts::bind);
    let (root, cx) = cx.add_window_view(|window, cx| {
        let source = Ok(Arc::new(Source::FakeDaemon));
        Root::new(source, SavedView::default(), window, cx)
    });
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let dashboard = root.read_with(cx, |root, _| root.dashboard.clone());
    dashboard.update(cx, |dashboard, cx| {
        dashboard.choose(REVIEWED, cx);
        dashboard.set_details_view(DetailsView::Details, cx);
    });
    cx.run_until_parked();
    (root, dashboard, cx)
}

/// The views of the root that the flow tests drive.
pub(crate) struct Parts {
    pub details: Entity<DetailsPanel>,
    pub tasks: Entity<TaskView>,
    pub tree: Entity<WorkspaceTree>,
}

pub(crate) fn parts(root: &Entity<Root>, cx: &mut VisualTestContext) -> Parts {
    root.read_with(cx, |root, cx| Parts {
        details: root.details.clone(),
        tasks: root.tasks.clone(),
        tree: root.sidebar.read(cx).tree().clone(),
    })
}

fn handle_of(view: &impl Focusable, cx: &mut VisualTestContext) -> FocusHandle {
    cx.update(|_, cx| view.focus_handle(cx))
}

fn focus(handle: &FocusHandle, cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.focus(handle, cx));
    cx.run_until_parked();
}

/// Whether the details panel's key context has `not_editing`; None when the focus is not in it.
pub(crate) fn not_editing(cx: &mut VisualTestContext) -> Option<bool> {
    cx.update(|window, _| {
        let stack = window.context_stack();
        let details = stack
            .iter()
            .find(|context| context.contains("NatamuxDetails"));
        details.map(|context| context.contains("not_editing"))
    })
}

/// What the single keys did besides typing: daemon calls, an open dialog, another task shown.
fn side_effects(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) -> Vec<String> {
    let mut found = Vec::new();
    let sent = fake_daemon::shared().sent();
    if !sent.is_empty() {
        found.push(format!("daemon calls {sent:?}"));
    }
    if cx.update(|_, cx| DialogLayer::is_open(cx)) {
        found.push("a dialog opened".into());
    }
    let shown = dashboard.read_with(cx, |dashboard, _| {
        dashboard.details_task().map(|task| task.id.clone())
    });
    if shown.as_deref() != Some(REVIEWED) {
        found.push(format!("the details show {shown:?}"));
    }
    found
}

/// Types the single keys into the emptied box; the text it has when it is not just them.
fn typed_into(text_box: &TextBox, cx: &mut VisualTestContext) -> Option<String> {
    let handle = handle_of(text_box, cx);
    focus(&handle, cx);
    press(cx, "mod-a backspace");
    type_text(cx, SINGLE_KEYS);
    let text = text_of(text_box, cx);
    (text != SINGLE_KEYS).then_some(text)
}

#[gpui::test]
fn t3_single_keys_type_into_the_boxes_of_the_details_panel(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root(cx);
    let details = root.read_with(cx, |root, _| root.details.clone());
    let mut wrong = Vec::new();
    let (subtask, _) = details.read_with(cx, |details, cx| details.boxes(cx));
    if let Some(text) = typed_into(&subtask, cx) {
        wrong.push(format!("subtask: has {text:?}"));
    }

    details.update(cx, |details, cx| details.start_edit(cx));
    cx.run_until_parked();
    let (_, form) = details.read_with(cx, |details, cx| details.boxes(cx));
    assert_eq!(form.len(), 4, "the edit form did not open");
    let names = ["title", "notes", "labels", "depends on"];
    for (name, text_box) in names.into_iter().zip(form) {
        if let Some(text) = typed_into(&text_box, cx) {
            wrong.push(format!("{name}: has {text:?}"));
        }
    }
    wrong.extend(side_effects(&dashboard, cx));
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// Opens the reviewed task's workspace with `view` in the docked details panel.
fn dock(dashboard: &Entity<Dashboard>, view: DetailsView, cx: &mut VisualTestContext) {
    dashboard.update(cx, |dashboard, cx| {
        dashboard.open(REVIEWED, cx);
        dashboard.set_details_view(view, cx);
        dashboard.set_details_open(true, cx);
    });
    cx.run_until_parked();
}

/// M510: the box sits under the panel's NatamuxDetails, so `a` typed in it approved the task and
/// `e` opened the edit form. The draft also stays when another task shows for a while.
#[gpui::test]
fn t3_single_keys_type_into_the_commit_box_of_the_docked_changes(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root(cx);
    dock(&dashboard, DetailsView::Changes, cx);
    let commit_box = |cx: &mut VisualTestContext| {
        let commit = root.read_with(cx, |root, cx| {
            let changes = root.workspace_view().read(cx).changes_view().clone();
            changes.read(cx).commit_box()
        });
        commit.expect("the docked Changes view drew no commit box")
    };
    let commit = commit_box(cx);
    let mut wrong = Vec::new();
    if let Some(text) = typed_into(&commit, cx) {
        wrong.push(format!("commit box: has {text:?}"));
    }
    wrong.extend(side_effects(&dashboard, cx));
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));

    dashboard.update(cx, |dashboard, cx| dashboard.open("T-0141", cx));
    cx.run_until_parked();
    dashboard.update(cx, |dashboard, cx| dashboard.open(REVIEWED, cx));
    cx.run_until_parked();
    let back = commit_box(cx);
    assert_eq!(text_of(&back, cx), SINGLE_KEYS);
}

#[gpui::test]
fn t3_single_keys_type_into_the_doc_edit_box_of_the_docked_docs(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root(cx);
    let spec = "spec.md";
    cx.update(|_, cx| doc_draft(REVIEWED, spec, cx));
    dock(&dashboard, DetailsView::Progress, cx);
    dashboard.update(cx, |dashboard, cx| {
        dashboard.open_stage_file(REVIEWED, spec, cx)
    });
    cx.run_until_parked();
    let docs = root.read_with(cx, |root, cx| {
        root.workspace_view().read(cx).docs().cloned()
    });
    let edit = docs.and_then(|docs| docs.read_with(cx, |docs, _| docs.edit_box()));
    let edit = edit.expect("the Docs view drew no edit box");
    let mut wrong = Vec::new();
    if let Some(text) = typed_into(&edit, cx) {
        wrong.push(format!("doc edit box: has {text:?}"));
    }
    // The panel shows only the list; the picked file and its edit box are drawn in main, outside
    // the panel's NatamuxDetails context.
    let context = not_editing(cx);
    if context.is_some() {
        wrong.push(format!("not_editing of the panel: {context:?}"));
    }
    wrong.extend(side_effects(&dashboard, cx));
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[gpui::test]
fn t3_single_keys_type_into_the_rename_box_of_the_tree(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root(cx);
    let tree = root.read_with(cx, |root, cx| root.sidebar.read(cx).tree().clone());
    tree.update_in(cx, |tree, window, cx| tree.focus_task(REVIEWED, window, cx));
    cx.run_until_parked();
    press(cx, "f2");
    type_text(cx, SINGLE_KEYS);
    press(cx, "enter");
    let title = dashboard.read_with(cx, |dashboard, _| {
        dashboard.data.task(REVIEWED).map(|task| task.title.clone())
    });
    assert_eq!(title.as_deref(), Some(SINGLE_KEYS));
    let found = side_effects(&dashboard, cx);
    assert!(found.is_empty(), "{found:?}");
}

#[gpui::test]
fn t3_a_outside_a_box_approves_the_selected_task_once(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root(cx);
    let tasks = root.read_with(cx, |root, _| root.tasks.clone());
    let table = handle_of(&tasks, cx);
    focus(&table, cx);
    press(cx, "a");
    let sent = fake_daemon::shared().sent();
    assert_eq!(
        sent,
        [(REVIEWED.to_string(), "review.approved".to_string())]
    );
    let state = dashboard.read_with(cx, |dashboard, _| {
        dashboard.data.task(REVIEWED).map(|task| task.state)
    });
    assert_eq!(state, Some(TaskState::Done));
}

#[gpui::test]
fn t6_window_focus_turns_not_editing_of_the_cached_details_panel_off_and_on(
    cx: &mut TestAppContext,
) {
    let (root, _, cx) = root(cx);
    let details = root.read_with(cx, |root, _| root.details.clone());
    let (subtask, _) = details.read_with(cx, |details, cx| details.boxes(cx));
    let in_box = handle_of(&subtask, cx);
    let panel = handle_of(&details, cx);
    let mut seen = Vec::new();
    for handle in [&in_box, &panel, &in_box] {
        focus(handle, cx);
        seen.push(not_editing(cx));
    }
    assert_eq!(seen, [Some(false), Some(true), Some(false)]);
}

/// T-0444 AC 8 and 9: the task list shown again asks the sidebar to show the card of a task
/// opened while it was hidden, and only then; a hide and show alone keeps the scroll.
#[gpui::test]
fn the_task_list_shown_again_reveals_a_task_opened_while_it_was_hidden(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root(cx);
    let tree = parts(&root, cx).tree;
    dashboard.update(cx, |dashboard, cx| dashboard.open(REVIEWED, cx));
    cx.run_until_parked();
    let requests = |cx: &mut VisualTestContext| {
        dashboard.read_with(cx, |dashboard, _| dashboard.reveal_request)
    };
    let show = |open: bool, cx: &mut VisualTestContext| {
        dashboard.update(cx, |dashboard, cx| dashboard.set_sidebar_open(open, cx));
        cx.run_until_parked();
    };
    let top = |cx: &mut VisualTestContext| {
        let top = tree.read_with(cx, |tree, _| tree.list_state().logical_scroll_top());
        (top.item_ix, top.offset_in_item)
    };
    let before = (requests(cx), top(cx));
    show(false, cx);
    show(true, cx);
    assert_eq!((requests(cx), top(cx)), before);

    show(false, cx);
    dashboard.update(cx, |dashboard, cx| dashboard.open("T-0141", cx));
    cx.run_until_parked();
    show(true, cx);
    assert_eq!(requests(cx), before.0 + 1);
}

/// Regression: a view that is no longer drawn but still held kept the focus, and a pick in the
/// macOS menu bar item started there and reached no handler.
#[gpui::test]
fn a_menu_bar_pick_runs_when_the_focus_is_in_a_view_that_went(cx: &mut TestAppContext) {
    let (root, _dashboard, cx) = root(cx);
    let gone = cx.update(|_, cx| cx.focus_handle());
    cx.update(|window, cx| window.focus(&gone, cx));
    cx.run_until_parked();

    root.update_in(cx, |root, window, cx| {
        root.menu_pick(Pick::NewTask, window, cx)
    });
    cx.run_until_parked();
    assert!(cx.update(|_, cx| DialogLayer::is_open(cx)));
}

/// T-0519 M138: with the focus in the search box, where Settings opens, the key opened Settings
/// again and left it on screen.
#[gpui::test]
fn the_settings_key_closes_settings_from_its_search_box(cx: &mut TestAppContext) {
    let (_root, dashboard, cx) = root(cx);
    dashboard.update(cx, |dashboard, cx| {
        dashboard.open_settings(None, SettingsFocus::Search, cx)
    });
    cx.run_until_parked();
    let in_search = cx.update(|window, _| {
        let stack = window.context_stack();
        let inside = |name: &str| stack.iter().any(|context| context.contains(name));
        inside(shortcuts::SETTINGS_CONTEXT) && inside("Editor")
    });
    assert!(in_search, "the search box did not take the focus");

    press(cx, "mod-,");
    assert!(dashboard.read_with(cx, |dashboard, _| dashboard.settings.is_none()));
}

/// T-0519 review 18: a stage row has a key context of its own, deeper than the popup's.
#[gpui::test]
fn the_settings_key_closes_settings_from_a_stage_row(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root(cx);
    dashboard.update(cx, |dashboard, cx| {
        let page = SettingsPage::Project(PROJECT.to_owned());
        dashboard.open_settings(Some(page), SettingsFocus::Page, cx)
    });
    cx.run_until_parked();
    let page = root.read_with(cx, |root, cx| {
        let settings = root.settings_view().read(cx);
        settings.project_page(PROJECT).expect("made")
    });
    let (_, list) = page.read_with(cx, |page, _| page.stage_parts().expect("read"));
    let rows = list.read_with(cx, |list, _| list.row_focuses());
    let (_, row) = rows.first().expect("a stage row");
    focus(row, cx);
    let in_list = cx.update(|window, _| {
        let stack = window.context_stack();
        stack.iter().any(|context| context.contains("StageList"))
    });
    assert!(in_list, "the stage row did not take the focus");

    press(cx, "mod-,");
    assert!(dashboard.read_with(cx, |dashboard, _| dashboard.settings.is_none()));
}
