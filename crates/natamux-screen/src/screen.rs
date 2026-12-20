use std::time::Duration;

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::{Dimensions, Grid};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{Processor, Timeout};
use natamux_proto::terminals::history::{DAEMON_HOT_HISTORY_ROWS, scrollback_lines};

use crate::cold::{ColdRows, type_lines};
use crate::repaint::Repaint;
use crate::rows::{Run, content_end, push_runs};
use crate::scroll_bound::ScrollBound;
use crate::serialize::{normal_bytes, serialize, with_normal};
use crate::settle::{history_config, set_history, settle};

/// Hot rows over their count before the oldest go cold: a move costs two history updates.
const MOVE_BATCH: usize = 128;

/// The screen of one shell. Output is parsed at once, in the order it came, so a snapshot holds
/// exactly the output written before it (xterm.js in the Node daemon parses later and needs a
/// queue for that).
pub struct Screen {
    term: Term<VoidListener>,
    parser: Processor<Unbuffered>,
    sync: SyncFrame,
    /// History rows older than the hot ones, as snapshot bytes.
    cold: ColdRows,
    bound: ScrollBound,
    /// History rows kept as cells; older rows go cold.
    hot_rows: usize,
    /// The history alacritty keeps: the hot rows and room for one piece of output. More while a
    /// long line stays hot.
    history_cap: usize,
    /// History rows of the normal buffer after the last piece of output.
    normal_history: usize,
    /// Finds the rows that a repaint after a width change repeats.
    repaint: Repaint,
}

impl Screen {
    pub fn new(cols: u16, rows: u16) -> Screen {
        Screen::with_hot_rows(cols, rows, DAEMON_HOT_HISTORY_ROWS)
    }

    /// `usize::MAX` hot rows keep all of the history as cells.
    pub(crate) fn with_hot_rows(cols: u16, rows: u16, hot_rows: usize) -> Screen {
        let size = Size::new(cols, rows);
        let limit = scrollback_lines(cols);
        let history_cap = history_cap(limit, size.lines, hot_rows);
        Screen {
            term: Term::new(history_config(history_cap), &size, VoidListener),
            parser: Processor::new(),
            sync: SyncFrame::default(),
            cold: ColdRows::new(limit),
            bound: ScrollBound::default(),
            hot_rows,
            history_cap,
            normal_history: 0,
            repaint: Repaint::default(),
        }
    }

    pub fn write(&mut self, data: &[u8]) {
        self.sync.scan(data);
        self.repaint.scan(data);
        // alacritty ignores a soft reset (DECSTR); xterm.js shows the cursor again and resets the
        // modes. The parts of it that keep the cursor where it is go in at the same point.
        let mut rest = data;
        while let Some(at) = find(rest, SOFT_RESET) {
            let (before, after) = rest.split_at(at + SOFT_RESET.len());
            self.advance(before);
            self.advance(SOFT_RESET_PARTS);
            rest = after;
        }
        self.advance(rest);
        // Under the limit the oldest rows go cold before alacritty would drop them.
        let full = self.history_cap >= self.cold.limit()
            && self.term.grid().history_size() >= self.history_cap;
        if self.repaint.check(&mut self.term, self.cold.pushed(), full) {
            set_history(&mut self.term, self.history_cap);
            self.normal_history = self.term.grid().history_size();
        }
    }

    /// The history rows removed or cut since the last call, because a repaint after a width
    /// change wrote their text again (T-0446). A client that holds those rows needs a new
    /// snapshot.
    pub fn take_removed(&mut self) -> usize {
        self.repaint.take_removed()
    }

    /// Parses output in pieces that each push fewer rows into the history than alacritty has
    /// room for, so the oldest go cold before alacritty would drop them.
    fn advance(&mut self, data: &[u8]) {
        let joined: Vec<u8>;
        let mut data = match self.bound.take_held() {
            Some(mut held) => {
                held.extend_from_slice(data);
                joined = held;
                &joined[..]
            }
            None => data,
        };
        if self.cold.is_empty() && self.cold.limit() <= self.hot_rows {
            self.parser.advance(&mut self.term, data);
            return;
        }
        while !data.is_empty() {
            // At the full limit, a dropped row is one the limit drops anyway.
            let budget = if self.history_cap < self.cold.limit() {
                self.history_cap.saturating_sub(self.normal_history)
            } else {
                usize::MAX
            };
            let (columns, lines) = (self.term.columns(), self.term.screen_lines());
            let piece = self.bound.piece(data, budget, columns, lines);
            let (now, rest) = data.split_at(piece.len);
            // One sequence, such as a long repeat, can push more rows than the budget.
            let raised = piece.rows > budget;
            if raised {
                set_history(
                    &mut self.term,
                    self.normal_history.saturating_add(piece.rows),
                );
            }
            self.parser.advance(&mut self.term, now);
            self.after_piece(piece.clears);
            if raised {
                // Under the cap now: settle moved the rows over it to the cold store.
                set_history(&mut self.term, self.history_cap);
            }
            if piece.holds_rest {
                self.bound.hold(rest);
                return;
            }
            data = rest;
        }
    }

