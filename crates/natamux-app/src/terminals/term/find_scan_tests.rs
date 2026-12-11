//! The sliced scan of a terminal find on a real screen (B-T2).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::atomic::{AtomicBool, Ordering};

use alacritty_terminal::grid::Dimensions;
use gpui::{AppContext as _, Entity, TestAppContext};

use super::{MAX_MATCHES, scan};
use crate::terminals::term::model::tests::{bounds, settle};
use crate::terminals::term::model::{Search, TermModel};
use crate::terminals::term::writer::TermWriter;

type Model = Entity<TermModel>;

/// A model with `history` lines of history and `text` written to it, and its writer.
fn long_screen(text: &str, history: usize, cx: &mut TestAppContext) -> (Model, TermWriter) {
    crate::app::test_views::init(cx);
    let model = cx.new(|cx| TermModel::new(Some(history), Some(bounds(40, 5)), cx));
    let writer = model.read_with(cx, |model, _| model.display_only_writer());
    let mut writer = writer.unwrap();
    writer.write(text.as_bytes());
    settle(&model, cx);
    (model, writer)
}

fn numbered(count: usize) -> String {
    (1..=count).map(|n| format!("row {n}\r\n")).collect()
}

// B-T2: the scan held the screen's lock for the whole history, so output waited for it.
#[gpui::test]
fn a_scan_lets_output_in_between_its_slices(cx: &mut TestAppContext) {
    let (model, mut writer) = long_screen(&numbered(4_500), 10_000, cx);
    let term = model.read_with(cx, |model, _| model.term.clone());
    let mut regex = Search::new("row").unwrap().0;
    let cancel = AtomicBool::new(false);
    let mut writes = 0;
    let found = scan(&term, &mut regex, &cancel, || {
        // Blocks forever if the scan still held the lock.
        writer.write(b"out\r\n");
        writes += 1;
    })
    .unwrap();
    assert!(writes >= 4, "only {writes} breaks in the scan");
    assert!(!found.capped);
    // Each write moved the lines, and no row was skipped for it.
    assert_eq!(found.matches.len(), 4_500);
    let starts: Vec<_> = found.matches.iter().map(|one| *one.start()).collect();
    assert!(starts.is_sorted(), "the matches are not in grid order");
}

// B-T2 review: a full history keeps its top line while output moves the rows up, so the scan
// took no move and skipped as many rows as were written between two slices.
#[gpui::test]
fn a_scan_skips_no_row_when_the_history_is_full(cx: &mut TestAppContext) {
    let (model, mut writer) = long_screen(&numbered(4_500), 3_000, cx);
    let term = model.read_with(cx, |model, _| model.term.clone());
    assert_eq!(term.lock().grid().history_size(), 3_000);
    let cancel = AtomicBool::new(false);
    let mut regex = Search::new("row").unwrap().0;
    let all = scan(&term, &mut regex, &cancel, || {})
        .unwrap()
        .matches
        .len();
    let mut writes = 0;
    let found = scan(&term, &mut regex, &cancel, || {
        // Drops rows from the top, which the scan already searched.
        writer.write(b"out\r\nout\r\nout\r\n");
        writes += 1;
    })
    .unwrap();
    assert!(writes >= 2, "only {writes} breaks in the scan");
    assert_eq!(found.matches.len(), all);
}

#[gpui::test]
fn a_cancelled_scan_stops_after_its_slice(cx: &mut TestAppContext) {
    let (model, _writer) = long_screen(&numbered(4_500), 10_000, cx);
    let term = model.read_with(cx, |model, _| model.term.clone());
    let mut regex = Search::new("row").unwrap().0;
    let cancel = AtomicBool::new(false);
    let mut slices = 0;
    let found = scan(&term, &mut regex, &cancel, || {
        slices += 1;
        cancel.store(true, Ordering::Relaxed);
    });
    assert!(found.is_none());
    assert_eq!(slices, 1);
}

#[gpui::test]
fn a_scan_keeps_at_most_ten_thousand_matches(cx: &mut TestAppContext) {
    let (model, _writer) = long_screen(&"z\r\n".repeat(MAX_MATCHES + 1), 20_000, cx);
    let term = model.read_with(cx, |model, _| model.term.clone());
    let cancel = AtomicBool::new(false);
    let mut regex = Search::new("z").unwrap().0;
    let found = scan(&term, &mut regex, &cancel, || {}).unwrap();
    assert_eq!(found.matches.len(), MAX_MATCHES);
    assert!(found.capped);

    let (exact, _writer) = long_screen(&"z\r\n".repeat(MAX_MATCHES), 20_000, cx);
    let term = exact.read_with(cx, |model, _| model.term.clone());
    let mut regex = Search::new("z").unwrap().0;
    let found = scan(&term, &mut regex, &cancel, || {}).unwrap();
    assert_eq!(found.matches.len(), MAX_MATCHES);
    assert!(!found.capped);
}
