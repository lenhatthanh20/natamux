//! One row of the history as a snapshot writes it: its characters, with an SGR sequence where
//! the style changes.

use std::fmt::Write;

use alacritty_terminal::grid::{Dimensions, Grid};
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags};
use alacritty_terminal::vte::ansi::{Color, NamedColor};

/// What the rows written so far leave for the next one: the pen, and a wrap still to happen.
#[derive(Clone, Copy, Default)]
pub(crate) struct RowState {
    pub(crate) pen: Style,
    pub(crate) pending_wrap: bool,
}

/// Writes one row as a snapshot does after rows that left `state`; `more` when rows follow it.
/// Returns the column the writing ended at.
pub(crate) fn write_row(
    out: &mut String,
    grid: &Grid<Cell>,
    row: i32,
    state: &mut RowState,
    more: bool,
) -> usize {
    let wrapped = ends_wrapped(grid, row);
    let end = row_end(grid, row);
    let mut at = end;
    if state.pending_wrap && end == 0 {
        // The rest of a wrapped line that is empty: one blank makes the terminal wrap. A plain
        // one: in the pen of the row before, it would show as a coloured cell.
        if state.pen != Style::default() {
            out.push_str("\x1b[0m");
            state.pen = Style::default();
        }
        out.push(' ');
        at = 1;
    }
    write_cells(out, grid, row, end, &mut state.pen);
    state.pending_wrap = wrapped;
    if more && !wrapped {
        // A new row at the bottom takes the background of the pen.
        if state.pen != Style::default() {
            out.push_str("\x1b[0m");
            state.pen = Style::default();
        }
        out.push_str("\r\n");
    }
    at
}

/// The cells of a row up to `end`, with an SGR sequence where the style changes from `pen`.
fn write_cells(out: &mut String, grid: &Grid<Cell>, row: i32, end: usize, pen: &mut Style) {
    let cells = &grid[Line(row)];
    for column in 0..end {
        let cell = &cells[Column(column)];
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        let style = Style::of(cell);
        if style != *pen {
            write_sgr(out, &style);
            *pen = style;
        }
        out.push(match cell.c {
            // alacritty keeps a tab in the cell it started at; written, it would move the cursor.
            '\0' | '\t' => ' ',
            c => c,
        });
        out.extend(cell.zerowidth().unwrap_or_default());
    }
}

/// How much of a row is written: a wrapped row whole, so the terminal wraps at the same place;
/// any other up to its last cell that shows something.
pub(crate) fn row_end(grid: &Grid<Cell>, row: i32) -> usize {
    if ends_wrapped(grid, row) {
        grid.columns()
    } else {
        content_end(grid, row)
    }
}

/// The line of the row goes on in the next row.
pub(crate) fn ends_wrapped(grid: &Grid<Cell>, row: i32) -> bool {
    grid[Line(row)][Column(grid.columns() - 1)]
        .flags
        .contains(Flags::WRAPLINE)
}

/// The columns up to the last cell that is not empty as alacritty counts it. Its reflow drops the
/// empty cells at the end of a line and keeps the others, so a row written up to here wraps again
/// at another width as alacritty wraps it.
pub(crate) fn content_end(grid: &Grid<Cell>, row: i32) -> usize {
    let cells = &grid[Line(row)];
    let shown = Flags::INVERSE
        | Flags::ALL_UNDERLINES
        | Flags::STRIKEOUT
        | Flags::WIDE_CHAR_SPACER
        | Flags::LEADING_WIDE_CHAR_SPACER;
    let blank = |cell: &Cell| {
        matches!(cell.c, ' ' | '\t' | '\0')
            && cell.fg == Color::Named(NamedColor::Foreground)
            && cell.bg == Color::Named(NamedColor::Background)
            && !cell.flags.intersects(shown)
            && cell.zerowidth().unwrap_or_default().is_empty()
    };
    (0..grid.columns())
        .rev()
        .find(|column| !blank(&cells[Column(*column)]))
        .map_or(0, |column| column + 1)
}

/// What SGR sets for a cell.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Style {
    fg: Color,
    bg: Color,
    flags: Flags,
    underline: Option<Color>,
}

impl Default for Style {
    fn default() -> Style {
        Style {
            fg: Color::Named(NamedColor::Foreground),
            bg: Color::Named(NamedColor::Background),
            flags: Flags::empty(),
            underline: None,
        }
    }
}

impl Style {
    pub(crate) fn of(cell: &Cell) -> Style {
        let shown = Flags::BOLD
            | Flags::DIM
            | Flags::ITALIC
            | Flags::ALL_UNDERLINES
            | Flags::INVERSE
            | Flags::HIDDEN
            | Flags::STRIKEOUT;
        Style {
            fg: cell.fg,
            bg: cell.bg,
            flags: cell.flags & shown,
            underline: cell.underline_color(),
        }
    }
}

