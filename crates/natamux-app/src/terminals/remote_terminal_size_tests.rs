//! A terminal that comes back on screen tells its shell no size from before it was hidden
//! (T-0403): that one and then the real one are two resizes, and Claude Code draws its whole
//! screen again at each new width. And a shell never stays at another size than its pane
//! (T-0407): Claude Code then draws its prompt box for the wrong rows and columns.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Entity, Pixels, TestAppContext, VisualTestContext, size};
use natamux_client::TerminalEvent;
use ui::prelude::*;

use super::super::behaviour_tests::{Host, PANE, content, draw, open, settle, zed};
use super::super::{RemoteTerminal, sent};
use super::SIZE_SETTLE;

fn hide_and_show(terminal: &Entity<RemoteTerminal>, cx: &mut VisualTestContext) {
    terminal.update(cx, |terminal, cx| {
        terminal.set_visible(false, cx);
        terminal.set_visible(true, cx);
    });
}

fn resize_pane(host: &Entity<Host>, width: Pixels, cx: &mut VisualTestContext) {
    host.update(cx, |host, cx| {
        host.size = size(width, PANE.height);
        cx.notify();
    });
    cx.simulate_resize(size(width + px(40.), PANE.height + px(40.)));
}

#[gpui::test]
fn a_show_at_the_same_grid_tells_the_shell_no_new_size(cx: &mut TestAppContext) {
    let (_, terminal, cx) = open(cx, PANE, false);
    let size = terminal.read_with(cx, |terminal, _| terminal.size);
    sent::sizes();

    hide_and_show(&terminal, cx);
    settle(cx);
    // The size the shell has, once: the client sends a resize only for another size.
    assert_eq!(sent::sizes(), [size]);
    settle(cx);
    assert!(sent::sizes().is_empty(), "a later frame told a size again");
}

#[gpui::test]
fn a_show_at_another_grid_tells_the_new_size_once(cx: &mut TestAppContext) {
    let (host, terminal, cx) = open(cx, PANE, false);
    let old = terminal.read_with(cx, |terminal, _| terminal.size);
    sent::sizes();

    hide_and_show(&terminal, cx);
    resize_pane(&host, PANE.width + px(160.), cx);
    settle(cx);
    let told = sent::sizes();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].0 > old.0, "{told:?} after {old:?}");
    assert_eq!(terminal.read_with(cx, |terminal, _| terminal.size), told[0]);
}

fn apply(
    terminal: &Entity<RemoteTerminal>,
    events: Vec<TerminalEvent>,
    cx: &mut VisualTestContext,
) {
    terminal.update_in(cx, |terminal, window, cx| {
        terminal.apply(events, window, cx)
    });
    cx.run_until_parked();
}

/// The settle timer's time passes, with no frame drawn.
fn wait_settle(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(SIZE_SETTLE);
    cx.run_until_parked();
}

/// The race of T-0407: a snapshot starts at the old pane size, the pane lays out at a new one,
/// and the snapshot's screen is swapped in before the settle timer fires and before any draw.
/// That screen's grid is still the old one. Gives the old size.
fn swap_before_the_settle_timer(
    host: &Entity<Host>,
    terminal: &Entity<RemoteTerminal>,
    cx: &mut VisualTestContext,
) -> (u16, u16) {
    let old = terminal.read_with(cx, |terminal, _| terminal.size);
    // A later snapshot: it gets a screen of its own.
    terminal.update(cx, |terminal, _| terminal.drawn = true);
    apply(
        terminal,
        vec![TerminalEvent::Reset { cols: 80, rows: 20 }],
        cx,
    );
    resize_pane(host, PANE.width + px(160.), cx);
    draw(cx);
    let view = terminal.read_with(cx, |terminal, _| terminal.view.entity_id());
    let end = vec![
        TerminalEvent::Output {
            bytes: b"x".to_vec(),
            end: None,
        },
        TerminalEvent::CaughtUp { offset: 1 },
    ];
    apply(terminal, end, cx);
    let swapped = terminal.read_with(cx, |terminal, _| terminal.view.entity_id());
    assert_ne!(swapped, view, "no swap");
    wait_settle(cx);
    draw(cx);
    wait_settle(cx);
    old
}

#[gpui::test]
fn a_screen_swapped_in_before_the_timer_gets_the_panes_size(cx: &mut TestAppContext) {
    let (host, terminal, cx) = open(cx, PANE, false);
    sent::sizes();

    let old = swap_before_the_settle_timer(&host, &terminal, cx);
    let told = sent::sizes();
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].0 > old.0, "{told:?} after {old:?}");
    assert_eq!(terminal.read_with(cx, |terminal, _| terminal.size), told[0]);
    settle(cx);
    assert!(sent::sizes().is_empty(), "a later frame told a size again");
}

#[gpui::test]
fn a_swapped_screen_confirms_no_size_from_before_the_hide(cx: &mut TestAppContext) {
    let (host, terminal, cx) = open(cx, PANE, false);
    hide_and_show(&terminal, cx);
    sent::sizes();

    let old = swap_before_the_settle_timer(&host, &terminal, cx);
    let told = sent::sizes();
    // Not the old size first: that one and the real one are two resizes.
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].0 > old.0, "{told:?} after {old:?}");
}