    fn after_piece(&mut self, clears: bool) {
        // The normal buffer does not change behind the alternate screen: a piece ends before a
        // switch.
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        let history = self.term.grid().history_size();
        // A sequence that may clear the history did, when it left none.
        if clears && history == 0 {
            self.cold.clear();
        }
        self.normal_history = if history >= self.hot_rows.saturating_add(MOVE_BATCH) {
            let keep = self.cold.limit();
            let cap = history_cap(keep, self.term.screen_lines(), self.hot_rows);
            let (hot, live) = settle(&mut self.term, &mut self.cold, self.hot_rows, cap, keep);
            self.history_cap = live;
            hot
        } else {
            history
        };
    }

    /// The history keeps the same memory at the new width, as the dashboard's does.
    pub fn resize(&mut self, cols: u16, rows: u16) {
        let size = Size::new(cols, rows);
        let limit = scrollback_lines(cols);
        let cap = history_cap(limit, size.lines, self.hot_rows);
        let all_hot = limit <= self.hot_rows && self.cold.limit() <= self.hot_rows;
        let (old_columns, new_columns) = (self.term.columns(), size.columns);
        if all_hot && self.cold.is_empty() {
            self.term.resize(size);
            set_history(&mut self.term, cap);
            self.cold.set_limit(limit);
            self.history_cap = cap;
            self.arm_repaint(old_columns != new_columns);
            return;
        }
        // The rows that the limits before and after both keep.
        let keep = self.cold.limit().min(limit);
        // Room for every row the reflow makes, so none is dropped before it goes cold.
        let growth = old_columns.div_ceil(new_columns) + 1;
        let room = (self.history_cap + self.term.screen_lines()) * growth + size.lines;
        set_history(&mut self.term, room);
        self.term.resize(size);
        if old_columns != new_columns {
            reflow_cold(&mut self.cold, cols);
        }
        self.cold.set_limit(limit);
        let (cold, hot_rows) = (&mut self.cold, self.hot_rows);
        let (hot, live) = with_normal(&mut self.term, |term| {
            settle(term, cold, hot_rows, cap, keep)
        });
        self.normal_history = hot;
        self.history_cap = live;
        self.arm_repaint(old_columns != new_columns);
    }

    /// A program paints again after a width change. A change of rows only repeats nothing, and
    /// moves rows between the history and the screen: the count of rows is off.
    fn arm_repaint(&mut self, width_changed: bool) {
        if width_changed {
            self.repaint.arm(&self.term, self.cold.pushed());
        } else {
            self.repaint.disarm();
        }
    }

    pub fn size(&self) -> (u16, u16) {
        let cols = self.term.columns().min(usize::from(u16::MAX)) as u16;
        let rows = self.term.screen_lines().min(usize::from(u16::MAX)) as u16;
        (cols, rows)
    }

    /// True inside a frame that a program draws at once (mode 2026). A snapshot then waits for
    /// the frame to end, up to a limit, so it never shows half a frame.
    pub fn in_sync_frame(&self) -> bool {
        self.sync.open
    }

    /// The screen and the lines above it, as escape sequences for a terminal that was just reset.
    pub fn snapshot(&mut self) -> Vec<u8> {
        serialize(&mut self.term, &self.cold, None)
    }

    /// Like `snapshot`, with only the newest `max_history` rows above the screen.
    pub fn snapshot_tail(&mut self, max_history: usize) -> Vec<u8> {
        serialize(&mut self.term, &self.cold, Some(max_history))
    }