/// Writes the SGR sequence that sets `style` from a reset pen. Into the snapshot itself: a
/// snapshot of a coloured screen has one per change of style.
pub(crate) fn write_sgr(out: &mut String, style: &Style) {
    out.push_str("\x1b[0");
    let flags = [
        (Flags::BOLD, "1"),
        (Flags::DIM, "2"),
        (Flags::ITALIC, "3"),
        (Flags::UNDERLINE, "4"),
        (Flags::DOUBLE_UNDERLINE, "4:2"),
        (Flags::UNDERCURL, "4:3"),
        (Flags::DOTTED_UNDERLINE, "4:4"),
        (Flags::DASHED_UNDERLINE, "4:5"),
        (Flags::INVERSE, "7"),
        (Flags::HIDDEN, "8"),
        (Flags::STRIKEOUT, "9"),
    ];
    for (flag, code) in flags {
        if style.flags.contains(flag) {
            out.push(';');
            out.push_str(code);
        }
    }
    write_color(out, style.fg, 30, 90, 38);
    write_color(out, style.bg, 40, 100, 48);
    if let Some(underline) = style.underline {
        write_color(out, underline, 0, 0, 58);
    }
    out.push('m');
}

/// The SGR codes of a colour: 16 colours as `base + n` and `bright + n` (xterm keeps them apart
/// from the same 256-colour index), the 256 colours as `extended;5;n`, true colour as
/// `extended;2;r;g;b`. A default colour adds nothing.
fn write_color(out: &mut String, color: Color, base: u16, bright: u16, extended: u16) {
    let _ = match color {
        Color::Named(named) => {
            let index = named as u16;
            match index {
                0..=7 if base > 0 => write!(out, ";{}", base + index),
                8..=15 if bright > 0 => write!(out, ";{}", bright + index - 8),
                0..=15 => write!(out, ";{extended};5;{index}"),
                _ => Ok(()),
            }
        }
        Color::Indexed(index) => write!(out, ";{extended};5;{index}"),
        Color::Spec(rgb) => write!(out, ";{extended};2;{};{};{}", rgb.r, rgb.g, rgb.b),
    };
}

/// A colour of a run, for a client that draws the rows itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RunColor {
    /// The terminal's own foreground or background.
    #[default]
    Default,
    /// 0-15 the named colours, 16-255 the xterm table.
    Indexed(u8),
    Rgb(u8, u8, u8),
}

impl RunColor {
    fn of(color: Color) -> RunColor {
        match color {
            // The other names (foreground, background, cursor, dim) are no colour SGR sets.
            Color::Named(named) => u8::try_from(named as u16)
                .ok()
                .filter(|index| *index < 16)
                .map_or(RunColor::Default, RunColor::Indexed),
            Color::Indexed(index) => RunColor::Indexed(index),
            Color::Spec(rgb) => RunColor::Rgb(rgb.r, rgb.g, rgb.b),
        }
    }
}

/// What a run of cells looks like. Every kind of underline is one underline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunStyle {
    pub fg: RunColor,
    pub bg: RunColor,
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub inverse: bool,
}

impl RunStyle {
    fn of(cell: &Cell) -> RunStyle {
        let has = |flag: Flags| cell.flags.intersects(flag);
        RunStyle {
            fg: RunColor::of(cell.fg),
            bg: RunColor::of(cell.bg),
            bold: has(Flags::BOLD),
            dim: has(Flags::DIM),
            italic: has(Flags::ITALIC),
            underline: has(Flags::ALL_UNDERLINES),
            strike: has(Flags::STRIKEOUT),
            inverse: has(Flags::INVERSE),
        }
    }
}

/// Cells next to each other with the same style; a wide cell is alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub style: RunStyle,
    /// The grid columns of the run: a wide character takes 2, a zero-width mark none.
    pub cols: usize,
}

/// Adds the cells of a row to `line` as runs: a wrapped row whole, any other up to its last cell
/// that shows something.
pub(crate) fn push_runs(line: &mut Vec<Run>, grid: &Grid<Cell>, row: i32) {
    let cells = &grid[Line(row)];
    let mut after_wide = false;
    for column in 0..row_end(grid, row) {
        let cell = &cells[Column(column)];
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        let style = RunStyle::of(cell);
        // A wide cell is a run of its own, so a client can give it a box of 2 cells: the font that
        // draws it may not be 2 cells wide.
        let wide = cell.flags.contains(Flags::WIDE_CHAR);
        if wide || after_wide || line.last().map(|run| run.style) != Some(style) {
            line.push(Run {
                text: String::new(),
                style,
                cols: 0,
            });
        }
        let Some(run) = line.last_mut() else {
            continue;
        };
        after_wide = wide;
        run.cols += if wide { 2 } else { 1 };
        let hidden = cell.flags.contains(Flags::HIDDEN);
        run.text.push(match cell.c {
            '\0' | '\t' => ' ',
            _ if hidden => ' ',
            c => c,
        });
        if !hidden {
            run.text.extend(cell.zerowidth().unwrap_or_default());
        }
    }
}
