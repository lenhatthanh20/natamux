//! A switch back to a task seen lately draws what the view kept, before any read answers
//! (T-0223, P5). The lines and terminals of the other tasks do not draw the view, and the Docs
//! view it caches follows the dashboard by itself. A task that ends while its terminal has the
//! focus gives it to this view's own handle, also when a layer over the terminal closes later.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AppContext as _, Entity, Focusable, TestAppContext, VisualTestContext};
use natamux_client::DashboardEvent;
use natamux_proto::agents::activity::AgentActivity;
use natamux_proto::tasks::task::{Task, TaskState};
use natamux_proto::terminals::list::TerminalList;

use super::WorkspaceView;
use crate::app::account_menu::open_account_menu;
use crate::app::dashboard::{Dashboard, DashboardChange};
use crate::app::dashboard_data::Part;
use crate::app::fake_daemon;
use crate::app::shortcuts::OpenSettings;
use crate::app::source::Source;
use crate::app::test_driver::{activate, press};
use crate::app::test_views;
use crate::app::view_rules::WorkspaceTab;
use crate::app::window::Root;
use crate::app::window::flow_tests::root;
use crate::components::dialog::{DialogLayer, DialogView};
use crate::palette::palette_layer::PaletteLayer;
use crate::palette::palette_rows::PaletteMode;
use crate::projects::issue_import;
use crate::tasks::task_confirms::open_confirm_cancel_task;
use crate::terminals::terminal_cache::{Owner, TerminalCache};
use crate::workspaces::docs_tab::DocsTab;

// Seed tasks with a workspace; T-0137 has two changed files and a git graph.
const KEPT: &str = "T-0137";
const OTHER: &str = "T-0146";

fn open_view(cx: &mut TestAppContext) -> (Entity<WorkspaceView>, &mut VisualTestContext) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let (view, cx) = cx.add_window_view(move |_, cx| WorkspaceView::new(dashboard, cx));
    cx.run_until_parked();
    (view, cx)
}

fn show(view: &Entity<WorkspaceView>, id: &str, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| view.show(id, cx));
}

#[gpui::test]
fn a_switch_back_draws_the_kept_git_data_before_any_read_answers(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx);
    show(&view, KEPT, cx);
    cx.run_until_parked();
    show(&view, OTHER, cx);
    cx.run_until_parked();

    // One update: no read can answer between the switch and the check.
    let (changes, graph) = view.update(cx, |view, cx| {
        view.show(KEPT, cx);
        let shown = view.shown.as_ref().expect("shown");
        (shown.changes.as_ref().map(Vec::len), shown.graph.is_some())
    });
    assert_eq!(changes, Some(2));
    assert!(graph, "the git banner has no graph in the first frame");
}

#[gpui::test]
fn data_changed_while_away_shows_after_one_read(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx);
    show(&view, KEPT, cx);
    cx.run_until_parked();
    // Stands for an older read: the daemon has two files.
    view.update(cx, |view, _| {
        view.shown.as_mut().expect("shown").changes = Some(Vec::new());
    });
    show(&view, OTHER, cx);
    cx.run_until_parked();
    view.update(cx, |view, cx| {
        view.on_change(&DashboardChange::WorkspaceChanged(KEPT.into()), cx);
        assert!(view.cache.is_stale(KEPT));
    });

    show(&view, KEPT, cx);
    cx.run_until_parked();

    view.read_with(cx, |view, _| {
        assert_eq!(view.current_changes().map(<[_]>::len), Some(2));
        assert!(!view.cache.is_stale(KEPT));
    });
}

#[gpui::test]
fn the_eleventh_task_leaves_the_kept_ones(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx);
    let ids: Vec<String> = view.read_with(cx, |view, cx| {
        let tasks = &view.dashboard.read(cx).data.tasks;
        tasks.iter().map(|task| task.id.clone()).collect()
    });
    assert!(ids.len() >= 12, "the seed has too few tasks: {}", ids.len());
    for id in &ids[..12] {
        show(&view, id, cx);
    }
    // A stale mark shows which tasks are still kept.
    let kept: Vec<bool> = view.update(cx, |view, _| {
        ids[..12]
            .iter()
            .map(|id| {
                view.cache.mark_stale(id);
                view.cache.is_stale(id)
            })
            .collect()
    });
    // 12 shown in turn: the last is shown, the 10 before it kept, the first one gone.
    assert!(!kept[0]);
    assert!(kept[1..11].iter().all(|kept| *kept));
    assert!(!kept[11]);
}

