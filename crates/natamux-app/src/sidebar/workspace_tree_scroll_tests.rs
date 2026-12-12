//! Only a reveal (a notification click, T-0444) and a key move scroll the tree; an open and a
//! later build keep where the user scrolled.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use gpui::{Entity, ListOffset, Pixels, TestAppContext, VisualTestContext};
use natamux_client::DashboardEvent;
use natamux_proto::tasks::task::{Task, TaskState};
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

/// Tasks added to the fake's, so the list is longer than the window.
const MORE: usize = 80;

/// A tree of the fake's tasks and `MORE` running ones in a window.
fn long_tree(
    cx: &mut TestAppContext,
) -> (
    Entity<Dashboard>,
    Entity<WorkspaceTree>,
    &mut VisualTestContext,
) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    dashboard.update(cx, |dashboard, cx| {
        let mut tasks: Vec<Task> = dashboard
            .data
            .tasks
            .iter()
            .map(|task| (**task).clone())
            .collect();
        let base = tasks
            .iter()
            .find(|task| task.parent_id.is_none() && task.repo.is_some())
            .cloned()
            .unwrap();
        tasks.extend((0..MORE).map(|n| Task {
            id: format!("T-7{n:03}"),
            title: format!("More {n}"),
            state: TaskState::Running,
            ..base.clone()
        }));
        dashboard.take_event(DashboardEvent::Tasks(tasks), cx);
    });
    cx.run_until_parked();
    let shown = dashboard.clone();
    let (tree, cx) = cx.add_window_view(move |_, cx| WorkspaceTree::new(shown, cx));
    cx.run_until_parked();
    (dashboard, tree, cx)
}

fn line_of(tree: &Entity<WorkspaceTree>, id: &str, cx: &mut VisualTestContext) -> usize {
    tree.read_with(cx, |tree, _| {
        tree.line_index(&format!("task:{id}")).unwrap()
    })
}

fn top(tree: &Entity<WorkspaceTree>, cx: &mut VisualTestContext) -> (usize, Pixels) {
    let top = tree.read_with(cx, |tree, _| tree.list.logical_scroll_top());
    (top.item_ix, top.offset_in_item)
}

fn scroll_to(tree: &Entity<WorkspaceTree>, line: usize, cx: &mut VisualTestContext) {
    tree.update(cx, |tree, cx| {
        tree.list.scroll_to(ListOffset {
            item_ix: line,
            offset_in_item: px(0.),
        });
        cx.notify();
    });
    cx.run_until_parked();
}

/// The task cards on screen now, by line.
fn shown_tasks(tree: &Entity<WorkspaceTree>, cx: &mut VisualTestContext) -> Vec<String> {
    tree.read_with(cx, |tree, _| {
        let view = tree.list.viewport_bounds();
        let model = tree.model.as_ref().unwrap();
        (0..model.lines.len())
            .filter(|&line| {
                tree.list
                    .bounds_for_item(line)
                    .is_some_and(|card| card.top() >= view.top() && card.bottom() <= view.bottom())
            })
            .filter_map(|line| match &model.lines[line] {
                Line::Task { task, .. } => Some(task.id.clone()),
                _ => None,
            })
            .collect()
    })
}

/// T-0444 AC 1-3: a click on a card, a terminal row or any other open keeps the scroll top.
#[gpui::test]
fn an_open_keeps_the_scroll_top(cx: &mut TestAppContext) {
    let (dashboard, tree, cx) = long_tree(cx);
    scroll_to(&tree, line_of(&tree, "T-7020", cx), cx);
    let before = top(&tree, cx);
    let shown = shown_tasks(&tree, cx);
    let middle = shown[shown.len() / 2].clone();
    let bottom = shown.last().unwrap().clone();
    dashboard.update(cx, |dashboard, cx| dashboard.open(&middle, cx));
    cx.run_until_parked();
    assert_eq!(top(&tree, cx), before);
    dashboard.update(cx, |dashboard, cx| dashboard.open_shell(&bottom, None, cx));
    cx.run_until_parked();
    assert_eq!(top(&tree, cx), before);
    // An open off screen (the palette, the Task table) does not move the list either.
    dashboard.update(cx, |dashboard, cx| dashboard.open("T-7075", cx));
    cx.run_until_parked();
    assert_eq!(top(&tree, cx), before);
}

/// T-0444 AC 4: a notification of a task whose card is all on screen moves nothing.
#[gpui::test]
fn a_reveal_of_a_card_on_screen_keeps_the_scroll_top(cx: &mut TestAppContext) {
    let (dashboard, tree, cx) = long_tree(cx);
    scroll_to(&tree, line_of(&tree, "T-7020", cx), cx);
    let before = top(&tree, cx);
    let shown = shown_tasks(&tree, cx);
    let id = shown[1].clone();
    dashboard.update(cx, |dashboard, cx| {
        dashboard.open(&id, cx);
        dashboard.reveal_open_task(cx);
    });
    cx.run_until_parked();
    assert_eq!(top(&tree, cx), before);
    let stop = tree.read_with(cx, |tree, _| tree.active.clone());
    assert_eq!(stop, Some(format!("task:{id}")));
}

/// T-0444 AC 5 and 7: a notification of the open task, its card below the view: the card's
/// centre goes to the view's centre, not to the top.
#[gpui::test]
fn a_reveal_of_a_card_off_screen_centres_it(cx: &mut TestAppContext) {
    let (dashboard, tree, cx) = long_tree(cx);
    scroll_to(&tree, 0, cx);
    dashboard.update(cx, |dashboard, cx| dashboard.open("T-7040", cx));
    cx.run_until_parked();
    assert_eq!(top(&tree, cx), (0, px(0.)));
    // The task is open already: only the counter changes.
    dashboard.update(cx, |dashboard, cx| dashboard.reveal_open_task(cx));
    cx.run_until_parked();
    let line = line_of(&tree, "T-7040", cx);
    let (card, view) = tree.read_with(cx, |tree, _| {
        let card = tree.list.bounds_for_item(line).unwrap();
        (card, tree.list.viewport_bounds())
    });
    assert!(card.size.height < view.size.height);
    let off = f32::from(card.center().y - view.center().y).abs();
    assert!(off <= 1., "card centre {off} px from the view's centre");
}
