//! Only an open and a key move scroll the tree; a later build keeps where the user scrolled.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use gpui::{ListOffset, TestAppContext};
use ui::prelude::*;

use super::WorkspaceTree;
use crate::app::dashboard::Dashboard;
use crate::app::source::Source;
use crate::app::test_views;
use crate::sidebar::tree_model::Line;

/// T-0438 review: a card opened off screen was held at the top until its terminal rows came, so
/// a wheel scroll in that time was pulled back to the card at the next build.
#[gpui::test]
fn a_wheel_scroll_after_an_open_stays_at_the_next_build(cx: &mut TestAppContext) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let shown = dashboard.clone();
    let (tree, cx) = cx.add_window_view(move |_, cx| WorkspaceTree::new(shown, cx));
    cx.run_until_parked();
    let (id, last) = tree.read_with(cx, |tree, _| {
        let lines = &tree.model.as_ref().unwrap().lines;
        let id = lines
            .iter()
            .find_map(|line| match line {
                Line::Task { task, .. } => Some(task.id.clone()),
                _ => None,
            })
            .unwrap();
        (id, lines.len() - 1)
    });
    tree.update(cx, |tree, cx| {
        tree.list.scroll_to(ListOffset {
            item_ix: last,
            offset_in_item: px(0.),
        });
        cx.notify();
    });
    cx.run_until_parked();
    // No terminal rows yet, and the builds run before any read of them can come.
    dashboard.update(cx, |dashboard, cx| {
        dashboard.data.terminals.remove(&id);
        dashboard.open_shell(&id, None, cx);
    });
    // The wheel moves the list, then another change builds the lines again. All in one update,
    // so no frame moves the list in between.
    let (top, after) = tree.update(cx, |tree, cx| {
        tree.build_model(cx);
        let last = tree.model.as_ref().unwrap().lines.len() - 1;
        tree.list.scroll_to(ListOffset {
            item_ix: last,
            offset_in_item: px(0.),
        });
        let top = tree.list.logical_scroll_top();
        tree.model_fresh = false;
        tree.build_model(cx);
        (top, tree.list.logical_scroll_top())
    });
    assert_eq!(
        (after.item_ix, after.offset_in_item),
        (top.item_ix, top.offset_in_item)
    );
}
