//! A switch back to a task seen lately draws what the panel kept and reads again (T-0223, P5).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use gpui::{AppContext as _, TestAppContext};

use super::DetailsPanel;
use crate::app::dashboard::Dashboard;
use crate::app::dashboard::details::PanelRequest;
use crate::app::source::Source;
use crate::app::test_views;
use crate::workspaces::workspace_view::WorkspaceView;

#[gpui::test]
fn a_switch_back_keeps_the_read_events_and_reads_again(cx: &mut TestAppContext) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let (panel_dashboard, workspace_dashboard) = (dashboard.clone(), dashboard.clone());
    let (panel, cx) = cx.add_window_view(move |window, cx| {
        let workspace = cx.new(|cx| WorkspaceView::new(workspace_dashboard, cx));
        DetailsPanel::new(panel_dashboard, workspace, window, cx)
    });
    let pick = |id: &str, cx: &mut gpui::VisualTestContext| {
        dashboard.update(cx, |dashboard, cx| dashboard.select(Some(id.into()), cx));
        panel.update(cx, |panel, cx| panel.sync(cx));
    };

    pick("T-0137", cx);
    panel.update(cx, |panel, _| {
        let shown = panel.shown.as_mut().expect("shown");
        shown.events = Some(Ok(Vec::new()));
        shown.read = true;
    });
    pick("T-0146", cx);
    pick("T-0137", cx);

    // Kept for the first frame; the draw that follows the switch reads everything again.
    cx.run_until_parked();
    panel.read_with(cx, |panel, _| {
        let shown = panel.shown.as_ref().expect("shown");
        assert_eq!(shown.task_id, "T-0137");
        assert!(shown.events.is_some());
        assert!(shown.read);
    });
}

#[gpui::test]
fn a_task_gone_from_the_list_leaves_the_kept_details(cx: &mut TestAppContext) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let (panel_dashboard, workspace_dashboard) = (dashboard.clone(), dashboard.clone());
    let (panel, cx) = cx.add_window_view(move |window, cx| {
        let workspace = cx.new(|cx| WorkspaceView::new(workspace_dashboard, cx));
        DetailsPanel::new(panel_dashboard, workspace, window, cx)
    });
    for id in ["T-0137", "T-0146"] {
        dashboard.update(cx, |dashboard, cx| dashboard.select(Some(id.into()), cx));
        panel.update(cx, |panel, cx| panel.sync(cx));
    }
    let kept = |cx: &mut gpui::VisualTestContext| {
        panel.read_with(cx, |panel, _| panel.cache.ids().contains(&"T-0137"))
    };
    assert!(kept(cx));

    let rest: Vec<_> = dashboard.read_with(cx, |dashboard, _| {
        let tasks = dashboard.data.tasks.iter();
        let rest = tasks.filter(|task| task.id != "T-0137");
        rest.map(|task| (**task).clone()).collect()
    });
    let event = natamux_client::DashboardEvent::Tasks(rest);
    dashboard.update(cx, |dashboard, cx| dashboard.take_event(event, cx));
    cx.run_until_parked();
    assert!(!kept(cx));
}

