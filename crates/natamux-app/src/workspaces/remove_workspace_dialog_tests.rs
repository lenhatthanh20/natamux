//! The Remove workspace dialog and the Remove finished confirm name the files git ignores, which
//! go with the folder. The fake's T-0139 has two.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use gpui::TestAppContext;

use super::*;
use crate::app::source::Source;
use crate::app::test_views::{self, Counted};
use crate::components::confirm::ConfirmDialog;
use crate::workspaces::remove_finished;

const LINE: &str = "Files that git ignores go too: ";

fn dashboard(cx: &mut TestAppContext) -> Entity<Dashboard> {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    dashboard
}

fn task(dashboard: &Entity<Dashboard>, id: &str, cx: &TestAppContext) -> Task {
    dashboard
        .read_with(cx, |dashboard, _| dashboard.data.task(id).cloned())
        .expect("a task of the fake")
}

#[gpui::test]
fn names_the_ignored_files_and_does_not_wait_for_them(cx: &mut TestAppContext) {
    let dashboard = dashboard(cx);
    for (id, expected) in [
        ("T-0139", Some(format!("{LINE}.env, dev.sqlite."))),
        ("T-0143", None),
    ] {
        let task = task(&dashboard, id, cx);
        let dialog = cx.new(|cx| RemoveWorkspaceDialog::new(dashboard.clone(), task, false, cx));
        dialog.read_with(cx, |dialog, _| assert_eq!(dialog.ignored, None));

        cx.run_until_parked();

        dialog.read_with(cx, |dialog, _| assert_eq!(dialog.ignored, expected));
    }
}

#[gpui::test]
fn the_finished_confirm_names_the_task_of_each_ignored_file(cx: &mut TestAppContext) {
    let dashboard = dashboard(cx);
    let finished = [Arc::new(task(&dashboard, "T-0139", cx))];
    let (_root, cx) = cx.add_window_view(|_, cx| {
        DialogLayer::init(cx);
        Counted { draws: 0 }
    });
    cx.update(|window, cx| {
        remove_finished::open(&dashboard, "natamux".into(), &finished, window, cx);
    });

    cx.run_until_parked();

    let dialog = cx.update(|_, cx| DialogLayer::top_view(cx)).unwrap();
    let dialog = dialog.downcast::<ConfirmDialog>().ok().unwrap();
    dialog.read_with(cx, |dialog, _| {
        let text: &str = dialog.confirm.description.as_ref();
        let line = format!("{LINE}T-0139 (.env, dev.sqlite).");
        assert!(text.ends_with(&line), "{text}");
        assert!(text.starts_with("This deletes the worktree folders"));
    });
}
