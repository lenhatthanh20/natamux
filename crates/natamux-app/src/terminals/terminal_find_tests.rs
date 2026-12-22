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

// Regression (T-0515 M77): "No results" left the hit of the term before selected.
#[gpui::test]
fn a_term_with_no_results_drops_the_selected_match(cx: &mut TestAppContext) {
    let (terminal, find, cx) = bar_on("needle and hay", cx);
    let model = terminal.read_with(cx, |terminal, _| terminal.terminal().clone());
    let mut selected_after = |term: &str| {
        find.update_in(cx, |find, window, cx| find.set_term(term, window, cx));
        cx.executor().advance_clock(FIND_WAIT);
        cx.run_until_parked();
        model.update(cx, |model, cx| {
            model.sync(cx);
            model.last_content().selection_text.clone()
        })
    };
    assert_eq!(selected_after("needle").as_deref(), Some("needle"));
    assert_eq!(selected_after("zzz"), None);
    assert_eq!(selected_after("hay").as_deref(), Some("hay"));
    assert_eq!(selected_after(""), None);

    // A selection the user made is no hit: it stays.
    model.update(cx, |model, _| model.select_all());
    find.update_in(cx, |find, window, cx| find.set_term("zzz", window, cx));
    cx.executor().advance_clock(FIND_WAIT);
    cx.run_until_parked();
    let text = model.update(cx, |model, cx| {
        model.sync(cx);
        model.last_content().selection_text.clone()
    });
    assert!(text.is_some_and(|text| text.contains("needle and hay")));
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

// B12: the matches were of one scan; new output left the count and the marks stale.
#[gpui::test]
fn new_output_scans_again_and_keeps_the_active_match(cx: &mut TestAppContext) {
    let (terminal, find, cx) = bar_on("needle one\nneedle two\n", cx);
    find.update_in(cx, |find, window, cx| find.set_term("needle", window, cx));
    cx.executor().advance_clock(FIND_WAIT);
    cx.run_until_parked();
    assert_eq!(
        find.update_in(cx, |find, _, cx| {
            find.step(true, cx);
            find.results
        }),
        Some((Some(1), 2))
    );

    let model = terminal.read_with(cx, |terminal, _| terminal.terminal().clone());
    let lines = "filler\n".repeat(300);
    model.update(cx, |model, cx| {
        model.write_output(lines.as_bytes(), cx);
        model.write_output(b"needle three\n", cx);
    });
    cx.executor().advance_clock(FIND_WAIT);
    cx.run_until_parked();
    assert_eq!(
        find.read_with(cx, |find, _| find.results),
        Some((Some(1), 3))
    );
    assert_eq!(
        terminal.read_with(cx, |terminal, cx| terminal.match_count(cx)),
        3
    );
    let lines: Vec<i32> = model.read_with(cx, |model, _| {
        let lines = model.matches.iter().map(|found| found.start().line.0);
        lines.collect()
    });
    // The grid scrolled: the old matches went up into the history, the new one is on screen.
    assert!(lines[0] < 0 && lines[1] < 0, "{lines:?}");
    assert!(lines[2] >= 0, "{lines:?}");
}

#[gpui::test]
fn replaced_output_gives_the_count_of_the_new_screen(cx: &mut TestAppContext) {
    let (terminal, find, cx) = bar_on("needle\n", cx);
    find.update_in(cx, |find, window, cx| find.set_term("needle", window, cx));
    cx.executor().advance_clock(FIND_WAIT);
    cx.run_until_parked();
    assert_eq!(
        find.read_with(cx, |find, _| find.results),
        Some((Some(0), 1))
    );

    let model = terminal.read_with(cx, |terminal, _| terminal.terminal().clone());
    model
        .update(cx, |model, cx| {
            model.replace_display_output(b"needle needle needle", cx)
        })
        .unwrap();
    cx.executor().advance_clock(FIND_WAIT);
    cx.run_until_parked();
    assert_eq!(
        find.read_with(cx, |find, _| find.results),
        Some((Some(0), 3))
    );
    assert_eq!(
        terminal.read_with(cx, |terminal, cx| terminal.match_count(cx)),
        3
    );
}

#[gpui::test]
fn a_burst_of_output_scans_once(cx: &mut TestAppContext) {
    let (terminal, find, cx) = bar_on("needle\n", cx);
    find.update_in(cx, |find, window, cx| find.set_term("needle", window, cx));
    cx.executor().advance_clock(FIND_WAIT);
    cx.run_until_parked();
    let before = find.read_with(cx, |find, _| find.scans);

    let model = terminal.read_with(cx, |terminal, _| terminal.terminal().clone());
    for _ in 0..50 {
        model.update(cx, |model, cx| model.write_output(b"chunk\n", cx));
    }
    cx.executor().advance_clock(FIND_WAIT);
    cx.run_until_parked();
    assert_eq!(find.read_with(cx, |find, _| find.scans), before + 1);
}