/// A new line of Terminal 1 of `id`, as a hook of its agent gives it.
fn agent_line(dashboard: &Entity<Dashboard>, id: &str, text: &str, cx: &mut VisualTestContext) {
    dashboard.update(cx, |dashboard, cx| {
        let line = AgentActivity {
            text: text.into(),
            at: String::new(),
        };
        let lines = dashboard.data.activity.entry(id.to_owned()).or_default();
        lines.insert("1".into(), line);
        dashboard.data.gens.bump(Part::Activity);
        cx.notify();
    });
}

/// How often `view` tells that it changed from now on. A cached view draws only then, and the
/// details panel draws each time the workspace view tells.
fn notifies<T: 'static>(view: &Entity<T>, cx: &mut VisualTestContext) -> Rc<Cell<usize>> {
    let count = Rc::new(Cell::new(0));
    let seen = Rc::clone(&count);
    cx.update(|_, cx| {
        cx.observe(view, move |_, _| seen.set(seen.get() + 1))
            .detach();
    });
    count
}

#[gpui::test]
fn only_the_lines_and_terminals_of_the_shown_task_tell_the_view(cx: &mut TestAppContext) {
    let (view, cx) = open_view(cx);
    show(&view, KEPT, cx);
    cx.run_until_parked();
    let dashboard = view.read_with(cx, |view, _| view.dashboard.clone());
    // The first change after the switch tells the view that it shows another task.
    agent_line(&dashboard, OTHER, "Read a.rs", cx);
    cx.run_until_parked();
    let told = notifies(&view, cx);

    agent_line(&dashboard, OTHER, "Edit a.rs", cx);
    dashboard.update(cx, |dashboard, cx| {
        let list = TerminalList {
            terminals: vec!["1".into(), "9".into()],
            ..TerminalList::default()
        };
        dashboard.data.terminals.insert(OTHER.into(), list);
        dashboard.data.gens.bump(Part::Terminals);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(
        told.get(),
        0,
        "another task's agent drew the open workspace"
    );

    agent_line(&dashboard, KEPT, "Edit b.rs", cx);
    cx.run_until_parked();
    assert!(told.get() > 0, "the line of the shown task did not draw it");
}

/// The workspace caches the Docs view, so what the view draws from the dashboard must tell it.
#[gpui::test]
fn the_cached_docs_view_follows_the_source_switch_and_no_agent_line(cx: &mut TestAppContext) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let shown = dashboard.clone();
    let (docs, cx) =
        cx.add_window_view(move |window, cx| DocsTab::new(shown, KEPT.into(), window, cx));
    cx.run_until_parked();
    // The first change a new observer sees counts as one of its parts.
    agent_line(&dashboard, OTHER, "Read a.rs", cx);
    cx.run_until_parked();
    let told = notifies(&docs, cx);

    agent_line(&dashboard, OTHER, "Edit a.rs", cx);
    cx.run_until_parked();
    assert_eq!(told.get(), 0, "an agent's line drew the Docs view");

    dashboard.update(cx, |dashboard, cx| dashboard.set_docs_source(true, cx));
    cx.run_until_parked();
    assert!(
        told.get() > 0,
        "the Source switch did not draw the Docs view"
    );
}

/// Opens `OTHER` in the root view and gives its Terminal 1 the focus.
fn root_in_terminal(
    cx: &mut TestAppContext,
) -> (Entity<Root>, Entity<Dashboard>, &mut VisualTestContext) {
    let (root, dashboard, cx) = root(cx);
    dashboard.update(cx, |dashboard, cx| dashboard.open(OTHER, cx));
    cx.run_until_parked();
    let terminal = cx
        .update(|_, cx| TerminalCache::cached(&format!("{OTHER}/1"), cx))
        .expect("Terminal 1 shows");
    terminal.update_in(cx, |terminal, window, cx| {
        window.focus(&terminal.view.focus_handle(cx), cx)
    });
    cx.run_until_parked();
    let focused = terminal.update_in(cx, |terminal, window, cx| terminal.has_focus(window, cx));
    assert!(focused, "the terminal did not take the focus");
    (root, dashboard, cx)
}

/// The daemon tells that `OTHER` changed, as after a `natamux` command in another shell.
fn change_task(
    dashboard: &Entity<Dashboard>,
    change: impl Fn(&mut Task),
    cx: &mut VisualTestContext,
) {
    let mut tasks: Vec<Task> = dashboard.read_with(cx, |dashboard, _| {
        let tasks = dashboard.data.tasks.iter();
        tasks.map(|task| (**task).clone()).collect()
    });
    let task = tasks.iter_mut().find(|task| task.id == OTHER);
    change(task.expect("the task is in the list"));
    let event = DashboardEvent::Tasks(tasks);
    dashboard.update(cx, |dashboard, cx| dashboard.take_event(event, cx));
    cx.run_until_parked();
}

/// Not with Mod+K: off macOS a terminal keeps Ctrl+K.
fn open_palette(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) {
    cx.update(|window, cx| PaletteLayer::open(dashboard, PaletteMode::All, None, window, cx));
    cx.run_until_parked();
}

/// The focus is inside Root but not on it: the app's chords work and its single keys do not.
fn assert_quiet_focus(root: &Entity<Root>, cx: &mut VisualTestContext) {
    let focus = root.read_with(cx, |root, cx| root.focus_handle(cx));
    // Only what is drawn counts as inside, so a terminal that went does not.
    assert!(cx.update(|window, cx| focus.contains_focused(window, cx)));
    assert!(!cx.update(|window, _| focus.is_focused(window)));
    press(cx, "c");
    press(cx, "n");
    let opened = cx.update(|_, cx| DialogLayer::is_open(cx));
    assert!(!opened, "a single key opened a dialog");
    press(cx, "mod-k");
    let opened = cx.update(|_, cx| PaletteLayer::is_open(cx));
    assert!(opened, "Mod+K did nothing");
}

/// Regression: the wrap-up took the place of the panes, and the focus stayed in a terminal that
/// was no longer drawn. Its keys reached no handler of the app, so Cmd+K did nothing. Then the
/// focus went to Root's own handle, and the rest of a typed word opened Start a task.
#[gpui::test]
fn a_cancel_moves_the_focus_out_of_the_terminal_that_goes(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root_in_terminal(cx);
    let task = dashboard.read_with(cx, |dashboard, _| dashboard.data.task(OTHER).cloned());
    let task = task.expect("the task is in the list");
    let confirm = cx.update(|window, cx| open_confirm_cancel_task(&dashboard, &task, window, cx));
    confirm
        .expect("a running task has Cancel")
        .update_in(cx, |confirm, window, cx| confirm.submit(window, cx));
    cx.run_until_parked();

    let shown = cx.update(|_, cx| TerminalCache::claimed(Owner::Workspace, cx));
    assert!(shown.is_empty(), "the panes still show: {shown:?}");
    assert_quiet_focus(&root, cx);
}

#[gpui::test]
fn a_task_that_ends_with_the_focus_in_its_terminal_gives_it_up(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root_in_terminal(cx);
    change_task(&dashboard, |task| task.state = TaskState::Done, cx);
    assert_quiet_focus(&root, cx);
}

/// Regression: a layer that closed after the task ended gave the focus back to the terminal that
/// was gone.
#[gpui::test]
fn a_dialog_closed_after_the_task_ended_leaves_no_focus_in_the_terminal(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root_in_terminal(cx);
    let task = dashboard.read_with(cx, |dashboard, _| dashboard.data.task(OTHER).cloned());
    let task = task.expect("the task is in the list");
    cx.update(|window, cx| open_confirm_cancel_task(&dashboard, &task, window, cx))
        .expect("a running task has Cancel");
    cx.run_until_parked();
    change_task(&dashboard, |task| task.state = TaskState::Done, cx);
    assert!(cx.update(|_, cx| DialogLayer::is_open(cx)));

    press(cx, "escape");
    assert_quiet_focus(&root, cx);
}

#[gpui::test]
fn a_palette_closed_after_the_workspace_went_leaves_no_focus_there(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root_in_terminal(cx);
    open_palette(&dashboard, cx);
    let gone = |task: &mut Task| {
        task.state = TaskState::Done;
        task.workspace = None;
    };
    change_task(&dashboard, gone, cx);

    press(cx, "escape");
    assert_quiet_focus(&root, cx);
}

/// Regression: the picked command started at the terminal that was gone and reached no handler.
#[gpui::test]
fn a_command_picked_after_the_task_ended_runs(cx: &mut TestAppContext) {
    let (_root, dashboard, cx) = root_in_terminal(cx);
    let open = |cx: &mut VisualTestContext| {
        dashboard.read_with(cx, |dashboard, _| dashboard.view().sidebar_open)
    };
    let before = open(cx);
    open_palette(&dashboard, cx);
    change_task(&dashboard, |task| task.state = TaskState::Done, cx);
    cx.update(|window, cx| PaletteLayer::set_query("> hide the sidebar", window, cx));
    cx.run_until_parked();

    press(cx, "enter");
    assert_ne!(open(cx), before, "the picked command did nothing");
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

/// The key of the terminal on screen that has the focus.
fn focused_terminal(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|window, cx| {
        let shown = TerminalCache::claimed(Owner::Workspace, cx);
        shown.into_iter().find(|key| {
            TerminalCache::cached(key, cx)
                .is_some_and(|terminal| terminal.read(cx).has_focus(window, cx))
        })
    })
}

/// T-0519 X1: another agent took the shell from outside, and the focus stayed in the old one.
#[gpui::test]
fn a_replaced_terminal_gives_its_focus_to_the_new_one(cx: &mut TestAppContext) {
    let (_root, _dashboard, cx) = root_in_terminal(cx);
    let key = format!("{OTHER}/1");
    let old = cx.update(|_, cx| TerminalCache::cached(&key, cx));
    cx.update(|_, cx| TerminalCache::forget(&key, cx));
    frames(cx);

    let new = cx.update(|_, cx| TerminalCache::cached(&key, cx));
    assert!(new.is_some() && new != old, "no new terminal shows");
    assert_eq!(focused_terminal(cx), Some(key));
}

/// T-0519 X2, X6: a palette gave the focus back to a view that was gone, or an edit box went with
/// the focus in it. No key reached the app after that.
#[gpui::test]
fn a_focus_in_a_view_that_went_goes_to_the_workspace(cx: &mut TestAppContext) {
    let (root, _dashboard, cx) = root_in_terminal(cx);
    // The opened task focuses its terminal on the next frame: that comes first.
    frames(cx);
    let gone = cx.update(|_, cx| cx.focus_handle());
    cx.update(|window, cx| window.focus(&gone, cx));
    frames(cx);
    assert_quiet_focus(&root, cx);
}

/// T-0519 X4: the open task picked again went from the diff to its terminals, which got no focus.
#[gpui::test]
fn the_open_task_picked_again_from_the_diff_focuses_its_terminal(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root_in_terminal(cx);
    dashboard.update(cx, |dashboard, cx| {
        dashboard.pick_tab(WorkspaceTab::Changes, cx)
    });
    let elsewhere = root.read_with(cx, |root, cx| root.focus_handle(cx));
    cx.update(|window, cx| window.focus(&elsewhere, cx));
    frames(cx);
    assert_eq!(focused_terminal(cx), None);

    dashboard.update(cx, |dashboard, cx| dashboard.open(OTHER, cx));
    frames(cx);
    assert!(focused_terminal(cx).is_some());

    // Its terminals show already: a click on its row leaves the focus in the sidebar.
    cx.update(|window, cx| window.focus(&elsewhere, cx));
    dashboard.update(cx, |dashboard, cx| dashboard.open(OTHER, cx));
    frames(cx);
    assert_eq!(focused_terminal(cx), None);
}

/// T-0519 M114: a task with no live agent went back to the diff that covered its terminals.
#[gpui::test]
fn an_in_review_task_picked_again_from_the_diff_focuses_its_terminal(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root_in_terminal(cx);
    change_task(&dashboard, |task| task.state = TaskState::Review, cx);
    let elsewhere = root.read_with(cx, |root, cx| root.focus_handle(cx));
    for tab in [WorkspaceTab::Changes, WorkspaceTab::Docs] {
        dashboard.update(cx, |dashboard, cx| dashboard.pick_tab(tab, cx));
        cx.update(|window, cx| window.focus(&elsewhere, cx));
        frames(cx);
        assert_eq!(focused_terminal(cx), None, "{tab:?}");

        dashboard.update(cx, |dashboard, cx| dashboard.open(OTHER, cx));
        frames(cx);
        assert!(focused_terminal(cx).is_some(), "{tab:?}");
    }
}

/// T-0519: Retry went with the failed read while it had the focus, and the workspace behind the
/// dialog took it: Escape then closed Docs and left the dialog open.
#[gpui::test]
fn a_dialog_whose_focused_button_went_keeps_the_focus(cx: &mut TestAppContext) {
    let (root, dashboard, cx) = root_in_terminal(cx);
    dashboard.update(cx, |dashboard, cx| {
        dashboard.pick_tab(WorkspaceTab::Docs, cx)
    });
    frames(cx);
    fake_daemon::shared().set_gh_missing(true);
    cx.update(|window, cx| issue_import::open(&dashboard, None, window, cx));
    frames(cx);
    let failed = cx.update(|_, cx| DialogLayer::top_ring(cx));
    assert_eq!(failed.len(), 3, "Retry, Close and Import");
    cx.update(|window, cx| window.focus(&failed[0], cx));
    frames(cx);

    fake_daemon::shared().set_gh_missing(false);
    activate(cx);
    frames(cx);
    let inside = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| {
            DialogLayer::top_focus(cx).is_some_and(|focus| focus.contains_focused(window, cx))
        })
    };
    let ring = cx.update(|_, cx| DialogLayer::top_ring(cx));
    assert!(!ring.contains(&failed[0]), "Retry still shows");
    assert!(inside(cx), "the dialog lost the focus");
    press(cx, "tab");
    assert!(cx.update(|window, _| ring[0].is_focused(window)));
    assert!(inside(cx), "Tab left the dialog");

    press(cx, "escape");
    frames(cx);
    assert!(!cx.update(|_, cx| DialogLayer::is_open(cx)));
    dashboard.read_with(cx, |dashboard, _| {
        assert_eq!(dashboard.open_task.as_deref(), Some(OTHER));
        assert_eq!(dashboard.shown_workspace_tab(), WorkspaceTab::Docs);
    });
    assert_quiet_focus(&root, cx);
}

/// T-0519 X10: Settings closed with the focus on the root view, so a letter typed for the shell
/// approved the task.
#[gpui::test]
fn settings_closed_gives_the_focus_back_to_the_terminal(cx: &mut TestAppContext) {
    let (_root, dashboard, cx) = root_in_terminal(cx);
    frames(cx);
    let settings_open = |cx: &mut VisualTestContext| {
        dashboard.read_with(cx, |dashboard, _| dashboard.settings.is_some())
    };
    for from_menu in [false, true] {
        if from_menu {
            cx.update(|window, cx| open_account_menu(&dashboard, Default::default(), window, cx));
            cx.run_until_parked();
            press(cx, "home enter");
        } else {
            cx.update(|window, cx| window.dispatch_action(Box::new(OpenSettings), cx));
        }
        frames(cx);
        assert!(settings_open(cx), "menu {from_menu}");

        press(cx, "escape");
        frames(cx);
        assert!(!settings_open(cx), "menu {from_menu}");
        assert_eq!(focused_terminal(cx), Some(format!("{OTHER}/1")));
    }
}