    /// The last lines of the screen and the history above it, as plain text, without the empty
    /// rows under the last output.
    pub fn last_lines(&self, max: usize) -> String {
        if let Some(all) = self.all_as_cells(max) {
            return all.last_lines(max);
        }
        let grid = self.term.grid();
        last_range(grid, max)
            .map(|row| row_text(grid, row))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// The last grid rows, each as runs of cells with the same style. A wrapped line stays one
    /// row per grid row, so a client draws the same grid. Unlike `last_lines`, a row that only
    /// has a background is not empty. The alternate screen gives its bottom rows, empty ones too,
    /// so the footer of a full-screen program stays last.
    pub fn last_rows(&self, max: usize) -> Vec<Vec<Run>> {
        self.last_rows_cursor(max).0
    }

    /// `last_rows`, and the index of the row that holds the cursor. None when the cursor is under
    /// the rows read, or above them.
    pub fn last_rows_cursor(&self, max: usize) -> (Vec<Vec<Run>>, Option<usize>) {
        // The copy writes the cursor where the live screen has it (`write_grid`).
        if let Some(all) = self.all_as_cells(max) {
            return all.last_rows_cursor(max);
        }
        let grid = self.term.grid();
        let at = grid.cursor.point.line.0;
        let rows = if self.alt_screen() {
            bottom_range(grid, max)
        } else {
            range_to(grid, shown_end(grid), max)
        };
        let cursor = rows.clone().position(|row| row == at);
        let lines: Vec<Vec<Run>> = rows
            .map(|row| {
                let mut line = Vec::new();
                push_runs(&mut line, grid, row);
                line
            })
            .collect();
        (lines, cursor)
    }

    /// The alternate screen is on: a full-screen program draws there.
    pub fn alt_screen(&self) -> bool {
        self.term.mode().contains(TermMode::ALT_SCREEN)
    }

    /// The terminal shows its cursor (no `ESC[?25l` in force).
    pub fn cursor_shown(&self) -> bool {
        self.term.mode().contains(TermMode::SHOW_CURSOR)
    }

    /// A copy that keeps the whole history as cells, when the last `max` lines reach into the
    /// cold rows: those are snapshot bytes, and only a screen reads them.
    fn all_as_cells(&self, max: usize) -> Option<Screen> {
        let grid = self.term.grid();
        let normal = !self.term.mode().contains(TermMode::ALT_SCREEN);
        if !normal || self.cold.shown(grid.history_size(), None) == 0 || self.hot_holds(max) {
            return None;
        }
        let (cols, rows) = self.size();
        let mut all = Screen::with_hot_rows(cols, rows, usize::MAX);
        all.write(&normal_bytes(grid, &self.cold));
        Some(all)
    }

    /// The hot rows and the screen hold the last `max` lines, as `last_lines` counts them.
    pub(crate) fn hot_holds(&self, max: usize) -> bool {
        let grid = self.term.grid();
        let rows = text_end(grid) - grid.topmost_line().0;
        usize::try_from(rows).is_ok_and(|rows| rows >= max)
    }

    #[cfg(test)]
    pub(crate) fn cold_rows(&self) -> usize {
        self.cold.len()
    }

    #[cfg(test)]
    pub(crate) fn hot_history(&self) -> usize {
        self.term.grid().history_size()
    }
}

/// The last `max` rows that end at the last one with text.
fn last_range(grid: &Grid<Cell>, max: usize) -> std::ops::Range<i32> {
    range_to(grid, text_end(grid), max)
}

/// The last `max` rows before `end`.
fn range_to(grid: &Grid<Cell>, end: i32, max: usize) -> std::ops::Range<i32> {
    let start = end
        .saturating_sub(i32::try_from(max).unwrap_or(i32::MAX))
        .max(grid.topmost_line().0);
    start..end
}

/// The bottom `max` rows of the screen, without the history.
fn bottom_range(grid: &Grid<Cell>, max: usize) -> std::ops::Range<i32> {
    let end = i32::try_from(grid.screen_lines()).unwrap_or(i32::MAX);
    let start = end
        .saturating_sub(i32::try_from(max).unwrap_or(i32::MAX))
        .max(0);
    start..end
}

/// The row under the last one that shows something: text, or a background as `content_end`
/// counts it. Only `last_rows` uses it, so `last_lines` keeps its text.
fn shown_end(grid: &Grid<Cell>) -> i32 {
    let top = grid.topmost_line().0;
    let mut end = grid.bottommost_line().0 + 1;
    while end > top && content_end(grid, end - 1) == 0 {
        end -= 1;
    }
    end
}

/// The row under the last one with text.
fn text_end(grid: &Grid<Cell>) -> i32 {
    let top = grid.topmost_line().0;
    let mut end = grid.bottommost_line().0 + 1;
    while end > top && row_text(grid, end - 1).is_empty() {
        end -= 1;
    }
    end
}

fn row_text(grid: &Grid<Cell>, row: i32) -> String {
    let cells = &grid[Line(row)];
    let mut text = String::new();
    for column in 0..grid.columns() {
        let cell = &cells[Column(column)];
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        text.push(cell.c);
        text.extend(cell.zerowidth().unwrap_or_default());
    }
    text.trim_end().to_string()
}

/// The history alacritty keeps: all of it when it fits in the hot rows and the room for one
/// piece of output, else that.
fn history_cap(limit: usize, lines: usize, hot_rows: usize) -> usize {
    limit.min(hot_rows.saturating_add(2 * lines + 256))
}

/// Wraps the cold rows again at a new width, as a terminal that gets them again does.
fn reflow_cold(cold: &mut ColdRows, cols: u16) {
    if cold.is_empty() {
        // The hot rows start a new sequence of rows at the new width.
        cold.clear();
        return;
    }
    // `settle` moves no part of a line: the text ends with a line end.
    let text = cold.take_text();
    // Every row takes one byte of the text at least.
    let config = history_config(text.len() + 1);
    let mut term = Term::new(config, &Size::new(cols, 1), VoidListener);
    type_lines(&mut term, &mut Processor::<Unbuffered>::new(), &text);
    let grid = term.grid();
    cold.push_rows(grid, grid.topmost_line().0..0);
}

/// The grid size alacritty asks for.
struct Size {
    columns: usize,
    lines: usize,
}

impl Size {
    fn new(cols: u16, rows: u16) -> Size {
        Size {
            columns: usize::from(cols.max(1)),
            lines: usize::from(rows.max(1)),
        }
    }
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.lines
    }

