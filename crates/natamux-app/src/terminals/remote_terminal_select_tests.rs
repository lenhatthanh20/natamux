//! B-T3: the primary selection is written once a press ends, not on every move of a drag.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext};

use super::RemoteTerminal;
use super::behaviour_tests::{
    PANE, cell, feed, mouse_down, mouse_move, mouse_up, open, selection, settle, zed,
};

fn writes(terminal: &Entity<RemoteTerminal>, cx: &mut VisualTestContext) -> usize {
    let screen = zed(terminal, cx);
    screen.read_with(cx, |screen, _| screen.primary_writes)
}

#[gpui::test]
fn a_drag_writes_the_primary_selection_once_at_the_release(cx: &mut TestAppContext) {
    let (_, terminal, cx) = open(cx, PANE, false);
    feed(&terminal, "hello world, a line to select", cx);
    let none = Modifiers::default();
    let from = cell(&terminal, (0, 0), cx);
    let before = writes(&terminal, cx);
    mouse_move(from, None, none, cx);
    mouse_down(from, MouseButton::Left, none, 1, cx);
    let mut to = from;
    for column in 1..20 {
        to = cell(&terminal, (0, column), cx);
        mouse_move(to, Some(MouseButton::Left), none, cx);
        settle(cx);
    }
    assert_eq!(writes(&terminal, cx), before, "a move of the drag wrote");
    mouse_up(to, MouseButton::Left, none, 1, cx);
    settle(cx);
    assert_eq!(writes(&terminal, cx), before + 1);
    assert_ne!(selection(&terminal, cx), serde_json::Value::Null);
}

#[gpui::test]
fn a_click_writes_nothing_and_a_double_click_writes_once(cx: &mut TestAppContext) {
    let (_, terminal, cx) = open(cx, PANE, false);
    feed(&terminal, "hello world", cx);
    let none = Modifiers::default();
    let at = cell(&terminal, (0, 2), cx);
    let before = writes(&terminal, cx);
    mouse_move(at, None, none, cx);
    mouse_down(at, MouseButton::Left, none, 1, cx);
    mouse_up(at, MouseButton::Left, none, 1, cx);
    settle(cx);
    assert_eq!(writes(&terminal, cx), before, "a click wrote");
    mouse_down(at, MouseButton::Left, none, 2, cx);
    settle(cx);
    assert_eq!(writes(&terminal, cx), before, "the press wrote");
    mouse_up(at, MouseButton::Left, none, 2, cx);
    settle(cx);
    assert_eq!(writes(&terminal, cx), before + 1);
}
