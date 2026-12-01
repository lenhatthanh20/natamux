//! The colours of a side after its parse was edited equal those of a fresh parse (C7).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::time::Duration;

use gpui::{Hsla, TestAppContext, VisualTestContext};
use ui::prelude::*;

use super::super::DiffSide;
use crate::app::test_views;
use crate::git::diff_model::{diff, inline_rows};

struct Host {
    edited: DiffSide,
    fresh: DiffSide,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .child(div().w(px(400.)).h(px(200.)).child(self.edited.text_box()))
            .child(div().w(px(400.)).h(px(200.)).child(self.fresh.text_box()))
    }
}

fn open(cx: &mut TestAppContext) -> (DiffSide, DiffSide, &mut VisualTestContext) {
    let (host, _, cx) = test_views::init_app(cx, |_, window, cx| {
        let edited = DiffSide::new(true, window, cx);
        let fresh = DiffSide::new(true, window, cx);
        cx.new(|_| Host { edited, fresh })
    });
    let (edited, fresh) = host.read_with(cx, |host, _| (host.edited.clone(), host.fresh.clone()));
    (edited, fresh, cx)
}

/// Shows the working tree's side of `old` to `new`, parsed.
fn show(side: &DiffSide, old: &str, new: &str, cx: &mut VisualTestContext) {
    let diff = diff(Some(old), new, &[]);
    let rows = inline_rows(&diff.hunk_rows(), diff.new_rows(), false);
    cx.update(|_, cx| side.show("x.rs", &diff, &rows, true, cx));
    cx.executor().advance_clock(Duration::from_millis(50));
    cx.run_until_parked();
    assert!(cx.update(|_, cx| side.parsed(cx)));
}

fn colours(side: &DiffSide, cx: &mut VisualTestContext) -> Vec<Hsla> {
    side.input().update_in(cx, |input, _, cx| {
        let style = input.text_style(cx);
        let len = input.model.text().len();
        let query = (input.query_lines(), input.sticky_heads());
        let runs = input.runs(&style, len, false, &[], (query.0, &query.1), cx);
        runs.iter()
            .flat_map(|run| std::iter::repeat_n(run.color, run.len))
            .collect()
    })
}

#[gpui::test]
fn an_edited_parse_gives_the_colours_of_a_fresh_one(cx: &mut TestAppContext) {
    let old = "fn a() {}\nfn b() {}\n";
    let first = "fn a() {}\nstruct B;\n";
    let second = "fn a() {}\nfn bb() -> u8 { 1 }\n";
    let (edited, fresh, cx) = open(cx);
    show(&edited, old, first, cx);
    let before = super::counts();
    show(&edited, old, second, cx);
    assert_eq!(super::counts().1 - before.1, 1, "the old tree was edited");
    show(&fresh, old, second, cx);
    assert_eq!(colours(&edited, cx), colours(&fresh, cx));
}
