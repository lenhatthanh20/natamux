//! T-0448: the middle gutter of side by side has a `>>` on every change, always shown, that
//! reverts it; the hover and caret buttons keep only Comment there. Inline has no gutter.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Bounds, Entity, Modifiers, Pixels, TestAppContext, VisualTestContext};
use ui::prelude::*;

use super::super::{DiffEvent, DiffOptions, DiffView};
use crate::app::test_views;
use crate::git::change_rules::Side;
use crate::git::diff_cases::numbered;
use crate::git::diff_model::Status;

const BUTTONS: &str = "DIFF-HUNK-BUTTONS-NEW";
const REVERT: &str = "DIFF-HUNK-REVERT";

/// Change 0 and 1 change a line, change 2 adds two lines, change 3 deletes two lines.
fn texts() -> (String, String) {
    let original = numbered("a", 3)
        + "old 0\n"
        + &numbered("b", 5)
        + "old 1\n"
        + &numbered("c", 5)
        + &numbered("d", 5)
        + "gone 0\ngone 1\n"
        + &numbered("e", 5);
    let modified = numbered("a", 3)
        + "new 0\n"
        + &numbered("b", 5)
        + "new 1\n"
        + &numbered("c", 5)
        + "added 0\nadded 1\n"
        + &numbered("d", 5)
        + &numbered("e", 5);
    (original, modified)
}

type Events = Rc<RefCell<Vec<DiffEvent>>>;

fn open(
    cx: &mut TestAppContext,
    side_by_side: bool,
) -> (Entity<DiffView>, Events, &mut VisualTestContext) {
    test_views::init(cx);
    let (view, cx) = cx.add_window_view(|_, _| DiffView::new());
    let events: Events = Rc::default();
    let seen = events.clone();
    cx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &DiffEvent, _| {
            seen.borrow_mut().push(*event)
        })
        .detach();
    });
    let (original, modified) = texts();
    let options = DiffOptions {
        side_by_side,
        collapse: false,
        wrap: false,
        ignore_whitespace: false,
    };
    view.update_in(cx, |view, window, cx| {
        view.set_movable(true);
        view.show(
            "file",
            "notes.txt",
            1,
            Some(&original),
            &modified,
            options,
            window,
            cx,
        )
    });
    draw(cx);
    (view, events, cx)
}

/// Two frames: the sides are drawn, then what lies over them.
fn draw(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.run_until_parked();
        cx.update(|window, _| window.refresh());
    }
    cx.run_until_parked();
}

fn gutter_button(hunk: usize, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    let selector: &'static str = Box::leak(format!("DIFF-GUTTER-REVERT-{hunk}").into_boxed_str());
    cx.debug_bounds(selector)
}

fn reverts(events: &Events) -> Vec<usize> {
    events
        .borrow()
        .iter()
        .filter_map(|event| match event {
            DiffEvent::RevertHunk { index, .. } => Some(*index),
            _ => None,
        })
        .collect()
}

/// The window's top of the first row of `hunk`: on the working tree's side, or for a deletion
/// on the last commit's side.
fn first_row_top(view: &Entity<DiffView>, hunk: usize, cx: &mut VisualTestContext) -> Pixels {
    let sides = view.read_with(cx, |view, _| {
        let sides = view.sides.as_ref().expect("the diff is drawn");
        [Some(sides.right.clone()), sides.left.clone()]
    });
    cx.update(|window, cx| {
        for side in sides.into_iter().flatten() {
            let place = side.place(window, cx).expect("the side was drawn");
            let first = side
                .rows(cx, |rows| {
                    rows.lines.iter().position(|line| {
                        line.hunk == Some(hunk) && line.status != Status::Unchanged
                    })
                })
                .flatten();
            if let Some(first) = first {
                let (top, _) = place.line(first).expect("the line is laid out");
                return place.origin.y + top;
            }
        }
        panic!("change {hunk} has no rows");
    })
}

