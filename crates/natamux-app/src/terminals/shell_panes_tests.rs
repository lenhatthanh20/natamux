//! The grid confirms a listed shell with no cached terminal by a new list read (T-0211).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::time::Duration;

use gpui::{Entity, EntityId, TestAppContext, VisualTestContext};
use natamux_client::TerminalStatus;
use natamux_proto::terminals::list::TerminalList;
use ui::prelude::*;

use super::ShellPanes;
use crate::app::dashboard::Dashboard;
use crate::app::source::Source;
use crate::app::test_driver::click_on;
use crate::app::test_views;
use crate::terminals::terminal_cache::{Owner, TerminalCache};

fn listed(names: &[&str]) -> TerminalList {
    let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
    TerminalList {
        terminals: names.clone(),
        agents: names,
        ..TerminalList::default()
    }
}

/// The grid of `task_id` while the dashboard still holds `held`, an older list than the fake
/// daemon's.
fn open_task<'a>(
    task_id: &str,
    held: TerminalList,
    cx: &'a mut TestAppContext,
) -> (
    Entity<Dashboard>,
    Entity<ShellPanes>,
    &'a mut VisualTestContext,
) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    dashboard.update(cx, |dashboard, _| {
        dashboard.data.terminals.insert(task_id.to_owned(), held);
    });
    let shown = dashboard.clone();
    let (panes, cx) = cx.add_window_view(move |_, cx| ShellPanes::new(shown, cx));
    let id = task_id.to_owned();
    panes.update(cx, |panes, cx| panes.set_task(Some(id), cx));
    cx.run_until_parked();
    (dashboard, panes, cx)
}

fn cached(key: &str, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| TerminalCache::cached(key, cx).is_some())
}

/// T-0211: the daemon closed Terminal 8 of T-0210 (a stage that ends its shell) while another
/// task was shown, so the list the app held still had it. Opening the task made a terminal for
/// it, and its first attach started a new shell under the name.
#[gpui::test]
fn a_listed_shell_the_daemon_closed_gets_no_terminal(cx: &mut TestAppContext) {
    // The fake daemon lists only Terminal 1 for T-0141.
    let (dashboard, _, cx) = open_task("T-0141", listed(&["1", "8"]), cx);

    assert!(
        !cached("T-0141/8", cx),
        "a terminal for the closed shell starts a new one"
    );
    assert!(
        cached("T-0141/1", cx),
        "Terminal 1 did not show after the read"
    );
    let list = dashboard.read_with(cx, |dashboard, _| {
        dashboard.data.terminals["T-0141"].clone()
    });
    assert_eq!(list.terminals, ["1"]);
}

#[gpui::test]
fn a_listed_shell_the_daemon_still_has_gets_its_terminal_after_the_read(cx: &mut TestAppContext) {
    // The fake daemon lists Terminals 1, 2, 10 and 12 for T-0146.
    let (_, _, cx) = open_task("T-0146", listed(&["1", "2", "10", "12"]), cx);

    for name in ["1", "2", "10", "12"] {
        assert!(
            cached(&format!("T-0146/{name}"), cx),
            "Terminal {name} did not show"
        );
    }
}

/// Shows the grid, or another view in its place (the Agents grid, Settings).
struct Host {
    panes: Entity<ShellPanes>,
    shown: bool,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .when(self.shown, |host| host.child(self.panes.clone()))
    }
}

/// The grid of T-0141 in a host, before it has a task. The fake daemon lists only Terminal 1 for
/// T-0141. The window draws at the end of each update; reads answer only when the executor runs.
fn hosted(cx: &mut TestAppContext) -> (Entity<Dashboard>, Entity<Host>, &mut VisualTestContext) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    let shown = dashboard.clone();
    let (host, cx) = cx.add_window_view(move |_, cx| Host {
        panes: cx.new(|cx| ShellPanes::new(shown, cx)),
        shown: true,
    });
    (dashboard, host, cx)
}

fn hold(dashboard: &Entity<Dashboard>, names: &[&str], cx: &mut VisualTestContext) {
    let list = listed(names);
    dashboard.update(cx, |dashboard, _| {
        dashboard.data.terminals.insert("T-0141".into(), list);
    });
}

