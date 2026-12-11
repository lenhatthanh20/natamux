//! The link under a grid point: an OSC 8 link, or a URL of the logical line.

use alacritty_terminal::Term;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Boundary, Column, Line, Point};
use alacritty_terminal::term::cell::Flags;

use crate::terminals::term::event_loop::Listener;
use crate::terminals::term::links;
use crate::terminals::term::model::HoveredWord;

/// The link at `point`: an OSC 8 link of its cells (its whole run of cells on the line), else a
/// URL of its logical line (wrapped rows joined).
pub(super) fn link_at(term: &Term<Listener>, point: Point) -> Option<HoveredWord> {
    let columns = term.columns();
    if point.line < term.topmost_line()
        || point.line > term.bottommost_line()
        || point.column.0 >= columns
    {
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
        });
    }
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
    let (range, url) = links::url_at(&text, at?)?;
    let start = *cells.get(range.start)?;
    let end = *cells.get(range.end.checked_sub(1)?)?;
    Some(HoveredWord {
        word: url,
        range: start..=end,
    })
}
