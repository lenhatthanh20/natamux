use std::sync::Arc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use natamux_client::TerminalEvent;
use ui::prelude::*;

use super::{FIND_WAIT, MOST, TerminalFind, count_label};
use crate::app::source::Source;
use crate::app::test_views;
use crate::terminals::remote_terminal::{RemoteTerminal, Target};
use crate::terminals::terminal_screen::terminal_screen;

struct Host {
    terminal: Entity<RemoteTerminal>,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(terminal_screen(&self.terminal, false, cx))
    }
}

// Review of T-0210: the bar kept the screen it opened on, so after a snapshot swapped in a new
// screen it searched the old one and found nothing.
#[gpui::test]
fn the_bar_searches_the_screen_a_snapshot_swapped_in(cx: &mut TestAppContext) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let (host, cx) = cx.add_window_view(move |window, cx| {
        let target = Target {
            task_id: "T-0146".into(),
            terminal: "1".into(),
        };
        let terminal = cx.new(|cx| RemoteTerminal::new(source, target, window, cx));
        Host { terminal }
    });
    cx.run_until_parked();
    let terminal = host.read_with(cx, |host, _| host.terminal.clone());
    let opened_on = terminal.read_with(cx, |terminal, _| terminal.terminal().entity_id());
    let find = host.update_in(cx, |_, window, cx| {
        cx.new(|cx| TerminalFind::new(terminal.clone(), window, cx))
    });

    let snapshot = b"needle in a snapshot".to_vec();
    let offset = snapshot.len() as u64;
    terminal.update_in(cx, |terminal, window, cx| {
        terminal.apply(
            vec![
                TerminalEvent::Reset { cols: 80, rows: 24 },
                TerminalEvent::Output {
                    bytes: snapshot,
                    end: None,
                },
                TerminalEvent::CaughtUp { offset },
            ],
            window,
            cx,
        )
    });
    cx.run_until_parked();
    assert_ne!(
        terminal.read_with(cx, |terminal, _| terminal.terminal().entity_id()),
        opened_on,
        "the snapshot did not swap the screen"
    );

    find.update_in(cx, |find, window, cx| find.set_term("needle", window, cx));
    cx.executor().advance_clock(FIND_WAIT);
    cx.run_until_parked();
    let found = terminal.read_with(cx, |terminal, cx| terminal.match_count(cx));
    assert_eq!(found, 1);
    assert_eq!(
        find.read_with(cx, |find, _| find.results),
        Some((Some(0), 1))
    );
}

/// A window with a terminal that shows `screen`, and a find bar on it.
fn bar_on<'a>(
    screen: &str,
    cx: &'a mut TestAppContext,
) -> (
    Entity<RemoteTerminal>,
    Entity<TerminalFind>,
    &'a mut VisualTestContext,
) {
    test_views::init(cx);
    let source = Arc::new(Source::FakeDaemon);
    let (host, cx) = cx.add_window_view(move |window, cx| {
        let target = Target {
            task_id: "T-0146".into(),
            terminal: "1".into(),
        };
        let terminal = cx.new(|cx| RemoteTerminal::new(source, target, window, cx));
        Host { terminal }
    });
    cx.run_until_parked();
    let terminal = host.read_with(cx, |host, _| host.terminal.clone());
    let find = host.update_in(cx, |_, window, cx| {
        cx.new(|cx| TerminalFind::new(terminal.clone(), window, cx))
    });
    let bytes = screen.as_bytes().to_vec();
    let offset = bytes.len() as u64;
    terminal.update_in(cx, |terminal, window, cx| {
        terminal.apply(
            vec![
                TerminalEvent::Reset { cols: 80, rows: 24 },
                TerminalEvent::Output { bytes, end: None },
                TerminalEvent::CaughtUp { offset },
            ],
            window,
            cx,
        )
    });
    cx.run_until_parked();
    (terminal, find, cx)
}

// B-T2: each key scanned the whole history at once.
#[gpui::test]
fn typing_scans_once_the_term_stays_for_120_ms(cx: &mut TestAppContext) {
    let (terminal, find, cx) = bar_on("needle and nee", cx);
    find.update_in(cx, |find, window, cx| find.set_term("nee", window, cx));
    cx.executor().advance_clock(FIND_WAIT / 2);
    cx.run_until_parked();
    assert_eq!(find.read_with(cx, |find, _| find.results), None);
    find.update_in(cx, |find, window, cx| find.set_term("needle", window, cx));
    cx.executor().advance_clock(FIND_WAIT / 2);
    cx.run_until_parked();
    // The first term's wait ended, but a newer term came: no scan of it.
    assert_eq!(find.read_with(cx, |find, _| find.results), None);
    cx.executor().advance_clock(FIND_WAIT);
    cx.run_until_parked();
    assert_eq!(
        find.read_with(cx, |find, _| find.results),
        Some((Some(0), 1))
    );
    assert_eq!(
        terminal.read_with(cx, |terminal, cx| terminal.match_count(cx)),
        1
    );
}

#[gpui::test]
fn clearing_the_term_stops_the_scan_before(cx: &mut TestAppContext) {
    let (terminal, find, cx) = bar_on("needle", cx);
    find.update_in(cx, |find, window, cx| find.set_term("needle", window, cx));
    let first = find.read_with(cx, |find, _| find.cancel.clone());
    find.update_in(cx, |find, window, cx| find.set_term("", window, cx));
    assert!(first.load(std::sync::atomic::Ordering::Relaxed));
    cx.executor().advance_clock(FIND_WAIT * 2);
    cx.run_until_parked();
    assert_eq!(find.read_with(cx, |find, _| find.results), None);
    assert_eq!(
        terminal.read_with(cx, |terminal, cx| terminal.match_count(cx)),
        0
    );
}

#[test]
fn more_than_ten_thousand_matches_show_a_plus() {
    use crate::terminals::term::model::find_scan::MAX_MATCHES;

    assert_eq!(MOST, "10,000+");
    assert_eq!(MAX_MATCHES, 10_000);
    let (third, none) = (Some((Some(2), 10_000)), Some((None, 10_000)));
    assert_eq!(count_label("x", third, true), "3 of 10,000+");
    assert_eq!(count_label("x", none, true), "10,000+ found");
    assert_eq!(count_label("x", third, false), "3 of 10000");
    assert_eq!(count_label("", third, true), "");
}
