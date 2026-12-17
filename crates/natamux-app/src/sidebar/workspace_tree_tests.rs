//! The tree builds its lines again only when what they show changed, and draws again only for
//! the dashboard parts its rows read (T-0223, P2).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use gpui::{Entity, Modifiers, StyleRefinement, TestAppContext, VisualTestContext};
use natamux_client::DashboardEvent;
use natamux_proto::agents::activity::{TaskActivity, TaskUsage};
use natamux_proto::workspaces::workspace::DiffStat;
use ui::prelude::*;

use super::WorkspaceTree;
use crate::app::dashboard::Dashboard;
use crate::app::source::Source;
use crate::app::test_views;
use crate::sidebar::task_card::{GLYPH_COLUMN, HEAD_GAP};
use crate::sidebar::tree_model::{Line, NEXT_LABEL_CALLS};

/// The sidebar caches the tree as Root caches the sidebar.
struct Host {
    tree: Entity<WorkspaceTree>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.tree.clone().cached(full()))
    }
}

fn full() -> StyleRefinement {
    StyleRefinement::default().size_full()
}

fn sidebar_tree(
    cx: &mut TestAppContext,
) -> (
    Entity<Dashboard>,
    Entity<WorkspaceTree>,
    &mut VisualTestContext,
) {
    let (_, dashboard, tree, cx) = hosted_tree(cx);
    (dashboard, tree, cx)
}

fn hosted_tree(
    cx: &mut TestAppContext,
) -> (
    Entity<Host>,
    Entity<Dashboard>,
    Entity<WorkspaceTree>,
    &mut VisualTestContext,
) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let shown = dashboard.clone();
    let (host, cx) = cx.add_window_view(move |_, cx| Host {
        tree: cx.new(|cx| WorkspaceTree::new(shown, cx)),
    });
    cx.run_until_parked();
    let tree = host.read_with(cx, |host, _| host.tree.clone());
    (host, dashboard, tree, cx)
}

fn send(dashboard: &Entity<Dashboard>, event: DashboardEvent, cx: &mut VisualTestContext) {
    dashboard.update(cx, |dashboard, cx| dashboard.take_event(event, cx));
    cx.run_until_parked();
}

/// The builds of the lines and the draws of the tree.
fn counts(tree: &Entity<WorkspaceTree>, cx: &mut VisualTestContext) -> (usize, usize) {
    tree.read_with(cx, |tree, _| (tree.builds, tree.draws))
}

#[gpui::test]
fn usage_builds_and_draws_nothing_but_diff_stats_draw_without_a_build(cx: &mut TestAppContext) {
    let (dashboard, tree, cx) = sidebar_tree(cx);
    let before = counts(&tree, cx);
    assert!(before.0 > 0 && before.1 > 0, "the tree never drew");
    let usage = TaskUsage {
        tokens: 99,
        ..TaskUsage::default()
    };
    send(
        &dashboard,
        DashboardEvent::Usage([("T-0146".to_string(), usage)].into()),
        cx,
    );
    assert_eq!(counts(&tree, cx), before);
    let stat = DiffStat {
        files: 3,
        added: 40,
        removed: 2,
    };
    send(
        &dashboard,
        DashboardEvent::DiffStats([("T-0146".to_string(), stat)].into()),
        cx,
    );
    let (builds, draws) = counts(&tree, cx);
    assert_eq!(builds, before.0);
    assert!(draws > before.1);
    let shown = tree.update_in(cx, |tree, window, cx| tree.snapshot(window, cx).diff_stats);
    assert_eq!(shown.get("T-0146"), Some(&stat));
}

#[gpui::test]
fn a_selection_or_a_panel_width_builds_and_draws_nothing(cx: &mut TestAppContext) {
    let (dashboard, tree, cx) = sidebar_tree(cx);
    let before = counts(&tree, cx);
    dashboard.update(cx, |dashboard, cx| {
        dashboard.select(Some("T-0146".into()), cx);
        dashboard.set_sidebar_width(300.0, cx);
        dashboard.set_details_width(400.0, cx);
    });
    cx.run_until_parked();
    assert_eq!(counts(&tree, cx), before);
}

#[gpui::test]
fn the_parent_drawing_again_does_not_draw_the_tree_but_a_new_title_does(cx: &mut TestAppContext) {
    let (host, dashboard, tree, cx) = hosted_tree(cx);
    let before = counts(&tree, cx);
    host.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert_eq!(counts(&tree, cx), before);
    let mut task = dashboard.read_with(cx, |dashboard, _| (*dashboard.data.tasks[0]).clone());
    task.title = "A new title".into();
    send(&dashboard, DashboardEvent::TaskChanged(Box::new(task)), cx);
    assert!(counts(&tree, cx).1 > before.1);
}

