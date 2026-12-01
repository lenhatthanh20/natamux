#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::cell::Cell;

use gpui::TestAppContext;

use super::*;

#[gpui::test]
fn a_frame_with_the_same_text_does_not_take_the_text(cx: &mut TestAppContext) {
    let view = cx.update(RenderedMarkdown::new);
    let taken = Cell::new(0);
    let text = |_: &App| {
        taken.set(taken.get() + 1);
        "# one".to_string()
    };
    assert!(cx.update(|cx| view.sync(text, cx)), "the first text comes");
    assert!(!cx.update(|cx| view.sync(text, cx)));
    assert!(!cx.update(|cx| view.sync(text, cx)));
    assert_eq!(taken.get(), 1, "two more frames took no copy");
}

#[gpui::test]
fn a_marked_view_takes_the_new_text(cx: &mut TestAppContext) {
    let view = cx.update(RenderedMarkdown::new);
    cx.update(|cx| view.sync(|_| "# one".to_string(), cx));
    view.mark();
    let taken = cx.update(|cx| view.sync(|_| "# two".to_string(), cx));
    assert!(taken, "a changed text shows");
    assert!(!view.stale.get());
}
