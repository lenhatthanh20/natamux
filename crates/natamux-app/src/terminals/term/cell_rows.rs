//! The rows of the last frame, laid out and shaped, kept for the next one (B-T1). A row whose
//! cells are the same is used again, also when it moved: a spinner, a new line of output or a
//! scroll lays out and shapes only the rows that changed.

use std::ops::RangeInclusive;
use std::sync::Arc;

use alacritty_terminal::index::Point as GridPoint;
use gpui::{Font, FontStyle, Pixels, ShapedLine, WindowTextSystem};
use theme::Theme;

use super::Metrics;
use crate::terminals::term::cell_layout::{
    self, CellLayout, ContrastMemo, MINIMUM_CONTRAST, RowLayout, RowStyle, TextRun,
};
use crate::terminals::term::model::{Content, IndexedCell};

/// Past this many colour pairs the contrast memo starts again: programs that pick their own
/// backgrounds could grow it without end.
const MAX_PAIRS: usize = 4096;

#[cfg(test)]
thread_local! {
    static ROWS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// How many rows this thread laid out and shaped.
#[cfg(test)]
pub fn rows_laid() -> usize {
    ROWS.with(std::cell::Cell::get)
}

struct Row {
    /// The cells it was made from.
    cells: Vec<IndexedCell>,
    /// The cell before the row had zero-width characters.
    after_extras: bool,
    /// The same for the row after it.
    extras_out: bool,
    laid: RowLayout,
    /// The runs of `laid`, shaped, in its order.
    shaped: Vec<ShapedLine>,
}

impl Row {
    /// Made from the same: the cells and the flag before them. With a hover the grid points
    /// count too, as the hovered range is in grid points.
    fn same(&self, cells: &[IndexedCell], after_extras: bool, points: bool) -> bool {
        self.after_extras == after_extras
            && self.cells.len() == cells.len()
            && self.cells.iter().zip(cells).all(|(kept, new)| {
                let at = if points {
                    kept.point == new.point
                } else {
                    kept.point.column == new.point.column
                };
                at && kept.cell == new.cell
            })
    }
}

/// What every row is laid out and shaped with, beside its cells.
#[derive(PartialEq)]
struct Look {
    font: Font,
    font_size: Pixels,
    cell_width: Pixels,
    hovered: Option<RangeInclusive<GridPoint>>,
}

#[derive(Default)]
pub(super) struct KeptRows {
    /// By shown line.
    rows: Vec<Option<Row>>,
    look: Option<Look>,
    /// Held, so no other theme can take its address while it is compared by address.
    theme: Option<Arc<Theme>>,
    /// The display offset and the line count of the frame the rows are of.
    at: (usize, usize),
    contrast: ContrastMemo,
}

impl KeptRows {
    /// The rows of `content`: the kept ones where they are made from the same, the others laid
    /// out and shaped now. Another theme, font or hover lays out all of them.
    pub(super) fn update(
        &mut self,
        content: &Content,
        theme: &Arc<Theme>,
        metrics: &Metrics,
        text_system: &WindowTextSystem,
    ) {
        let hovered = content
            .last_hovered_word
            .as_ref()
            .map(|word| word.range.clone());
        let look = Look {
            font: metrics.font.clone(),
            font_size: metrics.font_size,
            cell_width: metrics.cell_width,
            hovered: hovered.clone(),
        };
        let same_theme = self
            .theme
            .as_ref()
            .is_some_and(|kept| Arc::ptr_eq(kept, theme));
        if !same_theme || self.contrast.len() > MAX_PAIRS {
            self.contrast.clear();
        }
        let mut old = std::mem::take(&mut self.rows);
        if !same_theme || self.look.as_ref() != Some(&look) {
            old.clear();
        }
        self.theme = Some(theme.clone());
        self.look = Some(look);
        // How far the rows of the last frame moved down: a scroll up moves them down, output
        // moves them up.
        let (offset, lines) = (content.display_offset, content.total_lines);
        let moved = (offset as i64 - self.at.0 as i64) - (lines as i64 - self.at.1 as i64);
        self.at = (offset, lines);
        let style = RowStyle {
            theme,
            hovered: hovered.as_ref(),
            minimum_contrast: MINIMUM_CONTRAST,
        };
        let points = hovered.is_some();
        let mut after_extras = false;
        for (line, cells) in cell_layout::shown_rows(&content.cells, offset) {
            // Where the row may have been: moved as the counts say, in place, or one line
            // lower (a line of output once the history is full, when the count stays).
            let from = [
                usize::try_from(line as i64 - moved).ok(),
                Some(line),
                Some(line + 1),
            ];
            let kept = from.into_iter().flatten().find_map(|at| {
                let slot = old.get_mut(at)?;
                let same = slot.as_ref()?.same(cells, after_extras, points);
                if same { slot.take() } else { None }
            });
            let row = match kept {
                Some(row) => row,
                None => self.lay_out(cells, &style, after_extras, metrics, text_system),
            };
            after_extras = row.extras_out;
            if self.rows.len() <= line {
                self.rows.resize_with(line + 1, || None);
            }
            self.rows[line] = Some(row);
        }
    }

    fn lay_out(
        &mut self,
        cells: &[IndexedCell],
        style: &RowStyle,
        after_extras: bool,
        metrics: &Metrics,
        text_system: &WindowTextSystem,
    ) -> Row {
        #[cfg(test)]
        ROWS.with(|count| count.set(count.get() + 1));
        let (laid, extras_out) =
            cell_layout::layout_row(cells, style, &mut self.contrast, after_extras);
        let shaped = laid
            .runs
            .iter()
            .map(|run| shape(run, metrics, text_system))
            .collect();
        Row {
            cells: cells.to_vec(),
            after_extras,
            extras_out,
            laid,
            shaped,
        }
    }

    /// The rows as one layout, as `cell_layout::layout` gives it.
    pub(super) fn placed(&self) -> CellLayout {
        cell_layout::place(self.laid_rows().map(|(line, row)| (line, &row.laid)))
    }

    /// Each shaped run with its line and its run, in the order of `placed`.
    pub(super) fn runs(&self) -> impl Iterator<Item = (usize, &TextRun, &ShapedLine)> {
        self.laid_rows().flat_map(|(line, row)| {
            row.laid
                .runs
                .iter()
                .zip(&row.shaped)
                .map(move |(run, shaped)| (line, run, shaped))
        })
    }

    fn laid_rows(&self) -> impl Iterator<Item = (usize, &Row)> {
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(line, row)| Some((line, row.as_ref()?)))
    }
}

/// A run in its font, with every glyph one cell wide.
fn shape(run: &TextRun, metrics: &Metrics, text_system: &WindowTextSystem) -> ShapedLine {
    let font = Font {
        weight: run.style.weight,
        style: if run.style.italic {
            FontStyle::Italic
        } else {
            FontStyle::Normal
        },
        ..metrics.font.clone()
    };
    let text_run = gpui::TextRun {
        len: run.text.len(),
        font,
        color: run.style.color,
        background_color: None,
        underline: run.style.underline,
        strikethrough: run.style.strikethrough,
    };
    text_system.shape_line(
        run.text.clone().into(),
        metrics.font_size,
        &[text_run],
        Some(metrics.cell_width),
    )
}
