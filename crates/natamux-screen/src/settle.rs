//! Moves the oldest history rows out of alacritty's cells into the cold store (T-0438 C-T1).

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::{Config, Term};

use crate::cold::ColdRows;
use crate::rows::ends_wrapped;

pub(crate) fn history_config(rows: usize) -> Config {
    Config {
        scrolling_history: rows,
        ..Config::default()
    }
}

pub(crate) fn set_history(term: &mut Term<VoidListener>, rows: usize) {
    term.set_options(history_config(rows));
}

/// Moves the history rows over `hot_rows` to the cold store, keeps the newest `keep` rows above
/// the screen in all, and sets alacritty's history to `cap` or more. Returns the hot rows left
/// and the history alacritty keeps now.
pub(crate) fn settle(
    term: &mut Term<VoidListener>,
    cold: &mut ColdRows,
    hot_rows: usize,
    cap: usize,
    keep: usize,
) -> (usize, usize) {
    let grid = term.grid();
    let history = grid.history_size();
    let top = grid.topmost_line().0;
    let over = i32::try_from(history.saturating_sub(hot_rows)).unwrap_or(i32::MAX);
    let mut end = top.saturating_add(over);
    // A line goes cold whole or stays hot whole. Cut in two, a width change would wrap its hot
    // part from column 0 apart from its cold part. Kept hot, a long line never leaves fewer hot
    // rows than `hot_rows` for a taller screen to pull back.
    while end > top && ends_wrapped(grid, end - 1) {
        end -= 1;
    }
    let moved = usize::try_from(end - top).unwrap_or(0);
    let hot = history - moved;
    if moved > 0 {
        cold.push_rows(grid, top..end);
        // A smaller history drops its oldest rows: the ones that just went cold.
        set_history(term, hot);
    }
    // A long line kept hot gets the same room for the next piece of output as the hot rows, up to
    // the rows the screen keeps in all.
    let wanted = hot.saturating_add(cap.saturating_sub(hot_rows));
    let live = cap.max(wanted.min(keep));
    set_history(term, live);
    // A cap under the hot rows drops their oldest too.
    let hot = hot.min(live);
    cold.trim(keep.saturating_sub(hot));
    (hot, live)
}
