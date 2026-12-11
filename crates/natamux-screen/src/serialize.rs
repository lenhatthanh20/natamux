//! A snapshot that xterm.js replays to the same screen, as xterm's `SerializeAddon` writes it:
//! the normal buffer with its history, the alternate screen when it is on, the cursor and the
//! modes. The text and colours are the same; the bytes may differ.

use std::fmt::Write;

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::{Dimensions, Grid};
use alacritty_terminal::term::cell::Cell;
use alacritty_terminal::term::{Term, TermMode};

use crate::cold::ColdRows;
use crate::rows::{RowState, Style, row_end, write_row, write_sgr};

/// `max_history` keeps only the newest rows of the history above the screen; `None` keeps all.
/// The cold rows are the oldest part of the normal buffer's history.
pub fn serialize(
    term: &mut Term<VoidListener>,
    cold: &ColdRows,
    max_history: Option<usize>,
) -> Vec<u8> {
    let mut out = String::new();
    let mode = *term.mode();
    if mode.contains(TermMode::ALT_SCREEN) {
        with_normal(term, |term| {
            write_grid(&mut out, term.grid(), max_history, Some(cold));
        });
        out.push_str("\x1b[?1049h\x1b[H");
        write_grid(&mut out, term.grid(), max_history, None);
    } else {
        write_grid(&mut out, term.grid(), max_history, Some(cold));
    }
    write_modes(&mut out, mode);
    // The pen a program set last, for the output that comes after the snapshot.
    let pen = Style::of(&term.grid().cursor.template);
    if pen != Style::default() {
        write_sgr(&mut out, &pen);
    }
    out.into_bytes()
}

/// The rows of the normal buffer `grid` with the cold rows above them, as a snapshot writes them.
pub(crate) fn normal_bytes(grid: &Grid<Cell>, cold: &ColdRows) -> Vec<u8> {
    let mut out = String::new();
    write_grid(&mut out, grid, None, Some(cold));
    out.into_bytes()
}

/// Runs `work` with the normal buffer in front. alacritty keeps it private while the alternate
/// screen is on: switching back and forth shows it. The switch clears the alternate screen, so it
/// is copied before.
pub(crate) fn with_normal<R>(
    term: &mut Term<VoidListener>,
    work: impl FnOnce(&mut Term<VoidListener>) -> R,
) -> R {
    if !term.mode().contains(TermMode::ALT_SCREEN) {
        return work(term);
    }
    let alternate = term.grid().clone();
    term.swap_alt();
    let result = work(term);
    term.swap_alt();
    *term.grid_mut() = alternate;
    result
}

/// Rows from the top of the history down, then the cursor. With no history, as `SerializeAddon`,
/// the rows end at the last one with content or the cursor; with history every row is written,
/// so the screen starts at the same row. History lines have negative numbers, so the newest
/// `max_history` rows start at `-max_history`. A cut that lands inside a wrapped line starts at
/// its tail: that row is written as it is, and nothing after it depends on the rows before.
fn write_grid(
    out: &mut String,
    grid: &Grid<Cell>,
    max_history: Option<usize>,
    cold: Option<&ColdRows>,
) {
    let history = grid.history_size();
    let top = match max_history {
        Some(max) => grid
            .topmost_line()
            .0
            .max(-i32::try_from(max).unwrap_or(i32::MAX)),
        None => grid.topmost_line().0,
    };
    let shown = cold.map_or(0, |cold| cold.shown(history, max_history));
    let columns = grid.columns();
    let cursor = grid.cursor.point;
    let last = if history > 0 || shown > 0 {
        grid.bottommost_line().0
    } else {
        let content = (0..=grid.bottommost_line().0)
            .rev()
            .find(|row| row_end(grid, *row) > 0)
            .unwrap_or(0);
        content.max(cursor.line.0)
    };
    let mut state = match cold {
        Some(cold) if shown > 0 => cold.write_newest(out, shown),
        _ => RowState::default(),
    };
    let mut at = 0;
    for row in top..=last {
        at = write_row(out, grid, row, &mut state, row < last);
    }
    if state.pen != Style::default() {
        out.push_str("\x1b[0m");
    }
    // Where the writing left the cursor, as a terminal that just wrote it holds it.
    let column = if grid.cursor.input_needs_wrap {
        columns
    } else {
        cursor.column.0
    };
    if (cursor.line.0, column) != (last, at) {
        let _ = write!(out, "\x1b[{};{}H", cursor.line.0 + 1, cursor.column.0 + 1);
    }
}

/// The modes `SerializeAddon._serializeModes` writes, in its order, and the ones it cannot read
/// back from xterm but the dashboard needs: the mouse encoding and a hidden cursor.
fn write_modes(out: &mut String, mode: TermMode) {
    let on = [
        (TermMode::APP_CURSOR, "\x1b[?1h"),
        (TermMode::APP_KEYPAD, "\x1b[?66h"),
        (TermMode::BRACKETED_PASTE, "\x1b[?2004h"),
        (TermMode::INSERT, "\x1b[4h"),
        (TermMode::ORIGIN, "\x1b[?6h"),
        (TermMode::FOCUS_IN_OUT, "\x1b[?1004h"),
    ];
    for (flag, sequence) in on {
        if mode.contains(flag) {
            out.push_str(sequence);
        }
    }
    if !mode.contains(TermMode::LINE_WRAP) {
        out.push_str("\x1b[?7l");
    }
    if mode.contains(TermMode::MOUSE_MOTION) {
        out.push_str("\x1b[?1003h");
    } else if mode.contains(TermMode::MOUSE_DRAG) {
        out.push_str("\x1b[?1002h");
    } else if mode.contains(TermMode::MOUSE_REPORT_CLICK) {
        out.push_str("\x1b[?1000h");
    }
    if mode.contains(TermMode::SGR_MOUSE) {
        out.push_str("\x1b[?1006h");
    }
    // The dashboard resets before a snapshot, which shows the cursor. A program that hid it to
    // draw its own would then have two.
    if !mode.contains(TermMode::SHOW_CURSOR) {
        out.push_str("\x1b[?25l");
    }
}

#[cfg(test)]
#[path = "serialize_tests.rs"]
mod tests;
