//! A newer read of the shown file (C7): a side whose text did not change does no work, the same
//! texts do nothing, a changed side edits its old parse, and the caret and the scroll stay. A
//! large read is worked out on a background thread: the old rows stay meanwhile, a late result
//! never replaces a newer read, and the rows end as those worked out at once.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Entity, TestAppContext, VisualTestContext, point};
use ui::prelude::*;

use super::super::change_rules::Side;
use super::super::{diff_model, diff_rows};
use super::update::{BACKGROUND_BYTES, work};
use super::{DiffOptions, DiffView};
use crate::app::test_views;
use crate::text_view::diff_side::{DiffSide, Reveal, parse_counts};

const ORIGINAL: &str = "fn a() {}\nfn b() {}\nfn c() {}\n";
const FIRST: &str = "fn a() {}\nfn B() {}\nfn c() {}\n";
const SECOND: &str = "fn a() {}\nfn BB() {}\nfn c() {}\n";

fn open(cx: &mut TestAppContext) -> (Entity<DiffView>, &mut VisualTestContext) {
    test_views::init(cx);
    cx.add_window_view(|_, _| DiffView::new())
}

fn read(view: &Entity<DiffView>, version: u64, modified: &str, cx: &mut VisualTestContext) {
    let options = DiffOptions {
        side_by_side: true,
        collapse: false,
        wrap: false,
        ignore_whitespace: false,
    };
    view.update_in(cx, |view, window, cx| {
        view.show(
            "file",
            "x.rs",
            version,
            Some(ORIGINAL),
            modified,
            options,
            window,
            cx,
        )
    });
    cx.run_until_parked();
}

fn sides(view: &Entity<DiffView>, cx: &mut VisualTestContext) -> (DiffSide, DiffSide) {
    view.read_with(cx, |view, _| {
        let sides = view.sides.as_ref().expect("the diff is drawn");
        (
            sides.left.clone().expect("side by side"),
            sides.right.clone(),
        )
    })
}

fn text_version(side: &DiffSide, cx: &mut VisualTestContext) -> u64 {
    cx.update(|_, cx| side.text_version(cx))
}

#[gpui::test]
fn an_update_that_changes_only_the_working_tree_leaves_the_old_side_alone(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    read(&view, 1, FIRST, cx);
    let (left, right) = sides(&view, cx);
    let (left_before, right_before) = (text_version(&left, cx), text_version(&right, cx));
    let (parsed, edited) = parse_counts();

    read(&view, 2, SECOND, cx);

    assert_eq!(text_version(&left, cx), left_before, "no text replace");
    assert_ne!(text_version(&right, cx), right_before);
    let (parsed_now, edited_now) = parse_counts();
    // One parse, of the working tree's file, from its edited old tree.
    assert_eq!((parsed_now - parsed, edited_now - edited), (1, 1));
}

#[gpui::test]
fn an_update_with_the_same_texts_does_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    read(&view, 1, FIRST, cx);
    let (left, right) = sides(&view, cx);
    let before = (
        text_version(&left, cx),
        text_version(&right, cx),
        parse_counts(),
    );
    let old_hunks = view.read_with(cx, |view, _| view.hunks.clone());

    read(&view, 2, FIRST, cx);

    let after = (
        text_version(&left, cx),
        text_version(&right, cx),
        parse_counts(),
    );
    assert_eq!(before, after);
    view.read_with(cx, |view, _| {
        assert_eq!(view.hunks, old_hunks);
        assert_eq!((view.version, view.hunks_for), (2, Some(2)));
    });
}

#[gpui::test]
fn the_caret_and_the_scroll_stay_on_an_update(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    read(&view, 1, FIRST, cx);
    let (left, right) = sides(&view, cx);
    for side in [&left, &right] {
        cx.update(|window, cx| side.select(3..3, Reveal::No, window, cx));
        cx.update(|_, cx| side.set_scroll(point(px(0.), px(5.)), cx));
    }
    cx.run_until_parked();
    let look = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| [&left, &right].map(|side| (side.selection(cx), side.scroll(cx))))
    };
    let before = look(cx);

    read(&view, 2, SECOND, cx);

    assert_eq!(look(cx), before);
}

/// A file over `BACKGROUND_BYTES` in the two texts, with line 10 set to `changed`.
fn big(changed: &str) -> String {
    let lines = (0..6_000).map(|n| {
        if n == 10 {
            format!("{changed}\n")
        } else {
            format!("line {n} of the big file\n")
        }
    });
    let text: String = lines.collect();
    assert!(2 * text.len() > BACKGROUND_BYTES);
    text
}

