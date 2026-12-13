//! History rows older than the ones alacritty keeps as cells. Each is kept as the bytes a snapshot
//! writes for it: a cell takes 24 bytes, a character of a snapshot about one (T-0438 C-T1).

use std::collections::VecDeque;
use std::ops::Range;

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::{Dimensions, Grid};
use alacritty_terminal::index::Column;
use alacritty_terminal::term::Term;
use alacritty_terminal::term::cell::Cell;
use alacritty_terminal::vte::ansi::{Processor, Timeout};

use crate::rows::{RowState, Style, write_row, write_sgr};

/// One row as a snapshot writes it in the middle of the history, with its line end.
struct ColdRow {
    text: Box<str>,
    /// The pen of a row that goes on from a wrapped row. A snapshot that starts at this row
    /// sets it first, as the rows that set it are not written.
    pen_before: Option<Box<Style>>,
}

pub(crate) struct ColdRows {
    rows: VecDeque<ColdRow>,
    /// What the newest row leaves for the row after it.
    tail: RowState,
    /// The most rows above the screen, cold and hot together.
    limit: usize,
    /// Rows that ever went cold. It only grows, so it tells how many went cold since a moment.
    pushed: usize,
}

impl ColdRows {
    pub(crate) fn new(limit: usize) -> ColdRows {
        ColdRows {
            rows: VecDeque::new(),
            tail: RowState::default(),
            limit,
            pushed: 0,
        }
    }

    pub(crate) fn pushed(&self) -> usize {
        self.pushed
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.rows.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub(crate) fn limit(&self) -> usize {
        self.limit
    }

    pub(crate) fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
    }

    /// The history was cleared: the next row that goes cold starts a new history.
    pub(crate) fn clear(&mut self) {
        self.rows = VecDeque::new();
        self.tail = RowState::default();
    }

    /// Adds the `lines` of `grid`, oldest first, after the newest cold row.
    pub(crate) fn push_rows(&mut self, grid: &Grid<Cell>, lines: Range<i32>) {
        for row in lines {
            let pen_before = self.pen_before();
            self.pushed = self.pushed.wrapping_add(1);
            let mut text = String::new();
            write_row(&mut text, grid, row, &mut self.tail, true);
            self.rows.push_back(ColdRow {
                text: text.into_boxed_str(),
                pen_before,
            });
        }
    }

    fn pen_before(&self) -> Option<Box<Style>> {
        (self.tail.pending_wrap && self.tail.pen != Style::default())
            .then(|| Box::new(self.tail.pen))
    }

    /// Drops the oldest rows until `keep` are left.
    pub(crate) fn trim(&mut self, keep: usize) {
        let extra = self.rows.len().saturating_sub(keep);
        self.rows.drain(..extra);
    }

    /// The rows a snapshot writes above `hot` history rows, when it keeps at most `max` rows
    /// above the screen.
    pub(crate) fn shown(&self, hot: usize, max: Option<usize>) -> usize {
        let room = max.map_or(self.limit, |max| max.min(self.limit));
        room.saturating_sub(hot).min(self.rows.len())
    }

    /// Writes the newest `count` rows, and returns what they leave for the row after them.
    pub(crate) fn write_newest(&self, out: &mut String, count: usize) -> RowState {
        let first = self.rows.len().saturating_sub(count);
        if let Some(pen) = self
            .rows
            .get(first)
            .and_then(|row| row.pen_before.as_deref())
        {
            write_sgr(out, pen);
        }
        for row in self.rows.range(first..) {
            out.push_str(&row.text);
        }
        self.tail
    }

    /// Every row as one text, to wrap again at another width; the store is empty after it.
    pub(crate) fn take_text(&mut self) -> String {
        let mut text = String::new();
        self.write_newest(&mut text, self.rows.len());
        self.clear();
        text
    }
}

/// Types the cold rows' `text` into `term` a line at a time. A wrap at the bottom fills the new
/// row with the pen's background, where alacritty's reflow pads a row with empty cells: the cells
/// after the end of each line are made empty again, so the rows are the ones the reflow makes.
pub(crate) fn type_lines<T: Timeout>(
    term: &mut Term<VoidListener>,
    parser: &mut Processor<T>,
    text: &str,
) {
    for line in text.split_inclusive("\r\n") {
        let body = line.strip_suffix("\r\n").unwrap_or(line);
        parser.advance(term, body.as_bytes());
        let grid = term.grid_mut();
        if !grid.cursor.input_needs_wrap {
            let point = grid.cursor.point;
            let columns = grid.columns();
            let row = &mut grid[point.line];
            for column in point.column.0..columns {
                row[Column(column)] = Cell::default();
            }
        }
        parser.advance(term, &line.as_bytes()[body.len()..]);
    }
}