fn show(host: &Entity<Host>, shown: bool, cx: &mut VisualTestContext) {
    host.update(cx, |host, cx| {
        host.shown = shown;
        host.panes.update(cx, |_, cx| cx.notify());
        cx.notify();
    });
}

fn open_task_in(host: &Entity<Host>, cx: &mut VisualTestContext) {
    host.update(cx, |host, cx| {
        host.panes
            .update(cx, |panes, cx| panes.set_task(Some("T-0141".into()), cx));
    });
}

/// Review of T-0211: the client's own read of a newly shown task can land before the grid's read,
/// so the grid stops waiting. Its read answers later, while another view fills the window. That
/// answer must not end the next wait, or a closed shell of a stale list gets a terminal unread.
#[gpui::test]
fn an_answer_the_grid_no_longer_waits_for_ends_no_later_wait(cx: &mut TestAppContext) {
    let (dashboard, host, cx) = hosted(cx);
    hold(&dashboard, &["1", "8"], cx);
    open_task_in(&host, cx);
    hold(&dashboard, &["1"], cx);
    show(&host, true, cx);
    show(&host, false, cx);
    cx.run_until_parked();

    // The daemon closed Terminal 9 while the list was not read.
    hold(&dashboard, &["1", "9"], cx);
    show(&host, true, cx);
    cx.run_until_parked();

    assert!(
        !cached("T-0141/9", cx),
        "the old answer let Terminal 9 skip its read"
    );
    assert!(cached("T-0141/1", cx), "Terminal 1 did not show");
}

/// Review of T-0211: the grid's read answers while another view fills the window. Minutes later
/// the grid shows again with a stale list, so that answer is too old to end the wait.
#[gpui::test]
fn an_answer_that_waited_long_for_a_draw_ends_no_wait(cx: &mut TestAppContext) {
    let (dashboard, host, cx) = hosted(cx);
    hold(&dashboard, &["1", "8"], cx);
    open_task_in(&host, cx);
    show(&host, false, cx);
    cx.run_until_parked();

    cx.executor().advance_clock(Duration::from_secs(60));
    // The daemon closed Terminal 9 while the list was not read.
    hold(&dashboard, &["1", "9"], cx);
    show(&host, true, cx);
    cx.run_until_parked();

    assert!(
        !cached("T-0141/9", cx),
        "the old answer let Terminal 9 skip its read"
    );
    assert!(cached("T-0141/1", cx), "Terminal 1 did not show");
}

/// The grid of T-0146 once the feed brought a list with Terminals 1 and 2, `age` ago. The fake
/// daemon lists Terminals 1, 2, 10 and 12, so a read of the grid's own shows in the list held.
fn open_after_a_feed_list(
    age: Duration,
    cx: &mut TestAppContext,
) -> (Entity<Dashboard>, &mut VisualTestContext) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let dashboard = cx.new(|cx| Dashboard::new(Ok(source), Default::default(), cx));
    cx.run_until_parked();
    dashboard.update(cx, |dashboard, cx| {
        let now = cx.background_executor().now();
        let list = listed(&["1", "2"]);
        dashboard.data.terminals.insert("T-0146".into(), list);
        dashboard.data.list_came("T-0146", now);
    });
    cx.executor().advance_clock(age);
    let shown = dashboard.clone();
    let (panes, cx) = cx.add_window_view(move |_, cx| ShellPanes::new(shown, cx));
    panes.update(cx, |panes, cx| panes.set_task(Some("T-0146".into()), cx));
    cx.run_until_parked();
    (dashboard, cx)
}

fn held(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) -> Vec<String> {
    dashboard.read_with(cx, |dashboard, _| {
        dashboard.data.terminals["T-0146"].terminals.clone()
    })
}

/// T-0420: after Approve the feed brings the list with the shell of the next stage. The grid
/// read the list once more for that shell and drew the skeleton in place of every pane.
#[gpui::test]
fn a_shell_of_a_list_the_feed_just_brought_gets_its_terminal_with_no_read(cx: &mut TestAppContext) {
    let (dashboard, cx) = open_after_a_feed_list(Duration::ZERO, cx);

    assert!(cached("T-0146/2", cx), "Terminal 2 did not show");
    assert_eq!(held(&dashboard, cx), ["1", "2"], "the grid read the list");
}

