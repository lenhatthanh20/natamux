//! The files of the worktree as links on a real screen; the other links are in `model_tests.rs`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;

use alacritty_terminal::index::{Column, Line, Point};
use gpui::TestAppContext;

use crate::terminals::term::links::FilePlace;
use crate::terminals::term::model::HoveredWord;
use crate::terminals::term::model::tests::{Screen, feed, screen};

fn at(line: i32, column: usize) -> Point {
    Point::new(Line(line), Column(column))
}

fn link(screen: &Screen, point: Point, cx: &mut TestAppContext) -> Option<HoveredWord> {
    screen.model.read_with(cx, |model, _| model.link_at(point))
}

fn may_be_file(screen: &Screen, point: Point, cx: &mut TestAppContext) -> bool {
    screen
        .model
        .read_with(cx, |model, _| model.may_be_file(point))
}

/// The model checks paths against these files.
fn set_files(screen: &Screen, files: &[&str], cx: &mut TestAppContext) {
    let files = Arc::new(files.iter().map(|file| (*file).to_owned()).collect());
    screen
        .model
        .update(cx, |model, cx| model.set_files(files, cx));
}

#[gpui::test]
fn a_path_is_a_link_only_when_the_worktree_has_the_file(cx: &mut TestAppContext) {
    let mut screen = screen(cx, (60, 10));
    let lines = [
        "\u{4f60} src/a.rs:12:5: error",
        "src/gone.rs:3",
        "../src/a.rs:3 /etc/hosts",
        "https://x.y/src/a.rs:3",
        "a.rs src",
    ];
    feed(&mut screen, &lines.join("\r\n"), cx);
    // Before the list came, a path is plain text that asks for the list.
    assert_eq!(link(&screen, at(0, 5), cx), None);
    assert!(may_be_file(&screen, at(0, 5), cx));

    set_files(&screen, &["Cargo.toml", "a.rs", "src/a.rs"], cx);
    // The wide character before it takes two cells.
    let found = link(&screen, at(0, 5), cx).unwrap();
    assert_eq!(found.word, "src/a.rs:12:5");
    assert_eq!(found.range, at(0, 3)..=at(0, 15));
    let file = FilePlace {
        path: "src/a.rs".to_owned(),
        line: Some((12, Some(5))),
    };
    assert_eq!(found.file, Some(file));
    // Not in the list, out of the worktree, a bare name, and a folder.
    for point in [at(1, 5), at(2, 5), at(2, 18), at(4, 1), at(4, 6)] {
        assert_eq!(link(&screen, point, cx), None, "{point:?}");
    }
    // A web link stays one, and asks for no list.
    let web = link(&screen, at(3, 14), cx).unwrap();
    assert_eq!(web.word, "https://x.y/src/a.rs:3");
    assert_eq!(web.file, None);
    assert!(!may_be_file(&screen, at(3, 14), cx));
}

/// The cut `src/a.rs:1` must not pass for the whole position.
#[gpui::test]
fn a_path_that_wraps_is_no_link(cx: &mut TestAppContext) {
    let mut screen = screen(cx, (20, 10));
    set_files(&screen, &["src/a.rs"], cx);
    feed(&mut screen, "error at: src/a.rs:123 src/a.rs:4", cx);
    for point in [at(0, 12), at(1, 0)] {
        assert_eq!(link(&screen, point, cx), None, "{point:?}");
    }
    // One that fits on the second row of the line is a link.
    let found = link(&screen, at(1, 4), cx).unwrap();
    assert_eq!(found.word, "src/a.rs:4");
    assert_eq!(found.range, at(1, 3)..=at(1, 12));
}
