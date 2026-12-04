//! A catch-up snapshot brings the full history, and the screen built from it keeps all of it
//! (T-0403). A catch-up once held only the last 1000 rows, so a terminal that fell behind while
//! hidden lost the rows above them when it was shown again.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::TestAppContext;
use natamux_client::TerminalEvent;

use super::super::tests::{apply, open, output, reset, shown_text};

/// More than the old cap of a catch-up, and less than the history of a wide test pane.
const ROWS: usize = 1200;

#[gpui::test]
fn a_catch_up_snapshot_keeps_the_oldest_row_of_its_history(cx: &mut TestAppContext) {
    let (terminal, cx) = open(cx);
    let history: String = (0..ROWS)
        .map(|row| format!("history row {row:04}\r\n"))
        .collect();
    let end = history.len() as u64;
    // The terminal already showed a screen, so this snapshot gets a screen of its own.
    let events = vec![
        reset(),
        output(&history, None),
        TerminalEvent::CaughtUp { offset: end },
    ];
    apply(&terminal, events, cx);

    // All the text of the new screen and the history above it.
    let text = shown_text(&terminal, cx);
    assert!(
        text.contains("history row 0000"),
        "the oldest row is gone: the text starts with {:?}",
        text.lines().next()
    );
    assert!(text.contains(&format!("history row {:04}", ROWS - 1)));
}