#[gpui::test]
fn the_running_glyph_follows_terminals_and_activity(cx: &mut TestAppContext) {
    let (dashboard, tree, cx) = sidebar_tree(cx);
    let (builds, draws) = counts(&tree, cx);

    // A new terminal: the rows under the task are built again.
    let held = dashboard.read_with(cx, |dashboard, _| dashboard.data.terminals.clone());
    let mut list = held.get("T-0146").cloned().unwrap_or_default();
    list.terminals.push("Terminal 9".into());
    let terminals = DashboardEvent::Terminals {
        task_id: "T-0146".into(),
        terminals: list,
    };
    send(&dashboard, terminals, cx);
    let (built, drawn) = counts(&tree, cx);
    assert!(built > builds && drawn > draws);

    // A new line of an agent: the same lines, drawn again.
    let mut activity = dashboard.read_with(cx, |dashboard, _| dashboard.data.activity.clone());
    activity.insert("T-9999".into(), TaskActivity::new());
    send(&dashboard, DashboardEvent::Activity(activity), cx);
    let (rebuilt, redrawn) = counts(&tree, cx);
    assert_eq!(rebuilt, built);
    assert!(redrawn > drawn);
}

/// The builds of the rows' snapshot and the draws of the tree.
fn snapshots(tree: &Entity<WorkspaceTree>, cx: &mut VisualTestContext) -> (usize, usize) {
    tree.read_with(cx, |tree, _| (tree.memo.builds, tree.draws))
}

#[gpui::test]
fn the_snapshot_is_read_again_only_when_an_input_changed(cx: &mut TestAppContext) {
    let (dashboard, tree, cx) = sidebar_tree(cx);
    let (built, drawn) = snapshots(&tree, cx);
    assert!(built > 0);

    // A bare notify, as a motion tick or a hover does: drawn, not read again.
    tree.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let (same, redrawn) = snapshots(&tree, cx);
    assert!(redrawn > drawn);
    assert_eq!(same, built);

    let mut task = dashboard.read_with(cx, |dashboard, _| (*dashboard.data.tasks[0]).clone());
    task.title = "A new title".into();
    send(&dashboard, DashboardEvent::TaskChanged(Box::new(task)), cx);
    let (after_title, _) = snapshots(&tree, cx);
    assert!(after_title > same);

    dashboard.update(cx, |dashboard, cx| {
        dashboard.set_fold("task:T-0141", true, cx)
    });
    cx.run_until_parked();
    let (after_fold, _) = snapshots(&tree, cx);
    assert!(after_fold > after_title);

    tree.update_in(cx, |tree, window, cx| window.focus(&tree.focus, cx));
    cx.run_until_parked();
    let (after_focus, _) = snapshots(&tree, cx);
    assert!(after_focus > after_fold);

    tree.update(cx, |tree, cx| tree.on_clock(cx));
    cx.run_until_parked();
    let (after_clock, _) = snapshots(&tree, cx);
    assert!(after_clock > after_focus);
}

#[gpui::test]
fn a_pin_still_builds_the_tree_again(cx: &mut TestAppContext) {
    let (dashboard, tree, cx) = sidebar_tree(cx);
    let (builds, _) = counts(&tree, cx);
    dashboard.update(cx, |dashboard, cx| dashboard.toggle_pin("T-0146", cx));
    cx.run_until_parked();
    assert!(counts(&tree, cx).0 > builds);
}

#[gpui::test]
fn the_task_ids_switch_shows_the_ids_at_once(cx: &mut TestAppContext) {
    let (dashboard, tree, cx) = sidebar_tree(cx);
    let shown = |tree: &Entity<WorkspaceTree>, cx: &mut VisualTestContext| {
        tree.update_in(cx, |tree, window, cx| tree.snapshot(window, cx).show_ids)
    };
    assert!(!shown(&tree, cx));
    let (_, draws) = counts(&tree, cx);
    dashboard.update(cx, |dashboard, cx| dashboard.toggle_sidebar_ids(cx));
    cx.run_until_parked();
    assert!(counts(&tree, cx).1 > draws);
    assert!(shown(&tree, cx));
}

