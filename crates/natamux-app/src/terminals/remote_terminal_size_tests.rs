//! A terminal that comes back on screen tells its shell no size from before it was hidden
//! (T-0403): that one and then the real one are two resizes, and Claude Code draws its whole
//! screen again at each new width.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Entity, Pixels, TestAppContext, VisualTestContext, size};
use ui::prelude::*;

use super::super::behaviour_tests::{Host, PANE, open, settle};
use super::super::{RemoteTerminal, sent};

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
