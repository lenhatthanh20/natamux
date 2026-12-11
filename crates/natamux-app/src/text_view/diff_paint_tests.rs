//! B-D4: the paint of a diff side looks only at the lines, words and gaps in view, and the
//! scrollbar marks and the widest number are kept per diff. The walks over everything that came
//! before stay here, and both must paint the same on generated diffs, at every scroll.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use gpui::{
    AppContext as _, Context, Entity, IntoElement, ParentElement, Render, Styled, TestAppContext,
    VisualTestContext, Window, div, point, px,
};
use theme::ActiveTheme;

use super::*;
use crate::app::test_views;
use crate::git::change_rules::Side;
use crate::git::diff_model::{FileDiff, Status, inline_rows, old_tests, side_rows};
use crate::git::diff_rows::{self, BlockKind, Extra, SideRows};
use crate::text_view::code_marks::{diff_marks, merge_marker};
use crate::text_view::diff_side::{DiffSide, widest_number};

/// `Frame::hunks` before B-D4: every line of the side.
fn old_hunks(frame: &Frame, rows: &SideRows, paint: &mut DiffPaint) {
    let (laid, lines) = (frame.laid, &rows.lines);
    let in_view = frame.rows_in_view();
    let changed =
        |at: usize, hunk: usize| lines.get(at).is_some_and(|line| line.hunk == Some(hunk));
    let mut index = 0;
    while index < lines.len() {
        let Some(hunk) = lines[index].hunk.filter(|&hunk| changed(index, hunk)) else {
            index += 1;
            continue;
        };
        let first = index;
        while changed(index, hunk) {
            index += 1;
        }
        let last = index - 1;
        let (Some(top_line), Some(bottom_line)) = (laid.lines.get(first), laid.lines.get(last))
        else {
            continue;
        };
        let top_row = top_line.first_row.max(in_view.start);
        let end_row = (bottom_line.first_row + bottom_line.row_starts.len()).min(in_view.end);
        if top_row >= end_row {
            continue;
        }
        let (top, bottom) = (frame.row_top(top_row), frame.row_top(end_row));
        let in_rows = |line: &&super::super::element::Line| {
            line.first_row < end_row && line.first_row + line.row_starts.len() > top_row
        };
        let lo = laid
            .line_index_of_row(top_row.saturating_sub(1))
            .clamp(first, last);
        let hi = laid.line_index_of_row(end_row).clamp(first, last);
        let laid_lines = laid.lines.get(lo..=hi).unwrap_or_default();
        let top_index = laid_lines
            .iter()
            .position(|l| in_rows(&l))
            .map_or(first, |at| lo + at);
        let bottom_index = laid_lines
            .iter()
            .rposition(|l| in_rows(&l))
            .map_or(first, |at| lo + at);
        let left = frame.bounds.left();
        let strip = (
            Bounds::from_corners(point(left, top), point(left + frame.strip, bottom)),
            frame.strip_colour(rows.kinds.get(hunk)),
        );
        if rows.closed.contains(&hunk) {
            paint.strips.push(strip);
            continue;
        }
        let side_lines = lines.get(lo..=hi).unwrap_or_default();
        for (line, side_line) in laid_lines.iter().zip(side_lines) {
            let height = laid.line_height * line.row_starts.len() as f32;
            let rect = frame.across(frame.row_top(line.first_row), height);
            paint
                .backs
                .push((rect, frame.box_colours(side_line.status).0));
        }
        let one = px(1.);
        let (top_colour, bottom_colour) = (
            frame.box_colours(lines[top_index].status).1,
            frame.box_colours(lines[bottom_index].status).1,
        );
        paint.backs.push((frame.across(top, one), top_colour));
        paint
            .backs
            .push((frame.across(bottom - one, one), bottom_colour));
        paint.strips.push(strip);
    }
}

/// `Frame::gaps` before B-D4: every gap.
fn old_gaps(frame: &Frame, rows: &SideRows, paint: &mut DiffPaint) {
    for row in gap_rows(frame.laid, rows) {
        let top = frame.row_top(row);
        let y = top + (frame.laid.line_height / 2.).floor();
        if frame.shown(y, y + px(1.)) {
            paint.backs.push((
                Bounds::from_corners(
                    point(frame.bounds.left(), y),
                    point(frame.bounds.right(), y + px(1.)),
                ),
                frame.colors.border_variant,
            ));
        }
    }
}

/// `Frame::words` before B-D4: every word.
fn old_words(frame: &Frame, rows: &SideRows, paint: &mut DiffPaint) {
    let in_view = frame.rows_in_view();
    for (range, status) in &rows.words {
        let (first, last) = (
            frame.laid.row_of(range.start, false),
            frame.laid.row_of(range.end, true),
        );
        if last < in_view.start || first >= in_view.end {
            continue;
        }
        let color = match status {
            Status::Deleted => frame.colors.version_control_word_deleted,
            _ => frame.colors.version_control_word_added,
        };
        for rect in frame.laid.selection_rects(range.clone()) {
            let rect = Bounds::new(rect.origin + frame.origin, rect.size);
            if frame.shown(rect.top(), rect.bottom()) {
                paint.words.push((rect, color));
            }
        }
    }
}

struct Host {
    side: DiffSide,
}

impl Render for Host {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().w(px(400.)).h(px(200.)).child(self.side.text_box())
    }
}