#[gpui::test]
fn the_card_head_centers_the_glyph_on_the_title(cx: &mut TestAppContext) {
    // Top-aligned, the 14 px glyph sat ~3 px above the 13 px title (T-0251).
    let (dashboard, _, cx) = sidebar_tree(cx);
    let centres = |cx: &mut VisualTestContext| {
        let glyph = cx
            .debug_bounds("glyph-T-0141")
            .expect("the card glyph was not drawn");
        let title = cx
            .debug_bounds("title-T-0141")
            .expect("the card title was not drawn");
        (glyph.center().y, title.center().y)
    };
    let (glyph, title) = centres(cx);
    assert!(
        (glyph - title).abs() <= px(1.0),
        "closed: the glyph at {glyph:?} is off the title at {title:?}"
    );

    // Open, the glyph must stay on the title's first line.
    dashboard.update(cx, |dashboard, cx| {
        dashboard.set_fold("task:T-0141", true, cx)
    });
    cx.run_until_parked();
    let (glyph, title) = centres(cx);
    assert!(
        (glyph - title).abs() <= px(1.5),
        "open: the glyph at {glyph:?} is off the title at {title:?}"
    );
}

#[gpui::test]
fn opening_a_card_keeps_its_header_bounds(cx: &mut TestAppContext) {
    let (dashboard, _, cx) = sidebar_tree(cx);
    let offsets = |cx: &mut VisualTestContext| {
        let card = cx.debug_bounds("card-T-0141").expect("card was not drawn");
        let glyph = cx
            .debug_bounds("glyph-T-0141")
            .expect("glyph was not drawn");
        let title = cx
            .debug_bounds("title-T-0141")
            .expect("title was not drawn");
        let right = cx
            .debug_bounds("right-T-0141")
            .expect("right slot was not drawn");
        [
            f32::from(glyph.left() - card.left()),
            f32::from(glyph.top() - card.top()),
            f32::from(glyph.right() - glyph.left()),
            f32::from(title.left() - card.left()),
            f32::from(title.top() - card.top()),
            f32::from(card.right() - right.right()),
            f32::from(right.top() - card.top()),
        ]
    };
    let closed = offsets(cx);
    dashboard.update(cx, |dashboard, cx| {
        dashboard.set_fold("task:T-0141", true, cx)
    });
    cx.run_until_parked();
    let open = offsets(cx);
    for (index, (before, after)) in closed.into_iter().zip(open).enumerate() {
        assert!(
            (before - after).abs() <= 1.0,
            "header bound {index} moved from {before} to {after}"
        );
    }
}

#[gpui::test]
fn the_open_card_lines_share_one_left_edge(cx: &mut TestAppContext) {
    // The chips and the branch started under the glyph, the agent icon 6 px right of the title
    // (T-0253). Terminal rows are the task's children, so their dot column starts at the title
    // edge and their content one glyph column further (T-0255).
    let (dashboard, _, cx) = sidebar_tree(cx);
    dashboard.update(cx, |dashboard, cx| {
        dashboard.set_fold("task:T-0141", true, cx)
    });
    cx.run_until_parked();
    // `debug_bounds` takes only a `&'static str`, so the selectors are literals.
    let bounds = |name: &'static str, cx: &mut VisualTestContext| {
        cx.debug_bounds(name)
            .unwrap_or_else(|| panic!("{name} was not drawn"))
    };
    let edge = bounds("title-T-0141", cx).left();
    for name in [
        "chips-T-0141",
        "branch-T-0141",
        "waiting-T-0141",
        "agent:T-0141:shell:1-glyph",
    ] {
        let left = bounds(name, cx).left();
        assert!(
            (left - edge).abs() <= px(1.0),
            "{name} starts at {}, the title at {}",
            f32::from(left),
            f32::from(edge)
        );
    }
    let content = bounds("agent:T-0141:shell:1-content", cx).left();
    let indent = px(GLYPH_COLUMN + HEAD_GAP);
    assert!(
        (content - edge - indent).abs() <= px(1.0),
        "the terminal row content starts at {}, want {} (title {} + {})",
        f32::from(content),
        f32::from(edge + indent),
        f32::from(edge),
        f32::from(indent)
    );
}