fn big_original() -> String {
    big("line 10 of the big file")
}

/// Shows read `version` of the big file, not waiting for its background work.
fn show_big(view: &Entity<DiffView>, version: u64, modified: &str, cx: &mut VisualTestContext) {
    let original = big_original();
    view.update_in(cx, |view, window, cx| {
        view.show(
            "big",
            "big.txt",
            version,
            Some(original.as_str()),
            modified,
            options(),
            window,
            cx,
        )
    });
}

fn options() -> DiffOptions {
    DiffOptions {
        side_by_side: true,
        collapse: false,
        wrap: false,
        ignore_whitespace: false,
    }
}

fn texts(view: &Entity<DiffView>, cx: &mut VisualTestContext) -> [String; 2] {
    let (left, right) = sides(view, cx);
    cx.update(|_, cx| [left.text_at(cx).0, right.text_at(cx).0])
}

#[gpui::test]
fn a_late_background_result_never_replaces_a_newer_read(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    show_big(&view, 1, &big("first"), cx);
    cx.run_until_parked();
    show_big(&view, 2, &big("second"), cx);
    show_big(&view, 3, &big("third"), cx);
    cx.run_until_parked();
    // The work of read 2 ends after read 3 came: it is dropped.
    let late = work(
        (2, options(), "big.txt".into()),
        (Some(big_original()), big("second")),
        Vec::new(),
    );
    view.update_in(cx, |view, _, cx| view.put_worked(late, cx));
    cx.run_until_parked();

    assert_eq!(texts(&view, cx)[1], big("third"));
    view.read_with(cx, |view, _| {
        assert_eq!((view.version, view.hunks_for), (3, Some(3)));
        assert_eq!(
            view.diff.as_ref().map(|diff| diff.new.clone()),
            Some(big("third"))
        );
    });
}

#[gpui::test]
fn the_old_rows_stay_until_a_large_update_is_worked_out(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    show_big(&view, 1, &big("first"), cx);
    cx.run_until_parked();

    show_big(&view, 2, &big("second"), cx);

    assert_eq!(texts(&view, cx)[1], big("first"));
    view.read_with(cx, |view, _| assert_eq!(view.hunks_for, Some(1)));
    cx.run_until_parked();
    assert_eq!(texts(&view, cx)[1], big("second"));
    view.read_with(cx, |view, _| assert_eq!(view.hunks_for, Some(2)));
}

#[gpui::test]
fn the_caret_and_the_scroll_stay_on_a_large_update(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    show_big(&view, 1, &big("first"), cx);
    cx.run_until_parked();
    let (left, right) = sides(&view, cx);
    for side in [&left, &right] {
        cx.update(|window, cx| side.select(3..3, Reveal::No, window, cx));
        cx.update(|_, cx| side.set_scroll(point(px(0.), px(5.)), cx));
    }
    cx.run_until_parked();
    let look = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| [&left, &right].map(|side| (side.selection(cx), side.scroll(cx))))
    };
    let before = look(cx);

    show_big(&view, 2, &big("second"), cx);
    cx.run_until_parked();

    assert_eq!(texts(&view, cx)[1], big("second"));
    assert_eq!(look(cx), before);
}

#[gpui::test]
fn a_large_update_ends_with_the_rows_worked_out_at_once(cx: &mut TestAppContext) {
    let (view, cx) = open(cx);
    show_big(&view, 1, &big("first"), cx);
    cx.run_until_parked();

    show_big(&view, 2, &big("second"), cx);
    cx.run_until_parked();

    let (original, modified) = (big_original(), big("second"));
    let diff = diff_model::diff(Some(original.as_str()), &modified, &[]);
    let hunks = diff.hunk_rows();
    let (old_rows, new_rows) = (diff.old_rows(), diff.new_rows());
    let (left, right) = sides(&view, cx);
    let shown = texts(&view, cx);
    for (index, (side, old)) in [(&left, true), (&right, false)].into_iter().enumerate() {
        let file_side = if old { Side::Old } else { Side::New };
        let rows = diff_model::side_rows(&hunks, file_side, old_rows, new_rows, false);
        let mut expected = diff_rows::side_rows(&diff, &rows, !old);
        assert_eq!(shown[index], expected.take_text());
        let got = cx.update(|_, cx| side.rows(cx, |rows| rows.clone()));
        assert_eq!(got, Some(expected));
    }
    view.read_with(cx, |view, _| assert_eq!(view.hunks, hunks));
}
