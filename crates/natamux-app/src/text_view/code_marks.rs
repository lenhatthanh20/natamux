//! Change marks of a code view (T-0402):
//! - the editor tab marks the lines that differ from the last commit in the gutter's git strip
//!   (a bar for added and changed lines, a triangle where lines went away) and on the scrollbar;
//! - a diff side marks its changes on the scrollbar.
//!
//! The owner works the editor tab's marks out (`git/gutter_marks.rs`); a diff side's come from
//! its rows. On the scrollbar they take the left third, as in Zed's editor.

use std::ops::Range;

use gpui::{App, Bounds, Hsla, PathBuilder, Pixels, Point, Window, fill, point, px, size};
use theme::ActiveTheme;

use super::code_bar::{BAR_WIDTH, BarBounds};
use super::code_view::CodeView;
use super::diff_paint::STRIP;
use super::element::Layout;
use super::text_input::TextInput;
use crate::git::diff_rows::{Kind, SideRows};

/// A marker on the scrollbar is at least this high.
const MIN_MARKER: Pixels = px(2.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    Added,
    Modified,
    Deleted,
}

/// The lines `lines` (0-based, the end not included) are changed. An empty range: lines went
/// away before the line at its start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineMark {
    pub lines: Range<usize>,
    pub kind: MarkKind,
}

/// A mark of the gutter's strip as painted: its top and its height; no height where lines went
/// away at `top`.
pub(super) struct StripMark {
    top: Pixels,
    height: Option<Pixels>,
    kind: MarkKind,
}

fn color_of(kind: MarkKind, cx: &App) -> Hsla {
    let colors = cx.theme().colors();
    match kind {
        MarkKind::Added => colors.version_control_added,
        MarkKind::Modified => colors.version_control_modified,
        MarkKind::Deleted => colors.version_control_deleted,
    }
}

/// The marks of a diff side: one for each run of lines of a hunk, and one for each closed inline
/// hunk with no lines on this side, in the colour of the hunk's kind.
pub(super) fn diff_marks(rows: &SideRows) -> Vec<LineMark> {
    let kind_of = |hunk: usize| match rows.kinds.get(hunk) {
        Some(Kind::Added) => MarkKind::Added,
        Some(Kind::Deleted) => MarkKind::Deleted,
        _ => MarkKind::Modified,
    };
    let mut marks: Vec<LineMark> = Vec::new();
    for (index, line) in rows.lines.iter().enumerate() {
        let Some(hunk) = line.hunk else {
            continue;
        };
        let kind = kind_of(hunk);
        match marks.last_mut() {
            Some(last) if last.lines.end == index && last.kind == kind => {
                last.lines.end = index + 1;
            }
            _ => marks.push(LineMark {
                lines: index..index + 1,
                kind,
            }),
        }
    }
    marks.extend(rows.markers.iter().map(|&(line, hunk)| LineMark {
        lines: line..line,
        kind: kind_of(hunk),
    }));
    marks
}

/// The first row of line `line` of the layout, or the row past the last one.
fn row_of(laid: &Layout, line: usize) -> usize {
    laid.lines
        .get(line)
        .map_or(laid.rows, |line| line.first_row)
}

impl CodeView {
    /// The lines that differ from the last commit, for the gutter and the scrollbar.
    pub fn set_marks(&self, marks: Vec<LineMark>, cx: &mut App) {
        self.input_ref().update(cx, |input, cx| {
            if let Some(code) = input.code.as_mut()
                && code.marks != marks
            {
                code.marks = marks;
                cx.notify();
            }
        });
    }
}

