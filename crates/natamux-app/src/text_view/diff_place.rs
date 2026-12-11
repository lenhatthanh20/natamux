//! Where a diff side's rows were last laid out, for what the diff view draws over it.

use std::ops::Range;
use std::rc::Rc;

use gpui::{Pixels, Point, Size, px};

use crate::git::diff_rows::SideRows;
use crate::text_view::element::Layout;

/// Where a side's rows were last laid out, for what the diff view draws over it. Tops are from the
/// side's top edge, scroll included.
pub struct Place {
    pub(super) laid: Rc<Layout>,
    pub(super) scroll: Point<Pixels>,
    /// The side's top left in the window, and its size.
    pub origin: Point<Pixels>,
    pub size: Size<Pixels>,
    /// The room the scrollbar keeps at the right.
    pub room: Pixels,
}

impl Place {
    pub fn line_height(&self) -> Pixels {
        self.laid.line_height
    }

    pub fn scroll(&self) -> Point<Pixels> {
        self.scroll
    }

    /// The width of the gutter: the text starts right of it.
    pub fn gutter(&self) -> Pixels {
        self.laid.key.gutter
    }

    fn row_top(&self, row: usize) -> Pixels {
        self.laid.line_height * row as f32 - self.scroll.y
    }

    /// The top of line `index` of the text, and the rows it wraps into.
    pub fn line(&self, index: usize) -> Option<(Pixels, usize)> {
        let line = self.laid.lines.get(index)?;
        Some((self.row_top(line.first_row), line.row_starts.len()))
    }

    /// The top of the empty rows above line `line` (`lines.len()`: below the last line), `offset`
    /// rows down into them.
    pub fn block_top(&self, line: usize, offset: usize) -> Pixels {
        self.row_top(self.laid.blocks_top(line) + offset)
    }

    /// The first shown row of line `index`.
    #[cfg(test)]
    pub fn first_row(&self, index: usize) -> Option<usize> {
        Some(self.laid.lines.get(index)?.first_row)
    }

    /// The shown rows, empty rows included.
    #[cfg(test)]
    pub fn rows(&self) -> usize {
        self.laid.rows
    }

    /// The rem size of what the diff view draws over the side: Zed's editor drew its blocks, the
    /// buttons of a change and its pinned header with one rem 1.125 times its font size (B2
    /// shots `workspace-changes-comments`, `changes-diff-focused`).
    pub fn rem_size(&self) -> Pixels {
        self.laid.key.font_size * 1.125
    }

    /// Whether the side pins a file header over its top: Zed's editor did so once the top row
    /// lay at or below the row of a gap, the line between two collapsed parts. As the buffer had
    /// no file, the header said "untitled" (B2 shot `changes-diff-scrollbar`).
    pub fn pins_header(&self, rows: &SideRows) -> bool {
        let top = (self.scroll.y / self.laid.line_height.max(px(1.)))
            .floor()
            .max(0.) as usize;
        // The gap rows go down, so the first one says it.
        crate::text_view::diff_paint::gap_rows(&self.laid, rows)
            .next()
            .is_some_and(|row| row <= top)
    }

    /// The shown rows in view: from the one at the top edge to the one cut by the bottom edge.
    fn rows_in_view(&self) -> Range<usize> {
        let line_height = self.laid.line_height.max(px(1.));
        let first = (self.scroll.y / line_height).floor().max(0.);
        let end = ((self.scroll.y + self.size.height) / line_height)
            .ceil()
            .max(0.);
        first as usize..end as usize
    }

    /// The blocks of `rows` near the view (`diff_paint::blocks_near`), so a caller looks at
    /// those only.
    pub fn blocks_in_view(&self, rows: &SideRows) -> Range<usize> {
        crate::text_view::diff_paint::blocks_near(&self.laid, rows, self.rows_in_view())
    }

    /// The lines whose rows are in view, with one more line each side.
    pub fn lines_near_view(&self) -> Range<usize> {
        let rows = self.rows_in_view();
        let start = self.laid.line_index_of_row(rows.start).saturating_sub(1);
        let end = (self.laid.line_index_of_row(rows.end) + 2).min(self.laid.lines.len());
        start..end.max(start)
    }

    /// The width of a change's strip at the gutter's left edge.
    pub fn strip(&self) -> Pixels {
        (self.laid.line_height * crate::text_view::diff_paint::STRIP).floor()
    }

    /// The closed hunk whose gutter marker is at `at` from the side's top left.
    pub fn closed_marker_at(&self, rows: &SideRows, at: Point<Pixels>) -> Option<usize> {
        crate::text_view::diff_paint::closed_marker_at(&self.laid, rows, at.x, at.y + self.scroll.y)
    }

    /// The line whose rows are at `y` from the side's top; None on an empty row.
    pub fn line_at(&self, y: Pixels) -> Option<usize> {
        let at = y + self.scroll.y;
        if at < px(0.) {
            return None;
        }
        let row = (at / self.laid.line_height.max(px(1.))) as usize;
        let index = self.laid.line_index_of_row(row);
        let line = self.laid.lines.get(index)?;
        (row >= line.first_row && row < line.first_row + line.row_starts.len()).then_some(index)
    }
}
