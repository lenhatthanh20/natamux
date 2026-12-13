//! Removes the history text that a repaint after a width change repeats (T-0446). A program such
//! as Claude Code's classic renderer moves the cursor home at every new width and prints the
//! newest part of its transcript again, from a point above the old screen. The rows it printed
//! before for that part are in the history by then, where no program can erase them, so the same
//! text showed two or three times.
//!
//! The rule: after a width change, once the output moved the cursor home, the rows from the old
//! screen's top on are the repaint. It holds the first text of the old screen at some offset
//! (the anchor), and the text before the anchor is the part it painted again. When the history
//! ends with exactly that text, that text leaves the history. Text is compared without
//! whitespace and box-drawing characters, as each width wraps and rules it in its own way.

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::{Dimensions, Grid};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::term::{Term, TermMode};

use crate::settle::set_history;

/// Characters of the old screen that the repaint must hold. Fewer could be there by chance.
const ANCHOR_CHARS: usize = 16;
/// A repaint comes right after the resize. Later output is the program's own.
const WINDOW_BYTES: usize = 256 * 1024;
const HOMES: [&[u8]; 2] = [b"\x1b[H", b"\x1b[1;1H"];
/// The history is cleared: the rows the count was made of are gone.
const CLEARS: [&[u8]; 2] = [b"\x1b[3J", b"\x1bc"];
/// The longest marker, less one byte: what a write can leave of a marker for the next one.
const TAIL: usize = 5;

#[derive(Default)]
pub(crate) struct Repaint {
    armed: Option<Armed>,
    /// Rows removed and not reported yet.
    removed: usize,
}

/// The state from a width change until its repaint is found, or cannot come any more.
struct Armed {
    /// Hot history rows right after the resize. A repaint writes the rows from here on.
    base: usize,
    /// The rows that had ever gone cold by then: each one since moves `base` up by one.
    cold: usize,
    /// The first text of the screen right after the resize.
    anchor: String,
    /// The output since the resize moved the cursor home.
    home: bool,
    /// Bytes of output since the resize.
    bytes: usize,
    /// The last bytes of the output so far: a marker cut between two writes starts here.
    tail: Vec<u8>,
}

impl Armed {
    fn holds(&self, data: &[u8], marker: &[u8]) -> bool {
        if memchr::memmem::find(data, marker).is_some() {
            return true;
        }
        let mut joined = self.tail.clone();
        joined.extend_from_slice(&data[..data.len().min(marker.len() - 1)]);
        memchr::memmem::find(&joined, marker).is_some()
    }

    /// False when no repaint can follow this output.
    fn scan(&mut self, data: &[u8]) -> bool {
        self.bytes = self.bytes.saturating_add(data.len());
        if self.bytes > WINDOW_BYTES || CLEARS.iter().any(|marker| self.holds(data, marker)) {
            return false;
        }
        self.home = self.home || HOMES.iter().any(|marker| self.holds(data, marker));
        let mut tail = std::mem::take(&mut self.tail);
        tail.extend_from_slice(&data[data.len().saturating_sub(TAIL)..]);
        self.tail = tail.split_off(tail.len().saturating_sub(TAIL));
        true
    }
}

impl Repaint {
    /// The width changed. Waits for a repaint when the normal screen is in front and holds
    /// enough text to know it again. `cold`: the rows that ever went cold.
    pub(crate) fn arm(&mut self, term: &Term<VoidListener>, cold: usize) {
        self.armed = None;
        if term.mode().contains(TermMode::ALT_SCREEN) {
            return;
        }
        let grid = term.grid();
        let mut text = String::new();
        for row in 0..=grid.bottommost_line().0 {
            push_text(&mut text, grid, row);
            if text.chars().count() >= ANCHOR_CHARS {
                self.armed = Some(Armed {
                    base: grid.history_size(),
                    cold,
                    anchor: text.chars().take(ANCHOR_CHARS).collect(),
                    home: false,
                    bytes: 0,
                    tail: Vec::new(),
                });
                return;
            }
        }
    }

    pub(crate) fn disarm(&mut self) {
        self.armed = None;
    }

    /// The rows removed since the last call.
    pub(crate) fn take_removed(&mut self) -> usize {
        std::mem::take(&mut self.removed)
    }

    /// Output on its way to the parser.
    pub(crate) fn scan(&mut self, data: &[u8]) {
        if self.armed.as_mut().is_some_and(|armed| !armed.scan(data)) {
            self.armed = None;
        }
    }