#[gpui::test]
fn the_card_head_ends_with_the_age_and_no_buttons(cx: &mut TestAppContext) {
    // The hover "..." and fold buttons kept their room even when hidden (T-0254).
    let (dashboard, _, cx) = sidebar_tree(cx);
    let gap = |cx: &mut VisualTestContext| {
        let card = cx
            .debug_bounds("card-T-0141")
            .expect("the card was not drawn");
        let right = cx
            .debug_bounds("right-T-0141")
            .expect("the age label was not drawn");
        card.right() - right.right()
    };
    // Only the right padding (8 or 9 px) and the 1 px border; one button alone is 16 px or more.
    let closed = gap(cx);
    assert!(
        closed <= px(14.0),
        "closed: {} px after the age",
        f32::from(closed)
    );
    dashboard.update(cx, |dashboard, cx| {
        dashboard.set_fold("task:T-0141", true, cx)
    });
    cx.run_until_parked();
    let open = gap(cx);
    assert!(
        open <= px(14.0),
        "open: {} px after the age",
        f32::from(open)
    );

    // A hover once hid the age for the buttons; with no buttons it must stay painted.
    // T-0146 is running, so it shows its age, not a reason.
    assert!(
        cx.debug_bounds("age-T-0146").is_some(),
        "no age before hover"
    );
    let title = cx
        .debug_bounds("title-T-0146")
        .expect("the T-0146 title was not drawn");
    cx.simulate_mouse_move(title.center(), None, Modifiers::none());
    cx.run_until_parked();
    assert!(cx.debug_bounds("age-T-0146").is_some(), "hover hid the age");
}

/// The lines measured again so far, and the lines of the list.
fn measured(tree: &Entity<WorkspaceTree>, cx: &mut VisualTestContext) -> (usize, usize) {
    tree.read_with(cx, |tree, _| {
        (tree.heights.measured, tree.list.item_count())
    })
}

#[gpui::test]
fn a_task_switch_measures_two_lines_but_other_changes_measure_all(cx: &mut TestAppContext) {
    let (dashboard, tree, cx) = sidebar_tree(cx);
    let open = |id: &str, dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext| {
        dashboard.update(cx, |dashboard, cx| dashboard.open(id, cx));
        cx.run_until_parked();
    };
    open("T-0141", &dashboard, cx);
    let (before, lines) = measured(&tree, cx);
    assert!(lines > 2, "the list is too short to tell");
    open("T-0146", &dashboard, cx);
    let (after, _) = measured(&tree, cx);
    assert!(
        after - before <= 2,
        "a switch measured {} lines",
        after - before
    );

    // The waiting box changes a card's height.
    dashboard.update(cx, |dashboard, cx| {
        dashboard.data.set_events("T-0146", "a", Vec::new());
        cx.notify();
    });
    cx.run_until_parked();
    let (events, lines) = measured(&tree, cx);
    assert_eq!(events - after, lines);

    // The ids switch is a View change that is no task switch.
    dashboard.update(cx, |dashboard, cx| dashboard.toggle_sidebar_ids(cx));
    cx.run_until_parked();
    let (pinned, lines) = measured(&tree, cx);
    assert_eq!(pinned - events, lines);

    // The text size changes the heights of the lines.
    dashboard.update(cx, |dashboard, cx| dashboard.set_ui_size("large", cx));
    cx.run_until_parked();
    let (sized, lines) = measured(&tree, cx);
    assert_eq!(sized - pinned, lines);
}

/// T-0436: a notification opened a task whose card was scrolled off, and the sidebar stayed put.
/// Since T-0444 only the notification's reveal scrolls, not the open.
#[gpui::test]
fn a_notification_scrolls_the_tree_to_the_opened_card(cx: &mut TestAppContext) {
    let (dashboard, tree, cx) = sidebar_tree(cx);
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
    // The list shows only its last line, and the tab stop is on another row.
    tree.update(cx, |tree, cx| {
        tree.list.scroll_to(gpui::ListOffset {
            item_ix: last,
            offset_in_item: px(0.),
        });
        tree.active = Some("repo:elsewhere".into());
        cx.notify();
    });
    cx.run_until_parked();
    dashboard.update(cx, |dashboard, cx| {
        dashboard.open_shell(&id, None, cx);
        dashboard.reveal_open_task(cx);
    });
    cx.run_until_parked();
    let (top, line, active) = tree.read_with(cx, |tree, _| {
        let line = tree.model.as_ref().unwrap().line_of(&format!("task:{id}"));
        (
            tree.list.logical_scroll_top().item_ix,
            line.unwrap(),
            tree.active.clone(),
        )
    });
    assert!(
        top <= line,
        "the card at line {line} is above the top line {top}"
    );
    assert_eq!(active, Some(format!("task:{id}")));
}

#[gpui::test]
fn a_running_clock_does_not_walk_the_lines_again(cx: &mut TestAppContext) {
    let (_, tree, cx) = sidebar_tree(cx);
    cx.update(|_, cx| crate::components::motion::set_active(true, cx));
    cx.run_until_parked();
    tree.update(cx, |tree, cx| {
        tree.clock = Some(cx.spawn(async |_, _| std::future::pending::<()>().await));
    });
    NEXT_LABEL_CALLS.with(|calls| calls.set(0));
    tree.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    let calls = NEXT_LABEL_CALLS.with(|calls| calls.get());
    assert_eq!(calls, 0);
}