fn open(cx: &mut TestAppContext) -> (DiffSide, &mut VisualTestContext) {
    let (host, _, cx) = test_views::init_app(cx, |_, window, cx| {
        let side = DiffSide::new(true, window, cx);
        cx.new(|_| Host { side })
    });
    cx.run_until_parked();
    let side = host.read_with(cx, |host, _| host.side.clone());
    (side, cx)
}

/// The rows of each kind of side of `diff`: collapsed or not, side by side or inline, a hunk
/// closed, and comment rows inside hunks.
fn sides_of(diff: &FileDiff) -> Vec<(SideRows, bool)> {
    let hunks = diff.hunk_rows();
    let (old_rows, new_rows) = (diff.old_rows(), diff.new_rows());
    let made = [
        (
            side_rows(&hunks, Side::Old, old_rows, new_rows, true),
            false,
        ),
        (
            side_rows(&hunks, Side::New, old_rows, new_rows, false),
            true,
        ),
        (side_rows(&hunks, Side::New, old_rows, new_rows, true), true),
        (inline_rows(&hunks, new_rows, false), true),
    ];
    let mut sides: Vec<(SideRows, bool)> = made
        .into_iter()
        .map(|(rows, new_side)| (diff_rows::side_rows(diff, &rows, new_side), new_side))
        .collect();
    let mut closed = diff_rows::side_rows(diff, &inline_rows(&hunks, new_rows, true), true);
    closed.close(&[1, 4, 9]);
    sides.push((closed, true));
    let mut commented = diff_rows::side_rows(diff, &inline_rows(&hunks, new_rows, false), true);
    // Comments above lines inside and outside the hunks.
    let extra: Vec<Extra> = (0..commented.lines.len())
        .step_by(13)
        .map(|line| Extra {
            line,
            rows: 1 + line % 4,
            kind: BlockKind::Comment,
            early: line % 2 == 0,
        })
        .collect();
    commented.add_blocks(&extra);
    sides.push((commented, true));
    sides
}

fn check_side(input: &Entity<TextInput>, name: &str, cx: &mut VisualTestContext) -> usize {
    input.update_in(cx, |input, window, cx| {
        let bounds = input.last_bounds.expect("the side was drawn");
        let laid = input.layout(window, cx);
        let decor = input.code.as_ref().unwrap().diff.as_ref().unwrap();
        let rows = &decor.rows;
        assert_eq!(decor.marks, diff_marks(rows), "{name}");
        assert_eq!(decor.widest_number(), widest_number(rows), "{name}");
        let height = laid.line_height * laid.rows as f32;
        let mut shown = 0;
        let mut scroll = px(-30.);
        while scroll < height + px(30.) {
            let origin = bounds.origin + point(laid.inset, -scroll);
            let frame = Frame {
                laid: &laid,
                bounds,
                origin,
                strip: (laid.line_height * STRIP).floor(),
                colors: cx.theme().colors(),
            };
            let (mut new, mut old) = (DiffPaint::default(), DiffPaint::default());
            frame.hunks(rows, &mut new);
            frame.gaps(rows, &mut new);
            frame.words(rows, decor.words_sorted, &mut new);
            old_hunks(&frame, rows, &mut old);
            old_gaps(&frame, rows, &mut old);
            old_words(&frame, rows, &mut old);
            assert_eq!(new.backs, old.backs, "{name} at {scroll:?}");
            assert_eq!(new.strips, old.strips, "{name} at {scroll:?}");
            assert_eq!(new.words, old.words, "{name} at {scroll:?}");
            shown += new.backs.len() + new.words.len();
            scroll += px(23.);
        }
        shown
    })
}

#[gpui::test]
fn the_paint_in_view_equals_the_old_walk_on_generated_diffs(cx: &mut TestAppContext) {
    let (side, cx) = open(cx);
    let mut shown = 0;
    for (n, diff) in old_tests::generated_diffs().iter().enumerate().step_by(3) {
        for (k, (rows, new_side)) in sides_of(diff).into_iter().enumerate() {
            cx.update(|_, cx| side.show_rows("random.rs", diff, rows, new_side, None, cx));
            cx.update(|window, _| window.refresh());
            cx.run_until_parked();
            shown += check_side(side.input(), &format!("diff {n}, side {k}"), cx);
        }
    }
    assert!(shown > 1000, "{shown}");
}

#[test]
fn a_marker_that_starts_inside_the_last_one_of_its_colour_grows_it() {
    // Any three different colours do: the check forbids colour literals outside the theme.
    let red = gpui::black();
    let blue = gpui::white();
    let faint = gpui::white().opacity(0.5);
    let at =
        |top: f32, height: f32| Bounds::new(point(px(0.), px(top)), gpui::size(px(3.), px(height)));
    let mut markers = Vec::new();
    for (bounds, color) in [
        (at(0., 2.), red),
        (at(1., 2.), red),
        (at(3., 2.), red),
        (at(5.5, 2.), red),
        (at(6., 2.), blue),
        (at(6.5, 2.), red),
        (at(10., 2.), faint),
        (at(11., 2.), faint),
        (at(1., 2.), red),
    ] {
        merge_marker(&mut markers, bounds, color);
    }
    assert_eq!(
        markers,
        vec![
            (at(0., 5.), red),
            (at(5.5, 2.), red),
            (at(6., 2.), blue),
            (at(6.5, 2.), red),
            (at(10., 2.), faint),
            (at(11., 2.), faint),
            (at(1., 2.), red),
        ]
    );
}
