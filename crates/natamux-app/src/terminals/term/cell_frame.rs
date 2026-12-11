//! The cells of a frame, placed and shaped: background rects, runs of text and block elements.
//! Most frames change no cell (a blink of the cursor, a key before its echo, a fade of the
//! scrollbar), so the cells of the last frame are kept and used again while all they are made
//! from is the same. A frame that changed some cells lays out and shapes only the rows that
//! changed (`cell_rows`).

use std::ops::RangeInclusive;
use std::rc::Rc;
use std::sync::Arc;

use alacritty_terminal::index::Point as GridPoint;
use gpui::{Bounds, Font, Hsla, Pixels, Point, ShapedLine, WindowTextSystem, point, size};
use theme::Theme;

use self::cell_rows::KeptRows;
use super::{Metrics, merged_rects};
use crate::terminals::term::cell_layout::{self, BLOCK_COLUMNS, BLOCK_LINES};
use crate::terminals::term::model::Content;

/// What a frame paints for its cells, in window pixels.
#[derive(Default)]
pub(super) struct CellFrame {
    pub(super) rects: Vec<(Bounds<Pixels>, Hsla)>,
    pub(super) runs: Vec<(Point<Pixels>, ShapedLine)>,
    pub(super) blocks: Vec<(Bounds<Pixels>, Hsla)>,
}

/// All the cells of a frame are made from, but the theme. The version stands for the cells:
/// the model gives another one whenever a copy changed a cell.
#[derive(PartialEq)]
struct Key {
    cells_version: u64,
    display_offset: usize,
    hovered: Option<RangeInclusive<GridPoint>>,
    font: Font,
    font_size: Pixels,
    cell_width: Pixels,
    line_height: Pixels,
    origin: Point<Pixels>,
}

/// The cells of the last frame and what they were made from.
pub struct FrameMemo {
    key: Key,
    /// Held, so no other theme can take its address while it is compared by address.
    theme: Arc<Theme>,
    cells: Rc<CellFrame>,
    /// The rows the cells were made from, for the next frame that changed some.
    rows: KeptRows,
    #[cfg(test)]
    laid: cell_layout::CellLayout,
}

/// The cells of `content` with the grid's top left at `origin`: those of the last frame when
/// they were made from the same, else made now from the rows of the last frame that stayed the
/// same and rows laid out and shaped now, and kept in `memo`.
pub(super) fn cells(
    memo: &mut Option<FrameMemo>,
    content: &Content,
    theme: &Arc<Theme>,
    metrics: &Metrics,
    origin: Point<Pixels>,
    text_system: &WindowTextSystem,
) -> Rc<CellFrame> {
    let hovered = content.last_hovered_word.as_ref().map(|word| &word.range);
    let key = Key {
        cells_version: content.cells_version,
        display_offset: content.display_offset,
        hovered: hovered.cloned(),
        font: metrics.font.clone(),
        font_size: metrics.font_size,
        cell_width: metrics.cell_width,
        line_height: metrics.line_height,
        origin,
    };
    // A part missing from a key would draw an old screen, so every frame of every test is
    // checked against a new layout of all the cells.
    #[cfg(test)]
    let full = || {
        cell_layout::layout(
            &content.cells,
            content.display_offset,
            theme,
            hovered,
            cell_layout::MINIMUM_CONTRAST,
        )
    };
    if let Some(kept) = memo.as_ref()
        && kept.key == key
        && Arc::ptr_eq(&kept.theme, theme)
    {
        #[cfg(test)]
        assert!(kept.laid == full(), "the kept cells are not this frame's");
        return kept.cells.clone();
    }
    #[cfg(test)]
    super::LAYOUTS.with(|count| count.set(count.get() + 1));
    let mut rows = memo.take().map(|kept| kept.rows).unwrap_or_default();
    rows.update(content, theme, metrics, text_system);
    let laid = rows.placed();
    #[cfg(test)]
    assert!(laid == full(), "the kept rows are not this frame's");
    let cells = Rc::new(frame(&laid, &rows, metrics, origin));
    *memo = Some(FrameMemo {
        key,
        theme: theme.clone(),
        cells: cells.clone(),
        rows,
        #[cfg(test)]
        laid,
    });
    cells
}

/// The rects and blocks of `laid` and the shaped runs of `rows`, in window pixels.
fn frame(
    laid: &cell_layout::CellLayout,
    rows: &KeptRows,
    metrics: &Metrics,
    origin: Point<Pixels>,
) -> CellFrame {
    let (cell_width, line_height) = (metrics.cell_width, metrics.line_height);
    let at = |line: usize, column: usize| {
        point(
            origin.x + cell_width * column as f32,
            origin.y + line_height * line as f32,
        )
    };
    let rects = merged_rects(&laid.rects)
        .into_iter()
        .map(|(rect, lines)| {
            let start = at(rect.line, rect.column);
            let bounds = Bounds {
                origin: point(start.x.floor(), start.y),
                size: size(
                    (cell_width * rect.cells as f32).ceil(),
                    line_height * lines as f32,
                ),
            };
            (bounds, rect.color)
        })
        .collect();
    let runs = rows
        .runs()
        .map(|(line, run, shaped)| (at(line, run.column), shaped.clone()))
        .collect();
    let (part_width, part_height) = (
        cell_width / BLOCK_COLUMNS as f32,
        line_height / BLOCK_LINES as f32,
    );
    let blocks = laid
        .blocks
        .iter()
        .map(|block| {
            let bounds = Bounds {
                origin: point(
                    origin.x + part_width * block.column as f32,
                    origin.y + part_height * block.line as f32,
                ),
                size: size(
                    part_width * block.columns as f32,
                    part_height * block.lines as f32,
                ),
            };
            (bounds, block.color)
        })
        .collect();
    CellFrame {
        rects,
        runs,
        blocks,
    }
}

#[path = "cell_rows.rs"]
mod cell_rows;

#[cfg(test)]
#[path = "cell_frame_tests.rs"]
mod tests;