#[gpui::test]
fn a_shell_of_a_list_the_feed_brought_long_ago_still_waits_for_a_read(cx: &mut TestAppContext) {
    let (dashboard, cx) = open_after_a_feed_list(Duration::from_secs(2), cx);

    assert_eq!(
        held(&dashboard, cx),
        ["1", "2", "10", "12"],
        "the grid trusted an old list"
    );
}

fn shown(panes: &Entity<ShellPanes>, cx: &mut VisualTestContext) -> Option<String> {
    panes.read_with(cx, |panes, _| panes.shown.clone())
}

/// The terminals of T-0146 the grid drew last.
fn drawn(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|_, cx| TerminalCache::claimed(Owner::Workspace, cx))
        .into_iter()
        .filter_map(|key| key.strip_prefix("T-0146/").map(str::to_owned))
        .collect()
}

fn maximized(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) -> bool {
    dashboard.read_with(cx, |dashboard, _| dashboard.is_maximized("T-0146"))
}

/// T-0287: maximize is a mode of the task. Switching terminals keeps it, and so does another
/// task; only Restore ends it.
#[gpui::test]
fn a_maximized_task_shows_each_terminal_switched_to_full_size(cx: &mut TestAppContext) {
    // The fake daemon lists Terminals 1, 2, 10 and 12 for T-0146.
    let (dashboard, panes, cx) = open_task("T-0146", listed(&["1", "2", "10", "12"]), cx);

    panes.update(cx, |panes, cx| panes.toggle_maximized("10", cx));
    cx.run_until_parked();
    assert!(maximized(&dashboard, cx));
    assert_eq!(shown(&panes, cx).as_deref(), Some("10"));
    assert_eq!(drawn(cx), ["10"]);

    // A sidebar terminal row asks for Terminal 2.
    dashboard.update(cx, |dashboard, cx| {
        dashboard.open_shell("T-0146", Some("2".into()), cx)
    });
    panes.update(cx, |_, cx| cx.notify());
    cx.run_until_parked();
    assert!(maximized(&dashboard, cx), "switching ended the mode");
    assert_eq!(shown(&panes, cx).as_deref(), Some("2"));
    assert_eq!(drawn(cx), ["2"], "the switch drew more than Terminal 2");

    // Another task and back: the mode stays, the first agent terminal shows.
    panes.update(cx, |panes, cx| panes.set_task(Some("T-0141".into()), cx));
    cx.run_until_parked();
    panes.update(cx, |panes, cx| panes.set_task(Some("T-0146".into()), cx));
    cx.run_until_parked();
    assert!(maximized(&dashboard, cx), "another task ended the mode");
    assert_eq!(shown(&panes, cx).as_deref(), Some("1"));
    assert_eq!(drawn(cx), ["1"]);

    panes.update(cx, |panes, cx| panes.toggle_maximized("1", cx));
    cx.run_until_parked();
    assert!(!maximized(&dashboard, cx), "Restore kept the mode");
    // The claim is a sorted set of keys.
    assert_eq!(
        drawn(cx),
        ["1", "10", "12", "2"],
        "Restore did not draw every pane"
    );
}

fn add_terminal(panes: &Entity<ShellPanes>, cx: &mut VisualTestContext) -> Option<String> {
    panes.update(cx, |panes, cx| panes.add(cx));
    panes.read_with(cx, |panes, _| panes.added.last().cloned())
}

/// T-0419: a terminal opened by hand took the number of a stage's lane, so that stage pasted its
/// prompt into it and closed it at its end.
#[gpui::test]
fn new_terminal_skips_the_names_the_stages_may_use(cx: &mut TestAppContext) {
    let (dashboard, panes, cx) = open_task("T-0141", listed(&["1"]), cx);
    dashboard.update(cx, |dashboard, _| {
        let list = dashboard.data.terminals.get_mut("T-0141").unwrap();
        list.reserved = vec!["1".into(), "2".into()];
    });

    assert_eq!(add_terminal(&panes, cx).as_deref(), Some("3"));
}

#[gpui::test]
fn new_terminal_waits_for_the_list_of_a_running_task(cx: &mut TestAppContext) {
    let (dashboard, panes, cx) = open_task("T-0141", listed(&["1"]), cx);
    dashboard.update(cx, |dashboard, _| {
        dashboard.data.terminals.remove("T-0141");
    });

    assert_eq!(add_terminal(&panes, cx), None);
}