    /// After the output was parsed: takes the text that the rows written since the resize repeat
    /// out of the history. True when it did; the history is shorter then, and the caller sets
    /// its capacity back. `cold`: the rows that ever went cold. `full`: alacritty's history is
    /// at its capacity and drops its oldest rows itself, so the count of rows is off.
    pub(crate) fn check(&mut self, term: &mut Term<VoidListener>, cold: usize, full: bool) -> bool {
        let Some(armed) = &self.armed else {
            return false;
        };
        // The first row of the repaint went cold, or the history was cleared.
        let base = armed
            .base
            .checked_sub(cold.wrapping_sub(armed.cold))
            .filter(|base| *base <= term.grid().history_size());
        let Some(mut base) = base.filter(|_| !full && !term.mode().contains(TermMode::ALT_SCREEN))
        else {
            self.armed = None;
            return false;
        };
        if !armed.home {
            return false;
        }
        let mut removed = 0;
        // Once more after each hit: a history that held the text twice loses both.
        while let Some(repeat) = repeated(term.grid(), base, &armed.anchor) {
            remove(term, base, &repeat);
            base -= repeat.rows;
            removed += repeat.rows + usize::from(repeat.keep > 0);
        }
        if removed > 0 {
            self.removed += removed;
            self.armed = None;
        }
        removed > 0
    }
}

fn line(row: usize) -> i32 {
    i32::try_from(row).unwrap_or(i32::MAX)
}

/// The characters of a cell that count as text: no whitespace, no empty cell, no spacer of a wide
/// character, and no box-drawing character (a rule is as long as the screen is wide).
fn shown(cell: &Cell) -> impl Iterator<Item = char> {
    let spacer = cell
        .flags
        .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER);
    std::iter::once(cell.c)
        .chain(cell.zerowidth().unwrap_or_default().iter().copied())
        .filter(move |c| {
            !spacer && !c.is_whitespace() && *c != '\0' && !('\u{2500}'..='\u{257f}').contains(c)
        })
}

fn push_text(out: &mut String, grid: &Grid<Cell>, row: i32) {
    let cells = &grid[Line(row)];
    for column in 0..grid.columns() {
        out.extend(shown(&cells[Column(column)]));
    }
}

/// The end of the history that a repaint wrote again.
struct Repeat {
    /// Whole rows, the newest of the history before hot row `base`.
    rows: usize,
    /// The characters that the row before them keeps: the text after them is repeated too. 0
    /// when that row is no part of the repeat.
    keep: usize,
}

/// The longest text that ends the history before hot row `base`, starts the rows from `base`
/// on, and has the anchor right after it there.
fn repeated(grid: &Grid<Cell>, base: usize, anchor: &str) -> Option<Repeat> {
    let top = grid.topmost_line().0;
    let first = top.saturating_add(line(base));
    let mut repaint = String::new();
    for row in first..=grid.bottommost_line().0 {
        push_text(&mut repaint, grid, row);
    }
    // Where the old screen's text may start in the repaint, the last place first. At 0 nothing
    // is repeated.
    let starts: Vec<usize> = repaint
        .rmatch_indices(anchor)
        .map(|(at, _)| at)
        .filter(|at| *at > 0)
        .collect();
    let longest = *starts.first()?;
    // The text of the rows before `base`, newest first, as far as a repeat can reach.
    let mut texts = Vec::new();
    let mut len = 0;
    for row in (top..first).rev() {
        if len >= longest {
            break;
        }
        let mut text = String::new();
        push_text(&mut text, grid, row);
        len += text.len();
        texts.push(text);
    }
    let history: String = texts.iter().rev().map(String::as_str).collect();
    let mut left = starts
        .into_iter()
        .find(|at| history.ends_with(&repaint[..*at]))?;
    for (rows, text) in texts.iter().enumerate() {
        if left == 0 {
            return Some(Repeat { rows, keep: 0 });
        }
        if text.len() > left {
            let keep = text.get(..text.len() - left)?.chars().count();
            return Some(Repeat { rows, keep });
        }
        left -= text.len();
    }
    Some(Repeat {
        rows: texts.len(),
        keep: 0,
    })
}

/// Takes a repeat out of the history before hot row `base`. The row before its whole rows
/// loses the text after the characters it keeps, and no longer wraps into the row after it. The
/// older rows move down over the whole rows, then the history gets shorter at its old end, as
/// in `settle`.
fn remove(term: &mut Term<VoidListener>, base: usize, repeat: &Repeat) {
    let grid = term.grid_mut();
    let history = grid.history_size();
    let (top, columns) = (grid.topmost_line().0, grid.columns());
    let (end, rows_down) = (top.saturating_add(line(base)), line(repeat.rows));
    let before = end - rows_down - 1;
    if before >= top {
        let row = &mut grid[Line(before)];
        if repeat.keep > 0 {
            let mut seen = 0;
            let mut cut = columns;
            for column in 0..columns {
                seen += shown(&row[Column(column)]).count();
                if seen > repeat.keep {
                    cut = column;
                    break;
                }
            }
            for column in cut..columns {
                row[Column(column)] = Cell::default();
            }
        } else {
            row[Column(columns - 1)].flags.remove(Flags::WRAPLINE);
        }
    }
    for to in (top + rows_down..end).rev() {
        let row = grid[Line(to - rows_down)].clone();
        grid[Line(to)] = row;
    }
    set_history(term, history.saturating_sub(repeat.rows));
}
