//! The link under a grid point: an OSC 8 link, a URL of the logical line, or a file of the
//! worktree named on one row.

use std::ops::{Range, RangeInclusive};

use alacritty_terminal::Term;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Boundary, Column, Line, Point};
use alacritty_terminal::term::cell::Flags;

use crate::terminals::term::event_loop::Listener;
use crate::terminals::term::links::{self, FilePlace};
use crate::terminals::term::model::HoveredWord;

/// The link at `point`: an OSC 8 link of its cells (its whole run of cells on the line), else a
/// URL of its logical line (wrapped rows joined), else a path of `files`, which is sorted.
pub(super) fn link_at(
    term: &Term<Listener>,
    point: Point,
    files: &[String],
) -> Option<HoveredWord> {
    if !on_grid(term, point) {
        return None;
    }
    let grid = term.grid();
    if let Some(link) = grid[point].hyperlink() {
        let same = |at: Point| grid[at].hyperlink().as_ref() == Some(&link);
        // Grid, not None: None wraps around, so a screen full of one link would loop forever.
        let mut start = point;
        loop {
            let before = start.sub(term, Boundary::Grid, 1);
            if before == start || !same(before) {
                break;
            }
            start = before;
        }
        let mut end = point;
        loop {
            let after = end.add(term, Boundary::Grid, 1);
            if after == end || !same(after) {
                break;
            }
            end = after;
        }
        return Some(HoveredWord {
            word: link.uri().to_owned(),
            range: start..=end,
            file: None,
        });
    }
    let line = LogicalLine::around(term, point)?;
    if let Some((range, url)) = links::url_at(&line.text, line.at) {
        return Some(HoveredWord {
            word: url,
            range: line.points(&range)?,
            file: None,
        });
    }
    let (word, file) = line.file()?;
    files.binary_search(&file.path).ok()?;
    let shown = line.text.chars().skip(word.start).take(word.len());
    Some(HoveredWord {
        word: shown.collect(),
        range: line.points(&word)?,
        file: Some(file),
    })
}

/// The text at `point` may be a file of the worktree: only then the list of files is needed.
pub(super) fn may_be_file(term: &Term<Listener>, point: Point) -> bool {
    on_grid(term, point)
        && term.grid()[point].hyperlink().is_none()
        && LogicalLine::around(term, point).is_some_and(|line| {
            links::url_at(&line.text, line.at).is_none() && line.file().is_some()
        })
}

fn on_grid(term: &Term<Listener>, point: Point) -> bool {
    point.line >= term.topmost_line()
        && point.line <= term.bottommost_line()
        && point.column.0 < term.columns()
}

/// The wrapped rows around a point, joined.
struct LogicalLine {
    text: String,
    /// The grid point of each char of `text`.
    cells: Vec<Point>,
    /// The char at the point.
    at: usize,
}

impl LogicalLine {
    fn points(&self, chars: &Range<usize>) -> Option<RangeInclusive<Point>> {
        let start = *self.cells.get(chars.start)?;
        let end = *self.cells.get(chars.end.checked_sub(1)?)?;
        Some(start..=end)
    }

    /// The file position under the point, when it is on one row: a path that wraps is no link.
    /// It is found on the joined rows, so a cut one never passes for a shorter one.
    fn file(&self) -> Option<(Range<usize>, FilePlace)> {
        let (chars, file) = links::file_at(&self.text, self.at)?;
        let points = self.points(&chars)?;
        (points.start().line == points.end().line).then_some((chars, file))
    }

    fn around(term: &Term<Listener>, point: Point) -> Option<LogicalLine> {
        let (grid, columns) = (term.grid(), term.columns());
        let last = Column(columns - 1);
        let wraps = |line: Line| grid[line][last].flags.contains(Flags::WRAPLINE);
        let mut top = point.line;
        while top > term.topmost_line() && wraps(Line(top.0 - 1)) {
            top = Line(top.0 - 1);
        }
        let mut bottom = point.line;
        while bottom < term.bottommost_line() && wraps(bottom) {
            bottom = Line(bottom.0 + 1);
        }
        let mut text = String::new();
        let mut cells = Vec::new();
        let mut at = None;
        for line in top.0..=bottom.0 {
            for column in 0..columns {
                let here = Point::new(Line(line), Column(column));
                let cell = &grid[here];
                if cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    if here == point {
                        at = cells.len().checked_sub(1);
                    }
                    continue;
                }
                if here == point {
                    at = Some(cells.len());
                }
                text.push(cell.c);
                cells.push(here);
            }
        }
        Some(LogicalLine {
            text,
            cells,
            at: at?,
        })
    }
}

#[cfg(test)]
#[path = "link_lookup_tests.rs"]
mod tests;