#[gpui::test]
fn progress_is_worked_out_once_per_data_change(cx: &mut TestAppContext) {
    use super::run::COMPUTES;
    use crate::app::dashboard_data::Part;
    use natamux_proto::projects::repo::LoadedSettings;

    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let (panel_dashboard, workspace_dashboard) = (dashboard.clone(), dashboard.clone());
    let (panel, cx) = cx.add_window_view(move |window, cx| {
        let workspace = cx.new(|cx| WorkspaceView::new(workspace_dashboard, cx));
        DetailsPanel::new(panel_dashboard, workspace, window, cx)
    });
    dashboard.update(cx, |dashboard, cx| {
        dashboard.select(Some("T-0137".into()), cx)
    });
    panel.update(cx, |panel, cx| panel.sync(cx));
    panel.update(cx, |panel, _| {
        let shown = panel.shown.as_mut().expect("shown");
        shown.events = Some(Ok(Vec::new()));
        shown.settings = Some(Ok(LoadedSettings::default()));
    });
    let task = dashboard.read_with(cx, |dashboard, _| dashboard.data.task("T-0137").cloned());
    let task = task.expect("task");
    let computes = COMPUTES.with(|count| count.get());
    let compute = |cx: &mut gpui::VisualTestContext| {
        panel.update(cx, |panel, cx| panel.progress(&task, cx).is_some());
        COMPUTES.with(|count| count.get()) - computes
    };

    assert_eq!(compute(cx), 1);
    assert_eq!(compute(cx), 1);

    dashboard.update(cx, |dashboard, _| dashboard.data.gens.bump(Part::Tasks));
    assert_eq!(compute(cx), 2);

    panel.update(cx, |panel, _| panel.shown.as_mut().expect("shown").rev += 1);
    assert_eq!(compute(cx), 3);
}

#[test]
fn the_activity_lines_are_made_again_only_after_a_read() {
    use std::rc::Rc;

    use natamux_proto::events::task_event::{StoredEvent, TaskEvent};

    use super::Shown;
    use crate::tasks::task_events_rules::timeline_lines;

    let event = |seq: u64, kind: &str| StoredEvent {
        seq,
        accepted: true,
        event: TaskEvent {
            task_id: "T-0137".into(),
            source: "human".into(),
            kind: kind.into(),
            at: format!("2026-10-08T09:00:{seq:02}.000Z"),
            payload: Default::default(),
        },
    };
    let mut shown = Shown::default();
    let events = vec![
        event(1, "task.edited"),
        event(2, "agent.active"),
        event(3, "task.edited"),
        event(4, "task.readied"),
    ];
    let first = shown.activity_lines(&events);
    assert_eq!(*first, timeline_lines(&events));
    assert!(Rc::ptr_eq(&first, &shown.activity_lines(&events)));

    // A read that changed the events moves `rev`.
    shown.rev += 1;
    let events = vec![event(1, "task.created")];
    let again = shown.activity_lines(&events);
    assert!(!Rc::ptr_eq(&first, &again));
    assert_eq!(*again, timeline_lines(&events));
}

#[gpui::test]
fn only_a_change_the_view_shows_draws_the_panel(cx: &mut TestAppContext) {
    use std::cell::Cell;
    use std::rc::Rc;

    use natamux_client::DashboardEvent;
    use natamux_proto::agents::activity::{AgentActivity, TaskUsage};

    use super::follow::slices_of;
    use crate::app::view_rules::DetailsView;

    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let (panel_dashboard, workspace_dashboard) = (dashboard.clone(), dashboard.clone());
    let (panel, cx) = cx.add_window_view(move |window, cx| {
        let workspace = cx.new(|cx| WorkspaceView::new(workspace_dashboard, cx));
        DetailsPanel::new(panel_dashboard, workspace, window, cx)
    });
    let show = |view: DetailsView, cx: &mut gpui::VisualTestContext| {
        dashboard.update(cx, |dashboard, cx| {
            dashboard.select(Some("T-0137".into()), cx);
            dashboard.set_details_view(view, cx);
        });
        cx.run_until_parked();
        let now = dashboard.read_with(cx, |dashboard, _| dashboard.details_view_now());
        assert_eq!(now, view);
    };
    show(DetailsView::Details, cx);
    let draws = Rc::new(Cell::new(0));
    let seen = Rc::clone(&draws);
    cx.update(|_, cx| {
        cx.observe(&panel, move |_, _| seen.set(seen.get() + 1))
            .detach();
    });
    let usage = |id: &str, tokens: u64, cx: &mut gpui::VisualTestContext| {
        let mut all = dashboard.read_with(cx, |dashboard, _| dashboard.data.usage.clone());
        let used = TaskUsage {
            tokens,
            ..TaskUsage::default()
        };
        all.insert(id.into(), used);
        let event = DashboardEvent::Usage(all);
        dashboard.update(cx, |dashboard, cx| dashboard.take_event(event, cx));
        cx.run_until_parked();
    };

    usage("T-0146", 123_456, cx);
    assert_eq!(draws.get(), 0, "the usage of another task drew the panel");
    usage("T-0137", 654_321, cx);
    assert!(
        draws.get() > 0,
        "the usage of the task shown did not draw the panel"
    );

    // Activity shows on Progress only.
    let slices = |cx: &mut gpui::VisualTestContext| {
        dashboard.read_with(cx, |dashboard, _| slices_of(dashboard))
    };
    let activity = |text: &str, cx: &mut gpui::VisualTestContext| {
        let mut all = dashboard.read_with(cx, |dashboard, _| dashboard.data.activity.clone());
        let line = AgentActivity {
            text: text.into(),
            at: "2026-10-22T10:00:00.000Z".into(),
        };
        all.insert("T-0137".into(), [("Terminal 1".to_owned(), line)].into());
        let event = DashboardEvent::Activity(all);
        dashboard.update(cx, |dashboard, cx| dashboard.take_event(event, cx));
        cx.run_until_parked();
    };
    let before = slices(cx);
    activity("Edit a.rs", cx);
    assert_eq!(slices(cx), before);
    show(DetailsView::Progress, cx);
    let before = slices(cx);
    activity("Edit b.rs", cx);
    assert_ne!(slices(cx), before);
}