/// T-0421: the close of Terminal 2 was still on its way when New terminal gave 2 again.
#[gpui::test]
fn new_terminal_skips_the_name_of_a_terminal_that_still_closes(cx: &mut TestAppContext) {
    let (_dashboard, panes, cx) = open_task("T-0141", listed(&["1", "2"]), cx);
    panes.update(cx, |panes, _| {
        panes.closing.insert("2".to_owned());
    });

    assert_eq!(add_terminal(&panes, cx).as_deref(), Some("3"));
}

/// No stage of T-0146 keeps a name, so its next new terminal is Terminal 3.
fn free_names(dashboard: &Entity<Dashboard>, cx: &mut VisualTestContext) {
    dashboard.update(cx, |dashboard, _| {
        let list = dashboard.data.terminals.get_mut("T-0146").unwrap();
        list.reserved.clear();
    });
}

/// Puts `status` on a terminal on screen and draws it. Returns the terminal's entity.
fn set_status(key: &str, status: TerminalStatus, cx: &mut VisualTestContext) -> EntityId {
    let terminal = cx.update(|_, cx| TerminalCache::cached(key, cx));
    let terminal = terminal.expect("the terminal is on screen");
    terminal.update(cx, |terminal, cx| {
        terminal.set_status(status);
        cx.notify();
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    terminal.entity_id()
}

/// T-0519 K4: the new terminal opened in another pane, and the refused one stayed with its strip.
#[gpui::test]
fn a_new_terminal_takes_the_pane_of_one_that_could_not_start(cx: &mut TestAppContext) {
    let (dashboard, panes, cx) = open_task("T-0146", listed(&["1", "2", "10", "12"]), cx);
    free_names(&dashboard, cx);
    assert_eq!(add_terminal(&panes, cx).as_deref(), Some("3"));
    cx.run_until_parked();
    let shown = drawn(cx);
    let refused = TerminalStatus::Failed("The workspace is being removed".into());
    let old = set_status("T-0146/3", refused, cx);

    click_on(cx, "T-0146/3-restart");
    cx.run_until_parked();

    assert_eq!(drawn(cx), shown, "the grid has other panes");
    let (new, status) = cx.update(|_, cx| {
        let new = TerminalCache::cached("T-0146/3", cx).map(|terminal| terminal.entity_id());
        (new, TerminalCache::status("T-0146/3", cx))
    });
    assert_ne!(new, Some(old), "the refused terminal is still there");
    assert!(
        !matches!(status, None | Some(TerminalStatus::Failed(_))),
        "{status:?}"
    );
}

#[gpui::test]
fn a_new_terminal_after_an_ended_one_gets_a_pane_of_its_own(cx: &mut TestAppContext) {
    let (dashboard, _, cx) = open_task("T-0146", listed(&["1", "2", "10", "12"]), cx);
    free_names(&dashboard, cx);
    let old = set_status("T-0146/2", TerminalStatus::Ended { code: Some(0) }, cx);

    click_on(cx, "T-0146/2-again");
    cx.run_until_parked();

    assert_eq!(drawn(cx), ["1", "10", "12", "2", "3"]);
    let kept = cx.update(|_, cx| TerminalCache::cached("T-0146/2", cx));
    assert_eq!(kept.map(|terminal| terminal.entity_id()), Some(old));
}

/// T-0519 M9: the new terminal got the name of an ended one that had left the grid, and showed
/// its old screen instead of a new shell.
#[gpui::test]
fn a_new_terminal_with_the_name_of_an_ended_one_is_a_new_shell(cx: &mut TestAppContext) {
    let (dashboard, panes, cx) = open_task("T-0146", listed(&["1", "2", "10", "12"]), cx);
    free_names(&dashboard, cx);
    let old = cx.update(|window, cx| {
        let source = Arc::new(Source::FakeDaemon);
        let kept = TerminalCache::terminal(&source, "T-0146", "3", window, cx);
        kept.update(cx, |terminal, _| {
            terminal.set_status(TerminalStatus::Ended { code: Some(0) })
        });
        kept.entity_id()
    });

    assert_eq!(add_terminal(&panes, cx).as_deref(), Some("3"));
    cx.run_until_parked();

    let new = cx.update(|_, cx| TerminalCache::cached("T-0146/3", cx));
    assert_ne!(new.expect("the new terminal shows").entity_id(), old);
}
