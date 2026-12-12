#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;

fn at(path: &str, row: u32) -> Place {
    Place {
        path: path.into(),
        row,
        column: 0,
    }
}

#[test]
fn go_back_returns_to_the_place_the_jump_left_and_go_forward_to_the_target() {
    let mut stacks = NavStacks::default();
    stacks.jumped(at("src/b.rs", 3));
    // At the target `src/a.rs:10`: Go Back.
    assert_eq!(stacks.pop_back(), Some(at("src/b.rs", 3)));
    stacks.keep_forward(at("src/a.rs", 10));
    // Back at `src/b.rs:3`: Go Forward.
    assert_eq!(stacks.pop_forward(), Some(at("src/a.rs", 10)));
    stacks.keep_back(at("src/b.rs", 3));
    assert!(stacks.can_back());
    assert_eq!(stacks.pop_back(), Some(at("src/b.rs", 3)));
}

#[test]
fn a_new_jump_clears_go_forward() {
    let mut stacks = NavStacks::default();
    stacks.jumped(at("a", 1));
    stacks.pop_back();
    stacks.keep_forward(at("b", 2));
    stacks.jumped(at("c", 3));
    assert_eq!(stacks.pop_forward(), None);
}

#[test]
fn keeps_at_most_fifty_places_and_drops_the_oldest() {
    let mut stacks = NavStacks::default();
    for row in 0..60 {
        stacks.jumped(at("a", row));
    }
    assert_eq!(stacks.pop_back(), Some(at("a", 59)));
    let mut count = 1;
    while stacks.pop_back().is_some() {
        count += 1;
    }
    assert_eq!(count, 50);
}

#[test]
fn the_same_place_twice_in_a_row_is_kept_once() {
    let mut stacks = NavStacks::default();
    stacks.jumped(at("a", 1));
    stacks.jumped(at("a", 1));
    stacks.pop_back();
    assert!(!stacks.can_back());
}

#[gpui::test]
fn a_hint_leaves_a_jump_request_the_newest_and_a_newer_hint_drops_an_older_one(
    cx: &mut gpui::TestAppContext,
) {
    cx.update(|cx| {
        let jump = NavHistory::next_request(cx);
        let first = NavHistory::next_hint(cx);
        assert!(NavHistory::is_newest(cx, jump));
        let second = NavHistory::next_hint(cx);
        assert!(!NavHistory::is_newest_hint(cx, first));
        assert!(NavHistory::is_newest_hint(cx, second));
        assert!(NavHistory::is_newest(cx, jump));
    });
}