// A regression test: Add subtask did not set `busy`, so it never spun and a double click made two
// subtasks.
#[gpui::test]
fn add_subtask_spins_and_a_second_click_makes_no_second_subtask(cx: &mut TestAppContext) {
    use crate::tasks::details_commands::PanelCommand;

    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let (panel_dashboard, workspace_dashboard) = (dashboard.clone(), dashboard.clone());
    let (panel, cx) = cx.add_window_view(move |window, cx| {
        let workspace = cx.new(|cx| WorkspaceView::new(workspace_dashboard, cx));
        DetailsPanel::new(panel_dashboard, workspace, window, cx)
    });
    dashboard.update(cx, |dashboard, cx| {
        dashboard.select(Some("T-0137".into()), cx)
    });
    panel.update(cx, |panel, cx| panel.sync(cx));
    let children = |cx: &mut gpui::VisualTestContext| {
        dashboard.read_with(cx, |dashboard, _| {
            let tasks = &dashboard.data.tasks;
            tasks
                .iter()
                .filter(|task| task.parent_id.as_deref() == Some("T-0137"))
                .count()
        })
    };
    let before = children(cx);

    panel.update_in(cx, |panel, window, cx| {
        panel.subtask.set_text("Child", window, cx);
        panel.run(PanelCommand::AddSubtask, window, cx);
        assert!(panel.runs(&PanelCommand::AddSubtask));
        panel.subtask.set_text("Child again", window, cx);
        panel.run(PanelCommand::AddSubtask, window, cx);
    });
    cx.run_until_parked();

    assert_eq!(children(cx), before + 1);
    panel.read_with(cx, |panel, _| {
        assert!(!panel.runs(&PanelCommand::AddSubtask));
    });
}

/// T-0515 M53: a failed Add cleared the typed title.
#[gpui::test]
fn a_failed_add_subtask_keeps_the_title_and_one_that_worked_clears_it(cx: &mut TestAppContext) {
    use crate::tasks::details_commands::PanelCommand;

    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let (panel_dashboard, workspace_dashboard) = (dashboard.clone(), dashboard.clone());
    let (panel, cx) = cx.add_window_view(move |window, cx| {
        let workspace = cx.new(|cx| WorkspaceView::new(workspace_dashboard, cx));
        DetailsPanel::new(panel_dashboard, workspace, window, cx)
    });
    dashboard.update(cx, |dashboard, cx| {
        dashboard.select(Some("T-0137".into()), cx)
    });
    panel.update(cx, |panel, cx| panel.sync(cx));
    panel.update_in(cx, |panel, window, cx| {
        panel.subtask.set_text("Child", window, cx)
    });

    crate::app::fake_daemon::shared().fail_next("create_task");
    for left in ["Child", ""] {
        panel.update_in(cx, |panel, window, cx| {
            panel.run(PanelCommand::AddSubtask, window, cx)
        });
        cx.run_until_parked();
        panel.read_with(cx, |panel, cx| assert_eq!(panel.subtask.text(cx), left));
    }
}

