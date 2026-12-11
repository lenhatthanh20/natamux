//! The scan of a terminal find (B-T2). It walks the history in slices of rows and takes the
//! screen's lock for one slice at a time, so output waits for a slice at most, never for a whole
//! scan of a 10 MB history. It stops when a newer search starts, and after `MAX_MATCHES`.

use std::sync::atomic::{AtomicBool, Ordering};

use alacritty_terminal::Term;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Direction, Line, Point};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::search::{Match, RegexIter, RegexSearch};

use crate::terminals::term::event_loop::Listener;

/// The most matches a find keeps (V3): the bar shows "10,000+" past it.
pub const MAX_MATCHES: usize = 10_000;
/// The rows of one slice, about a millisecond of search.
const SLICE_ROWS: i32 = 1_000;

/// What a scan found: the matches in grid order, and whether there were more than kept.
#[derive(Debug, Default)]
pub struct Found {
    pub matches: Vec<Match>,
    pub capped: bool,
}

/// Every match of `regex` from the top of the history down. None when `cancel` was set before
/// it ended. `between` runs after each slice, with the lock free.
///
/// shortcut: output that comes between two slices moves the lines, so matches of the slices
/// before can be a few lines off, as all matches already are after new output. The next slice
/// follows the last row searched, so no row is skipped, also when the history is full.
pub fn scan(
    term: &FairMutex<Term<Listener>>,
    regex: &mut RegexSearch,
    cancel: &AtomicBool,
    mut between: impl FnMut(),
) -> Option<Found> {
    let mut found = Found::default();
    // The last row of the slice before: its line, its id and the top line then.
    let mut done: Option<(Line, *const Cell, Line)> = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let screen = term.lock();
        let (top, bottom) = (screen.topmost_line(), screen.bottommost_line());
        let start = done.map_or(top, |(end, id, was_top)| {
            // A full history keeps its top line while output still moves the rows up, so the
            // move is read from the row itself. A row that is gone (a resize or a clear) falls
            // back to the move of the top.
            let now = find_row(&screen, id, end).unwrap_or(Line(end.0 + top.0 - was_top.0));
            Line(now.0 + 1).max(top)
        });
        if start > bottom {
            break;
        }
        let last = screen.last_column();
        // A slice ends on a row that does not wrap, so no match on one line is cut in two.
        let mut end = Line((start.0 + SLICE_ROWS - 1).min(bottom.0));
        while end < bottom && screen.grid()[end][last].flags.contains(Flags::WRAPLINE) {
            end = Line(end.0 + 1);
        }
        let from = Point::new(start, Column(0));
        let to = Point::new(end, last);
        for one in RegexIter::new(from, to, Direction::Right, &screen, &mut *regex) {
            if found.matches.len() == MAX_MATCHES {
                found.capped = true;
                return Some(found);
            }
            found.matches.push(one);
        }
        if end >= bottom {
            break;
        }
        done = Some((end, row_id(&screen, end), top));
        drop(screen);
        between();
    }
    Some(found)
}

/// The address of the first cell of `line`. Output moves rows in the grid's ring, not their
/// cells, so the address names the row wherever it moves.
fn row_id(screen: &Term<Listener>, line: Line) -> *const Cell {
    &screen.grid()[line][Column(0)]
}

/// The line the row `id` is on now; output only moves it up from `was`. None when it is gone.
///
/// shortcut: a clear can give a dropped row's cells to a new row, or output of more than the
/// whole history can bring the row back at the bottom; then the slice starts off, as the
/// matches already are after a clear.
fn find_row(screen: &Term<Listener>, id: *const Cell, was: Line) -> Option<Line> {
    let from = was.min(screen.bottommost_line());
    (screen.topmost_line().0..=from.0)
        .rev()
        .map(Line)
        .find(|&line| std::ptr::eq(row_id(screen, line), id))
}

#[cfg(test)]
#[path = "find_scan_tests.rs"]
mod tests;
