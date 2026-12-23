//! The toolbar over the diff in a narrow and in a wide main.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Bounds, TestAppContext, VisualTestContext, size};
use ui::prelude::*;

use super::super::boxes::workspace_tests::{open, settle};

/// Where the group at the right and its Terminals button are, in a main of this width.
fn bounds_at(width: f32, cx: &mut VisualTestContext) -> (Bounds<Pixels>, Bounds<Pixels>) {
    cx.simulate_resize(size(px(width), px(700.)));
    settle(cx);
    let group = cx.debug_bounds("DIFF-TOOLBAR-RIGHT");
    let terminals = cx.debug_bounds("DIFF-TERMINALS");
    (
        group.expect("the toolbar shows"),
        terminals.expect("the Terminals button shows"),
    )
}

/// Regression: the group could not wrap, so a narrow main (a 1040 px window with the sidebar and
/// Details) cut it at the right and the Terminals button was out of view.
#[gpui::test]
fn every_button_of_the_toolbar_is_in_a_narrow_main(cx: &mut TestAppContext) {
    let (_changes, cx) = open(cx);
    let (group, terminals) = bounds_at(400., cx);
    assert!(group.left() >= px(0.), "{group:?}");
    assert!(terminals.right() <= px(400.), "{terminals:?}");

    let (group, terminals) = bounds_at(1400., cx);
    let one_row = terminals.size.height * 1.5;
    assert!(group.size.height < one_row, "{group:?} {terminals:?}");
}
