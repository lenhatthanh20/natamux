//! Regression (T-0514 W1): with no tasks the Welcome page shows, and its Add task and Start a
//! task buttons, and the `n` and `c` keys, did nothing. The window starts with the focus on the
//! task list (`window::open`), which the Welcome page replaces.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use gpui::{Entity, FocusHandle, Focusable, TestAppContext, VisualTestContext};

use super::Root;
use crate::app::dashboard::SavedView;
use crate::app::fake_daemon::{self, FakeLink};
use crate::app::shortcuts;
use crate::app::source::Source;
use crate::app::test_driver::{click_on, press};
use crate::app::test_views;
use crate::components::dialog::DialogLayer;
use crate::tasks::add_task_dialog::AddTaskDialog;
use crate::workspaces::new_workspace_dialog::NewWorkspaceDialog;

/// The root view as `window::open` makes it on a fake with projects and no tasks.
fn welcome(cx: &mut TestAppContext) -> (Entity<Root>, &mut VisualTestContext) {
    fake_daemon::shared().set_up(FakeLink::Live, false, true);
    test_views::init(cx);
    cx.update(shortcuts::bind);
    let (root, cx) = cx.add_window_view(|window, cx| {
        let source = Ok(Arc::new(Source::FakeDaemon));
        Root::new(source, SavedView::default(), window, cx)
    });
    cx.update(|window, _| window.activate_window());
    list_focus(&root, cx);
    assert!(cx.debug_bounds("tasks-empty-add").is_some(), "no welcome");
    (root, cx)
}

fn list_focus(root: &Entity<Root>, cx: &mut VisualTestContext) -> FocusHandle {
    let tasks = root.read_with(cx, |root, _| root.tasks.clone());
    let handle = tasks.read_with(cx, |tasks, cx| tasks.focus_handle(cx));
    cx.update(|window, cx| window.focus(&handle, cx));
    cx.run_until_parked();
    handle
}

/// Whether the dialog on top is a `V`; then it closes, and the focus goes back to the list.
fn opened<V: 'static>(root: &Entity<Root>, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    let top = cx.update(|_, cx| DialogLayer::top_view(cx));
    let open = top.is_some_and(|view| view.downcast::<V>().is_ok());
    for _ in 0..3 {
        if !cx.update(|_, cx| DialogLayer::is_open(cx)) {
            break;
        }
        press(cx, "escape");
        cx.run_until_parked();
    }
    list_focus(root, cx);
    open
}

#[gpui::test]
fn the_welcome_buttons_and_keys_open_their_dialogs(cx: &mut TestAppContext) {
    let (root, cx) = welcome(cx);
    click_on(cx, "tasks-empty-add");
    let add_click = opened::<AddTaskDialog>(&root, cx);
    press(cx, "n");
    let add_key = opened::<AddTaskDialog>(&root, cx);
    click_on(cx, "tasks-empty-start");
    let start_click = opened::<NewWorkspaceDialog>(&root, cx);
    press(cx, "c");
    let start_key = opened::<NewWorkspaceDialog>(&root, cx);
    assert_eq!(
        (add_click, add_key, start_click, start_key),
        (true, true, true, true),
        "(Add task click, n, Start a task click, c)"
    );
}
