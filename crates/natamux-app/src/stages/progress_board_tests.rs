//! The Progress layout builds only the rows in view, and the three parts of a section scroll
//! together (T-0438, B-S7).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use gpui::{AppContext as _, TestAppContext, point, px};
use natamux_proto::tasks::task::{Task, TaskState};
use serde_json::json;

use super::ProgressBoard;
use crate::app::dashboard::Dashboard;
use crate::app::source::Source;
use crate::app::test_views;

fn running(n: usize) -> Task {
    Task {
        id: format!("T-{n:04}"),
        title: format!("Task {n}"),
        state: TaskState::Running,
        stage: "context".into(),
        stages: vec![json!("context"), json!("spec")],
        ..Task::default()
    }
}

#[gpui::test]
fn three_thousand_rows_build_only_the_rows_in_view_and_share_one_scroll_per_section(
    cx: &mut TestAppContext,
) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    // No project: the settings are not waited for, so the list draws at once.
    dashboard.update(cx, |dashboard, _| dashboard.data.repos.clear());
    let (board, cx) = cx.add_window_view(move |_, cx| ProgressBoard::new(dashboard, cx));
    let tasks: Vec<Arc<Task>> = (0..3000).map(running).map(Arc::new).collect();
    board.update(cx, |board, cx| board.set_rows(tasks, cx));
    cx.run_until_parked();

    let (built, items, handles) = board.read_with(cx, |board, _| {
        (board.built.get(), board.items.len(), board.scrolls.len())
    });
    // A title, a head and 3,000 rows are items, but the list builds a few.
    assert_eq!(items, 3002);
    assert!(built > 0 && built < 100, "built {built} items");
    // The head and every row of the section track the same handle.
    assert_eq!(handles, 1);

    board.update(cx, |board, _| {
        let key = board.shown.first().unwrap().0.key.clone();
        let (head, _) = board.scroll_of(&key);
        let (row, _) = board.scroll_of(&key);
        head.set_offset(point(px(-120.), px(0.)));
        assert_eq!(row.offset().x, px(-120.));
        assert_eq!(board.scroll_of(&key).1, 120.);
    });
}