/// T-0438 B-S9: the panel reads the task as a pointer to the dashboard's, not a copy, and a
/// one-task event keeps what it holds of other tasks.
#[gpui::test]
fn the_panel_shares_the_task_and_one_task_of_the_feed_keeps_the_kept_details(
    cx: &mut TestAppContext,
) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let (panel_dashboard, workspace_dashboard) = (dashboard.clone(), dashboard.clone());
    let (panel, cx) = cx.add_window_view(move |window, cx| {
        let workspace = cx.new(|cx| WorkspaceView::new(workspace_dashboard, cx));
        DetailsPanel::new(panel_dashboard, workspace, window, cx)
    });
    for id in ["T-0137", "T-0146"] {
        dashboard.update(cx, |dashboard, cx| dashboard.select(Some(id.into()), cx));
        panel.update(cx, |panel, cx| panel.sync(cx));
    }
    panel.update(cx, |panel, cx| {
        let task = panel.task(cx).expect("the panel shows a task");
        let held = panel.dashboard.read(cx).data.shared_task("T-0146").cloned();
        assert!(held.is_some_and(|held| Arc::ptr_eq(&held, &task)));
    });

    // An entry of a task the dashboard does not have: only a whole list drops it.
    panel.update(cx, |panel, _| {
        let ghost = super::Shown {
            task_id: "T-ghost".into(),
            ..super::Shown::default()
        };
        panel.cache.put("T-ghost".into(), ghost);
    });
    let kept = |cx: &mut gpui::VisualTestContext| {
        panel.read_with(cx, |panel, _| panel.cache.ids().contains(&"T-ghost"))
    };
    let mut task = dashboard.read_with(cx, |dashboard, _| {
        dashboard.data.task("T-0146").cloned().expect("T-0146")
    });
    task.title = "A new title".into();
    let event = natamux_client::DashboardEvent::TaskChanged(Box::new(task));
    dashboard.update(cx, |dashboard, cx| dashboard.take_event(event, cx));
    cx.run_until_parked();
    assert!(kept(cx));

    let all: Vec<_> = dashboard.read_with(cx, |dashboard, _| {
        let tasks = dashboard.data.tasks.iter();
        let rest = tasks.filter(|task| task.id != "T-0137");
        rest.map(|task| (**task).clone()).collect()
    });
    let event = natamux_client::DashboardEvent::Tasks(all);
    dashboard.update(cx, |dashboard, cx| dashboard.take_event(event, cx));
    cx.run_until_parked();
    assert!(!kept(cx));
}

/// T-0441: a Send back that still waited for the stages of one task opened on the next task.
#[gpui::test]
fn a_waiting_request_does_not_go_to_the_next_task(cx: &mut TestAppContext) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let (panel_dashboard, workspace_dashboard) = (dashboard.clone(), dashboard.clone());
    let (panel, cx) = cx.add_window_view(move |window, cx| {
        let workspace = cx.new(|cx| WorkspaceView::new(workspace_dashboard, cx));
        DetailsPanel::new(panel_dashboard, workspace, window, cx)
    });
    let pick = |id: &str, cx: &mut gpui::VisualTestContext| {
        dashboard.update(cx, |dashboard, cx| dashboard.select(Some(id.into()), cx));
        panel.update(cx, |panel, cx| panel.sync(cx));
    };
    pick("T-0137", cx);
    panel.update(cx, |panel, _| panel.pending = Some(PanelRequest::SendBack));
    pick("T-0146", cx);
    panel.read_with(cx, |panel, _| assert_eq!(panel.pending, None));
}

