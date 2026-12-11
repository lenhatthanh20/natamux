//! B-T1: a frame lays out and shapes only the rows that changed. `cells` itself checks every
//! frame of these tests against a full layout of all the cells.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, Entity, TestAppContext, Window, point, px};
use theme::{ActiveTheme, Theme};

use super::cell_rows::rows_laid;
use super::{CellFrame, FrameMemo, cells};
use crate::terminals::term::element::metrics;
use crate::terminals::term::model::TermModel;
use crate::terminals::term::model::tests::{bounds, screen};

/// 120 x 40, as a full pane.
const GRID: (usize, usize) = (120, 40);

fn write(model: &Entity<TermModel>, text: &str, cx: &mut App) {
    model.update(cx, |model, cx| model.write_output(text.as_bytes(), cx));
}

/// Syncs and makes the cells as a frame would, in `theme`.
fn draw_in(
    model: &Entity<TermModel>,
    memo: &mut Option<FrameMemo>,
    theme: &Arc<Theme>,
    window: &mut Window,
    cx: &mut App,
) -> Rc<CellFrame> {
    model.update(cx, |model, cx| model.sync(cx));
    let metrics = metrics(window, cx);
    let content = model.read(cx).last_content();
    let (origin, text_system) = (point(px(10.), px(20.)), window.text_system());
    cells(memo, content, theme, &metrics, origin, text_system)
}

fn draw(
    model: &Entity<TermModel>,
    memo: &mut Option<FrameMemo>,
    window: &mut Window,
    cx: &mut App,
) -> Rc<CellFrame> {
    let theme = cx.theme().clone();
    draw_in(model, memo, &theme, window, cx)
}

/// The rows a change lays out.
fn laid_by(change: impl FnOnce()) -> usize {
    let before = rows_laid();
    change();
    rows_laid() - before
}

fn numbered(count: usize) -> String {
    (1..=count).map(|n| format!("line {n}\n")).collect()
}

#[gpui::test]
fn one_changed_cell_lays_out_only_its_row(cx: &mut TestAppContext) {
    let model = screen(cx, GRID).model;
    cx.add_empty_window().update(|window, cx| {
        let mut memo = None;
        write(&model, &crate::app::shots_terminal::look(), cx);
        let first = laid_by(|| {
            draw(&model, &mut memo, window, cx);
        });
        assert_eq!(first, GRID.1, "not every row was laid out");
        write(&model, "\x1b[5;10H\x1b[31mX", cx);
        let laid = laid_by(|| {
            draw(&model, &mut memo, window, cx);
        });
        assert_eq!(laid, 1);
        // The same cells again: the whole frame is kept.
        let again = laid_by(|| {
            draw(&model, &mut memo, window, cx);
        });
        assert_eq!(again, 0);
    });
}

#[gpui::test]
fn random_writes_give_the_frame_of_a_full_layout(cx: &mut TestAppContext) {
    let model = screen(cx, (60, 12)).model;
    cx.add_empty_window().update(|window, cx| {
        let mut memo = None;
        write(&model, &crate::app::shots_terminal::look(), cx);
        draw(&model, &mut memo, window, cx);
        let mut seed: u64 = 0x004e_6174_616d_7578;
        let mut next = |below: u64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % below
        };
        const PIECES: [&str; 12] = [
            "\x1b[1mbold\x1b[0m",
            "\x1b[42m  \x1b[0m",
            "\x1b[7minv\x1b[0m",
            "日本",
            "e\u{301}",
            "\u{2764}\u{fe0f}",
            "\u{2588}\u{2584}\u{2597}",
            "\x1b[4;31mred\x1b[0m",
            "\x1b]8;;https://x.y/\x1b\\link\x1b]8;;\x1b\\",
            "\x1b[K",
            "\n",
            "\x1b[38;2;10;200;30mrgb\x1b[0m",
        ];
        for _ in 0..200 {
            let (row, column) = (next(12) + 1, next(60) + 1);
            let piece = PIECES[next(PIECES.len() as u64) as usize];
            write(&model, &format!("\x1b[{row};{column}H{piece}"), cx);
            draw(&model, &mut memo, window, cx);
        }
    });
}

#[gpui::test]
fn a_scroll_and_new_output_move_the_kept_rows(cx: &mut TestAppContext) {
    let model = screen(cx, GRID).model;
    cx.add_empty_window().update(|window, cx| {
        let mut memo = None;
        write(&model, &numbered(100), cx);
        draw(&model, &mut memo, window, cx);
        let laid = laid_by(|| {
            write(&model, "more\n", cx);
            draw(&model, &mut memo, window, cx);
        });
        assert_eq!(laid, 1, "a line of output laid out other rows");
        let laid = laid_by(|| {
            model.update(cx, |model, _| model.scroll_up_by(3));
            draw(&model, &mut memo, window, cx);
        });
        assert_eq!(laid, 3, "a scroll of 3 lines laid out other rows");
        let laid = laid_by(|| {
            model.update(cx, |model, _| model.scroll_down_by(3));
            draw(&model, &mut memo, window, cx);
        });
        assert_eq!(laid, 3);
    });
}

#[gpui::test]
fn a_resize_and_a_theme_change_lay_out_every_row(cx: &mut TestAppContext) {
    let model = screen(cx, GRID).model;
    cx.add_empty_window().update(|window, cx| {
        let mut memo = None;
        write(&model, &crate::app::shots_terminal::look(), cx);
        draw(&model, &mut memo, window, cx);
        let laid = laid_by(|| {
            model.update(cx, |model, _| model.set_size(bounds(100, 40)));
            draw(&model, &mut memo, window, cx);
        });
        assert_eq!(laid, 40, "a resize kept rows of the old width");
        let other = Arc::new(Theme::clone(cx.theme()));
        let laid = laid_by(|| {
            draw_in(&model, &mut memo, &other, window, cx);
        });
        assert_eq!(laid, 40, "another theme kept rows of the old one");
    });
}
