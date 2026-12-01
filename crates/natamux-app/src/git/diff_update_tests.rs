//! A newer read of the shown file (C7): a side whose text did not change does no work, the same
//! texts do nothing, a changed side edits its old parse, and the caret and the scroll stay.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Entity, TestAppContext, VisualTestContext, point};
use ui::prelude::*;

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