impl TextInput {
    /// The marks of the gutter's strip that touch `bounds`, where the text starts at `origin`.
    /// A diff side has its own strips (`diff_paint.rs`).
    pub(super) fn strip_marks(
        &self,
        laid: &Layout,
        bounds: Bounds<Pixels>,
        origin: Point<Pixels>,
    ) -> Vec<StripMark> {
        let Some(code) = self.code.as_ref().filter(|code| code.diff.is_none()) else {
            return Vec::new();
        };
        let row_top = |row: usize| origin.y + laid.line_height * row as f32;
        code.marks
            .iter()
            .filter_map(|mark| {
                let top = row_top(row_of(laid, mark.lines.start));
                let bottom = row_top(row_of(laid, mark.lines.end));
                let shown = bottom >= bounds.top() && top <= bounds.bottom();
                shown.then_some(StripMark {
                    top,
                    height: (bottom > top).then_some(bottom - top),
                    kind: mark.kind,
                })
            })
            .collect()
    }

    /// The markers on the scrollbar `bar`: the changes, then the other places of the selected
    /// text over them.
    pub(super) fn markers(
        &self,
        laid: &Layout,
        bar: &BarBounds,
        cx: &App,
    ) -> Vec<(Bounds<Pixels>, Hsla)> {
        let mut markers = self.change_markers(laid, bar, cx);
        markers.extend(self.bar_markers(laid, bar, cx));
        markers
    }

    /// The change markers on the scrollbar `bar`: in the left third, each as high as its share of
    /// the rows, at least 2 px.
    fn change_markers(
        &self,
        laid: &Layout,
        bar: &BarBounds,
        cx: &App,
    ) -> Vec<(Bounds<Pixels>, Hsla)> {
        let Some(code) = self.code.as_ref() else {
            return Vec::new();
        };
        let marks: &[LineMark] = match code.diff.as_ref() {
            Some(diff) => &diff.marks,
            None => &code.marks,
        };
        if marks.is_empty() {
            return Vec::new();
        }
        let scroll_rows = laid.rows.saturating_sub(1) as f32;
        let unit = if scroll_rows > 0. {
            (bar.track.size.height - bar.thumb.size.height) / scroll_rows
        } else {
            laid.line_height
        };
        let border = px(1.);
        let column = ((BAR_WIDTH - border) / 3.).floor();
        let (left, top) = (bar.track.left() + border, bar.track.top());
        let mut markers = Vec::new();
        for mark in marks {
            let start = top + unit * row_of(laid, mark.lines.start) as f32;
            let end = top + unit * row_of(laid, mark.lines.end) as f32;
            let height = (end - start).max(MIN_MARKER);
            let bounds = Bounds::new(point(left, start), size(column, height));
            merge_marker(&mut markers, bounds, color_of(mark.kind, cx));
        }
        markers
    }
}

/// Adds a scrollbar marker to `markers`. On a long diff many markers share a track pixel: one
/// that starts inside the last one, in the same opaque colour, grows that one instead, which
/// paints the same pixels with one quad.
pub(super) fn merge_marker(
    markers: &mut Vec<(Bounds<Pixels>, Hsla)>,
    bounds: Bounds<Pixels>,
    color: Hsla,
) {
    if let Some((last, last_color)) = markers.last_mut()
        && *last_color == color
        && color.a >= 1.
        && last.left() == bounds.left()
        && last.size.width == bounds.size.width
        && bounds.top() >= last.top()
        && bounds.top() <= last.bottom()
    {
        last.size.height = bounds.bottom().max(last.bottom()) - last.top();
        return;
    }
    markers.push((bounds, color));
}

/// Paints the strip's marks at `left`: a bar as wide as a diff side's strip, or a triangle that
/// points at the text between two lines.
pub(super) fn paint_strip(
    marks: &[StripMark],
    left: Pixels,
    line_height: Pixels,
    window: &mut Window,
    cx: &App,
) {
    let width = (line_height * STRIP).floor();
    for mark in marks {
        let color = color_of(mark.kind, cx);
        let Some(height) = mark.height else {
            let mut path = PathBuilder::fill();
            path.move_to(point(left, mark.top - width));
            path.line_to(point(left + width, mark.top));
            path.line_to(point(left, mark.top + width));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
            continue;
        };
        window.paint_quad(fill(
            Bounds::new(point(left, mark.top), size(width, height)),
            color,
        ));
    }
}