/// G1, G5: every change has its `>>` on its first row, also an addition and a deletion, with no
/// pointer over the diff and no caret in a change. The gutter is 24 px between the sides.
#[gpui::test]
fn every_change_has_its_arrow_in_the_middle_gutter(cx: &mut TestAppContext) {
    let (view, _, cx) = open(cx, true);
    assert_eq!(view.read_with(cx, |view, _| view.hunks.len()), 4);
    for hunk in 0..4 {
        let button = gutter_button(hunk, cx).expect("a gutter arrow");
        let top = first_row_top(&view, hunk, cx);
        assert!((button.origin.y - top).abs() < px(1.), "change {hunk}");
    }
    assert!(gutter_button(4, cx).is_none());
    assert!(cx.debug_bounds(BUTTONS).is_none(), "no hover, no caret");
    let (left, right) = view.read_with(cx, |view, _| {
        let sides = view.sides.as_ref().expect("the diff is drawn");
        (
            sides.left.clone().expect("side by side"),
            sides.right.clone(),
        )
    });
    let gap = cx.update(|window, cx| {
        let left = left.place(window, cx).expect("drawn");
        let right = right.place(window, cx).expect("drawn");
        right.origin.x - (left.origin.x + left.size.width)
    });
    assert!((gap - px(24.)).abs() < px(1.), "{gap:?}");
}

/// G2, G3: a click asks for the revert of that change only, and none while a write runs.
#[gpui::test]
fn a_gutter_arrow_reverts_its_change_unless_a_write_runs(cx: &mut TestAppContext) {
    let (view, events, cx) = open(cx, true);
    let button = gutter_button(1, cx).expect("a gutter arrow");
    cx.simulate_click(button.center(), Modifiers::none());
    draw(cx);
    assert_eq!(reverts(&events), vec![1]);

    view.update(cx, |view, cx| view.set_moving(true, cx));
    draw(cx);
    let button = gutter_button(2, cx).expect("the arrow still shows");
    cx.simulate_click(button.center(), Modifiers::none());
    draw(cx);
    assert_eq!(reverts(&events), vec![1], "off while a write runs");

    view.update(cx, |view, cx| view.set_moving(false, cx));
    draw(cx);
    cx.simulate_click(button.center(), Modifiers::none());
    draw(cx);
    assert_eq!(reverts(&events), vec![1, 2]);
}

/// G6: the pointer on a `>>` shows its change as hovered: Comment shows on the working tree's
/// side. Off the arrow, it clears.
#[gpui::test]
fn the_pointer_on_a_gutter_arrow_hovers_its_change(cx: &mut TestAppContext) {
    let (view, _, cx) = open(cx, true);
    let button = gutter_button(0, cx).expect("a gutter arrow");
    let none = Modifiers::default();
    cx.simulate_mouse_move(button.center(), None, none);
    draw(cx);
    assert_eq!(view.read_with(cx, |view, _| view.gutter_hovered), Some(0));
    assert!(cx.debug_bounds(BUTTONS).is_some(), "Comment shows");

    let left_text = gpui::point(button.origin.x - px(200.), button.center().y);
    cx.simulate_mouse_move(left_text, None, none);
    draw(cx);
    assert_eq!(view.read_with(cx, |view, _| view.gutter_hovered), None);
}

/// G7: side by side, the caret's change has only Comment, on the working tree's side; inline it
/// also has the revert icon, and there is no gutter.
#[gpui::test]
fn side_by_side_buttons_have_only_comment(cx: &mut TestAppContext) {
    let (view, _, cx) = open(cx, true);
    view.update_in(cx, |view, window, cx| {
        view.go_to_line(Side::New, 4, window, cx)
    });
    draw(cx);
    let buttons = cx
        .debug_bounds(BUTTONS)
        .expect("the caret's change shows Comment");
    assert!(cx.debug_bounds(REVERT).is_none());
    let right = view.read_with(cx, |view, _| {
        view.sides
            .as_ref()
            .expect("the diff is drawn")
            .right
            .clone()
    });
    let right_x = cx.update(|window, cx| right.place(window, cx).expect("drawn").origin.x);
    assert!(buttons.origin.x > right_x, "on the working tree's side");
}

#[gpui::test]
fn inline_buttons_keep_the_revert_icon_and_no_gutter(cx: &mut TestAppContext) {
    let (view, _, cx) = open(cx, false);
    view.update_in(cx, |view, window, cx| {
        view.go_to_line(Side::New, 4, window, cx)
    });
    draw(cx);
    assert!(cx.debug_bounds(BUTTONS).is_some());
    assert!(cx.debug_bounds(REVERT).is_some());
    assert!(gutter_button(0, cx).is_none());
}