// T-0446: the daemon sends a snapshot to a shown, live terminal when its screen took out rows
// that a repaint repeated. A size told after it would make Claude Code paint once more.
#[gpui::test]
fn a_snapshot_at_the_panes_size_swaps_the_screen_and_tells_no_size(cx: &mut TestAppContext) {
    let (_, terminal, cx) = open(cx, PANE, false);
    let size = terminal.read_with(cx, |terminal, _| terminal.size);
    terminal.update(cx, |terminal, _| terminal.drawn = true);
    let view = terminal.read_with(cx, |terminal, _| terminal.view.entity_id());
    sent::sizes();

    let snapshot = vec![
        TerminalEvent::Reset {
            cols: size.0,
            rows: size.1,
        },
        TerminalEvent::Output {
            bytes: b"clean".to_vec(),
            end: None,
        },
        TerminalEvent::CaughtUp { offset: 5 },
    ];
    apply(&terminal, snapshot, cx);
    let swapped = terminal.read_with(cx, |terminal, _| terminal.view.entity_id());
    assert_ne!(swapped, view, "no swap");
    settle(cx);
    settle(cx);
    assert!(sent::sizes().is_empty(), "the swap told a size");
    assert_eq!(terminal.read_with(cx, |terminal, _| terminal.size), size);
}

/// A pane that changed while its terminal attached (34 x 39, then 80 x 20): the snapshot is of
/// the old size. Written into fewer rows, the empty rows under its text pushed the text into the
/// history, and the pane was blank.
#[gpui::test]
fn a_snapshot_of_another_size_than_the_pane_shows_its_text(cx: &mut TestAppContext) {
    let (_, terminal, cx) = open(cx, PANE, false);
    let pane = terminal.read_with(cx, |terminal, _| terminal.size);
    let old = (34, 39);
    assert!(pane.1 < old.1, "{pane:?}");
    // 50 rows of history, two rows of text and 37 empty ones, then the cursor under the text.
    let mut bytes = "history\r\n".repeat(50);
    bytes.push_str("shown-one\r\nshown-two\r\n");
    bytes.push_str(&"\r\n".repeat(36));
    bytes.push_str("\x1b[3;1H");

    // The first attach, and a later snapshot.
    for drawn in [false, true] {
        terminal.update(cx, |terminal, _| {
            terminal.drawn = drawn;
            (terminal.size, terminal.seen) = (old, Some(old));
        });
        sent::sizes();
        let reset = TerminalEvent::Reset {
            cols: old.0,
            rows: old.1,
        };
        let output = TerminalEvent::Output {
            bytes: bytes.clone().into_bytes(),
            end: None,
        };
        apply(&terminal, vec![reset, output], cx);
        let replaying = terminal.read_with(cx, |terminal, _| terminal.replaying());
        assert_eq!(replaying, !drawn, "the skeleton");
        apply(&terminal, vec![TerminalEvent::CaughtUp { offset: 1 }], cx);
        settle(cx);
        settle(cx);

        let shown: String = content(&terminal, cx, |content| {
            content.cells.iter().map(|cell| cell.cell.c).collect()
        });
        for text in ["shown-one", "shown-two"] {
            assert!(shown.contains(text), "drawn {drawn}: {text} is not shown");
        }
        assert_eq!(sent::sizes(), [pane], "drawn {drawn}");
        // The new screen has the focus of the old one, and its keys reach the shell.
        let focused = terminal.update_in(cx, |terminal, window, cx| terminal.has_focus(window, cx));
        assert!(focused, "drawn {drawn}: the focus was lost");
        sent::take();
        zed(&terminal, cx).update(cx, |screen, _| screen.type_bytes(b"k".to_vec()));
        cx.run_until_parked();
        assert_eq!(sent::take(), ["k"], "drawn {drawn}");
    }
}

/// A socket lost while a snapshot of another size came: the next one, of the pane's size, is
/// shown, not the one cut short.
#[gpui::test]
fn a_new_first_snapshot_drops_the_screen_of_the_one_before(cx: &mut TestAppContext) {
    let (_, terminal, cx) = open(cx, PANE, false);
    let (cols, rows) = terminal.read_with(cx, |terminal, _| terminal.size);
    terminal.update(cx, |terminal, _| terminal.drawn = false);
    let output = |text: &str| TerminalEvent::Output {
        bytes: text.as_bytes().to_vec(),
        end: None,
    };
    let events = vec![
        TerminalEvent::Reset { cols: 34, rows: 39 },
        output("cut-short"),
        TerminalEvent::Reset { cols, rows },
        output("whole"),
        TerminalEvent::CaughtUp { offset: 5 },
    ];
    apply(&terminal, events, cx);
    settle(cx);
    let text = zed(&terminal, cx).read_with(cx, |screen, _| screen.get_content());
    assert!(text.contains("whole"), "{text}");
    assert!(!text.contains("cut-short"), "{text}");
}

#[gpui::test]
fn a_shell_left_at_another_size_heals_at_the_next_frame(cx: &mut TestAppContext) {
    let (_, terminal, cx) = open(cx, PANE, false);
    let pane = terminal.read_with(cx, |terminal, _| terminal.size);
    sent::sizes();
    // The state of the report: the shell was told another size, the pane laid out since, and
    // no timer waits.
    let stale = (pane.0, pane.1 + 23);
    terminal.update(cx, |terminal, _| {
        terminal.size = stale;
        terminal.seen = Some(stale);
    });

    draw(cx);
    assert!(sent::sizes().is_empty(), "the size did not wait to hold");
    wait_settle(cx);
    assert_eq!(sent::sizes(), [pane]);
    assert_eq!(terminal.read_with(cx, |terminal, _| terminal.size), pane);
    settle(cx);
    assert!(sent::sizes().is_empty(), "a later frame told a size again");
}

#[gpui::test]
fn a_pane_that_keeps_its_size_tells_nothing_and_waits_for_nothing(cx: &mut TestAppContext) {
    let (_, terminal, cx) = open(cx, PANE, false);
    sent::sizes();

    settle(cx);
    settle(cx);
    assert!(sent::sizes().is_empty());
    assert!(!terminal.read_with(cx, |terminal, _| terminal.waiting));
}