    fn screen_lines(&self) -> usize {
        self.lines
    }

    fn columns(&self) -> usize {
        self.columns
    }
}

/// vte holds back the output of a synchronized frame until it ends; xterm.js parses it at once
/// and only delays drawing. The daemon's screen must be like xterm's, so nothing is held back.
#[derive(Default)]
struct Unbuffered;

impl Timeout for Unbuffered {
    fn set_timeout(&mut self, _duration: Duration) {}

    fn clear_timeout(&mut self) {}

    fn pending_timeout(&self) -> bool {
        false
    }
}

const SOFT_RESET: &[u8] = b"\x1b[!p";
/// Cursor shown, insert off, autowrap on, cursor and keypad keys normal, a plain pen.
const SOFT_RESET_PARTS: &[u8] = b"\x1b[?25h\x1b[4l\x1b[?7h\x1b[?1l\x1b>\x1b[0m";

fn find(bytes: &[u8], needle: &[u8]) -> Option<usize> {
    memchr::memmem::find(bytes, needle)
}

const BEGIN_SYNC: &[u8] = b"\x1b[?2026h";
const END_SYNC: &[u8] = b"\x1b[?2026l";

/// Follows the begin and end of synchronized frames, also when a sequence is cut between reads.
#[derive(Default)]
struct SyncFrame {
    open: bool,
    tail: Vec<u8>,
}

impl SyncFrame {
    // Every marker starts with ESC, which plain output rarely has: only those places are looked at.
    fn scan(&mut self, data: &[u8]) {
        let marker_at = |bytes: &[u8], at: usize| {
            let rest = &bytes[at..];
            if rest.starts_with(BEGIN_SYNC) {
                Some(true)
            } else if rest.starts_with(END_SYNC) {
                Some(false)
            } else {
                None
            }
        };
        let last = memchr::memrchr_iter(0x1b, data).find_map(|at| marker_at(data, at));
        let keep = BEGIN_SYNC.len() - 1;
        let found = last.or_else(|| {
            // A marker cut between two writes starts in the tail.
            let mut joined = self.tail.clone();
            let tail_len = joined.len();
            joined.extend_from_slice(&data[..data.len().min(keep)]);
            (0..tail_len).rev().find_map(|at| marker_at(&joined, at))
        });
        if let Some(open) = found {
            self.open = open;
        }
        let mut tail = std::mem::take(&mut self.tail);
        tail.extend_from_slice(&data[data.len().saturating_sub(keep)..]);
        self.tail = tail.split_off(tail.len().saturating_sub(keep));
    }
}

#[cfg(test)]
#[path = "screen_tests.rs"]
mod tests;