/// M459: a double click on Approve of the action row also blocked the task: Block takes the
/// place of Approve before the second click comes.
#[gpui::test]
fn the_second_click_of_a_double_click_runs_no_action(cx: &mut TestAppContext) {
    use std::cell::RefCell;
    use std::rc::Rc;

    use ui::prelude::*;

    use crate::app::test_driver::{click_again_on, click_on};
    use crate::components::button_style::action_button;
    use crate::tasks::details_commands::{OnCommand, PanelCommand};

    struct Row(OnCommand);
    impl Render for Row {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let run = super::tab::send(&self.0, PanelCommand::TaskEvent("task.blocked"));
            let button = action_button("block", "Block").on_click(run);
            div().debug_selector(|| "block".into()).child(button)
        }
    }

    let sent: Rc<RefCell<Vec<PanelCommand>>> = Rc::default();
    let log = sent.clone();
    let on: OnCommand = Rc::new(move |command, _, _| log.borrow_mut().push(command));
    let (_, _, cx) = test_views::init_app(cx, move |_, _, cx| cx.new(|_| Row(on)));
    click_again_on(cx, "block");
    assert!(sent.borrow().is_empty());
    click_on(cx, "block");
    assert_eq!(*sent.borrow(), [PanelCommand::TaskEvent("task.blocked")]);
}

/// T15 M4: the panel kept its old Changes list: the answers of the Changes view told only main.
/// No `window.refresh()` here: it draws a cached view too, and hides the fault.
#[gpui::test]
fn an_answer_of_the_changes_view_draws_the_cached_panel(cx: &mut TestAppContext) {
    use gpui::{Entity, StyleRefinement};
    use natamux_proto::workspaces::changes::ChangeScope;
    use natamux_proto::workspaces::review_comments::CommentSide;
    use ui::prelude::*;

    use crate::app::fake_daemon;
    use crate::app::view_rules::DetailsView;

    const TASK: &str = "T-0137";

    /// Caches the panel, as Root does.
    struct Host(Entity<DetailsPanel>);
    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let full = StyleRefinement::default().size_full();
            div().size_full().child(self.0.clone().cached(full))
        }
    }

    let (host, dashboard, cx) = test_views::init_app(cx, |dashboard, window, cx| {
        let workspace = cx.new(|cx| WorkspaceView::new(dashboard.clone(), cx));
        let panel = cx.new(|cx| DetailsPanel::new(dashboard, workspace, window, cx));
        cx.new(|_| Host(panel))
    });
    dashboard.update(cx, |dashboard, cx| {
        dashboard.open(TASK, cx);
        dashboard.show_view(DetailsView::Changes, cx);
    });
    cx.run_until_parked();
    let changes = host.read_with(cx, |host, cx| {
        let workspace = host.0.read(cx).workspace.read(cx);
        workspace.changes_view().clone()
    });
    let branch = ChangeScope::Branch;
    changes.update(cx, |changes, cx| changes.set_scope(branch, cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("changes-scope-error").is_none());

    let error = natamux_client::ClientError::Status {
        status: 409,
        message: "more than one merge base".into(),
    };
    changes.update(cx, |changes, cx| {
        changes.set_branch_list(TASK, Err(error), cx);
    });
    cx.run_until_parked();
    assert!(cx.debug_bounds("changes-scope-error").is_some());

    assert!(cx.debug_bounds("review-comments").is_none());
    let fake = fake_daemon::shared();
    let added = fake.add_review_comment(TASK, "a.txt", CommentSide::New, (0, 0), "Why?".into());
    added.expect("the comment");
    changes.update(cx, |changes, cx| changes.read_comments(cx));
    cx.run_until_parked();
    assert!(cx.debug_bounds("review-comments").is_some());
}
