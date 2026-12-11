//! What the cells of a screen draw (docs/plan-mit-license.md 6.2.6): runs of text, background
//! rects and the rects of block elements, from the copy of the screen the last sync made. It
//! needs no window, so the golden table T-P1 checks it as it is.

use std::borrow::Borrow;
use std::collections::HashMap;
use std::ops::RangeInclusive;

use alacritty_terminal::index::Point;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::vte::ansi::{Color, NamedColor};
use gpui::{FontWeight, Hsla, StrikethroughStyle, UnderlineStyle, px};
use theme::Theme;

use super::colors::convert;
use super::contrast::with_minimum_contrast;
use super::model::IndexedCell;

#[path = "cell_blocks.rs"]
mod cell_blocks;

use cell_blocks::{Blocks, Part, block_parts};

/// The minimum APCA contrast of terminal text.
pub const MINIMUM_CONTRAST: f32 = 45.;
/// Dim text keeps this much of its alpha.
const DIM_ALPHA: f32 = 0.7;
/// A block element is drawn on a grid of this many parts per cell.
pub const BLOCK_COLUMNS: usize = 8;
pub const BLOCK_LINES: usize = 24;

/// How the text of a run looks.
#[derive(Clone, Debug, PartialEq)]
pub struct CellStyle {
    pub color: Hsla,
    pub weight: FontWeight,
    pub italic: bool,
    pub underline: Option<UnderlineStyle>,
    pub strikethrough: Option<StrikethroughStyle>,
}

/// Neighbouring cells of one line drawn as one piece of text. `line` is the shown row.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRun {
    pub line: usize,
    pub column: usize,
    pub text: String,
    /// The cells it covers, a wide character counting once.
    pub cells: usize,
    pub style: CellStyle,
}

/// A run of cells of one line with the same background.
#[derive(Clone, Debug, PartialEq)]
pub struct BackgroundRect {
    pub line: usize,
    pub column: usize,
    pub cells: usize,
    pub color: Hsla,
}

/// A rect of block elements, in parts of a cell: `BLOCK_COLUMNS` across and `BLOCK_LINES` down.
#[derive(Clone, Debug, PartialEq)]
pub struct BlockRect {
    pub line: usize,
    pub column: usize,
    pub columns: usize,
    pub lines: usize,
    pub color: Hsla,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CellLayout {
    pub runs: Vec<TextRun>,
    pub rects: Vec<BackgroundRect>,
    pub blocks: Vec<BlockRect>,
}

/// The layout of one shown row, at line 0, so a frame can keep it when the row moves. Its block
/// rects are not joined yet: blocks of rows below each other join too.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RowLayout {
    pub runs: Vec<TextRun>,
    pub rects: Vec<BackgroundRect>,
    pub blocks: Vec<BlockRect>,
}

/// The contrast result of each (text, background) pair. The search is slow and most cells share
/// a few pairs; a result holds for as long as its theme.
pub type ContrastMemo = HashMap<(Hsla, Hsla), Hsla>;

/// Lays out `cells` (grid points, `display_offset` lines scrolled up) in `theme`. The cells of
/// `hovered`, the link under the pointer, take the hover colour and an underline.
pub fn layout(
    cells: &[IndexedCell],
    display_offset: usize,
    theme: &Theme,
    hovered: Option<&RangeInclusive<Point>>,
    minimum_contrast: f32,
) -> CellLayout {
    let style = RowStyle {
        theme,
        hovered,
        minimum_contrast,
    };
    let mut fixed = ContrastMemo::new();
    let mut after_extras = false;
    let rows = shown_rows(cells, display_offset).map(|(line, row)| {
        let (laid, extras) = layout_row(row, &style, &mut fixed, after_extras);
        after_extras = extras;
        (line, laid)
    });
    place(rows)
}

/// The cells of each shown row and its line, top first. Rows above the screen are left out.
pub fn shown_rows(
    cells: &[IndexedCell],
    display_offset: usize,
) -> impl Iterator<Item = (usize, &[IndexedCell])> {
    cells
        .chunk_by(|one, next| one.point.line == next.point.line)
        .filter_map(move |row| {
            let line = row.first()?.point.line.0 + display_offset as i32;
            Some((usize::try_from(line).ok()?, row))
        })
}

/// The rows at their lines, as one layout: block rects join across rows as they come.
pub fn place<R: Borrow<RowLayout>>(rows: impl IntoIterator<Item = (usize, R)>) -> CellLayout {
    let mut out = CellLayout::default();
    let mut blocks = Blocks::default();
    for (line, row) in rows {
        let row: &RowLayout = row.borrow();
        for run in &row.runs {
            out.runs.push(TextRun {
                line,
                ..run.clone()
            });
        }
        for rect in &row.rects {
            out.rects.push(BackgroundRect {
                line,
                ..rect.clone()
            });
        }
        for block in &row.blocks {
            let at = BlockRect {
                line: line * BLOCK_LINES + block.line,
                ..block.clone()
            };
            blocks.push(&mut out.blocks, at);
        }
    }
    out
}

/// What a row's look depends on beside its cells.
pub struct RowStyle<'a> {
    pub theme: &'a Theme,
    pub hovered: Option<&'a RangeInclusive<Point>>,
    pub minimum_contrast: f32,
}

/// Lays out the cells of one row at line 0. `after_extras`: the cell before the row had
/// zero-width characters. Gives the same for the row's last cell.
pub fn layout_row(
    cells: &[IndexedCell],
    style: &RowStyle,
    fixed: &mut ContrastMemo,
    mut after_extras: bool,
) -> (RowLayout, bool) {
    let theme = style.theme;
    let mut out = RowLayout::default();
    let mut open_run = false;
    for indexed in cells {
        let cell = &indexed.cell;
        let column = indexed.point.column.0;
        let (mut fg, mut bg) = (cell.fg, cell.bg);
        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut fg, &mut bg);
        }
        let default_bg = bg == Color::Named(NamedColor::Background);
        let bg_colour = convert(&bg, theme);
        if !default_bg {
            push_rect(&mut out.rects, 0, column, bg_colour);
        }
        let had_extras = after_extras;
        after_extras = cell.zerowidth().is_some_and(|extras| !extras.is_empty());
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        if let Some(parts) = block_parts(cell.c) {
            let mut colour = convert(&fg, theme);
            if cell.flags.intersects(Flags::DIM) {
                colour.a *= DIM_ALPHA;
            }
            push_parts(&mut out.blocks, &parts, column, colour);
            open_run = false;
            continue;
        }
        let link = cell.hyperlink().is_some();
        let blank = cell.c == ' '
            && default_bg
            && !link
            && !cell
                .flags
                .intersects(Flags::ALL_UNDERLINES | Flags::INVERSE | Flags::STRIKEOUT);
        if blank || (cell.c == ' ' && had_extras) {
            open_run = false;
            continue;
        }
        let hover = style
            .hovered
            .is_some_and(|range| range.contains(&indexed.point));
        let look = cell_style(cell, fg, bg_colour, link, hover, style, fixed);
        if open_run
            && let Some(run) = out.runs.last_mut()
            && run.column + run.cells == column
            && run.style == look
        {
            run.text.push(cell.c);
            if let Some(extras) = cell.zerowidth() {
                run.text.extend(extras);
            }
            run.cells += 1;
            continue;
        }
        let mut text = String::from(cell.c);
        if let Some(extras) = cell.zerowidth() {
            text.extend(extras);
        }
        out.runs.push(TextRun {
            line: 0,
            column,
            text,
            cells: 1,
            style: look,
        });
        open_run = true;
    }
    (out, after_extras)
}

fn push_parts(blocks: &mut Vec<BlockRect>, parts: &[Part], column: usize, colour: Hsla) {
    for part in parts {
        let mut color = colour;
        color.a *= part.alpha;
        blocks.push(BlockRect {
            line: part.top,
            column: column * BLOCK_COLUMNS + part.left,
            columns: part.width,
            lines: part.height,
            color,
        });
    }
}

fn push_rect(rects: &mut Vec<BackgroundRect>, line: usize, column: usize, color: Hsla) {
    if let Some(last) = rects.last_mut()
        && last.line == line
        && last.column + last.cells == column
        && last.color == color
    {
        last.cells += 1;
        return;
    }
    rects.push(BackgroundRect {
        line,
        column,
        cells: 1,
        color,
    });
}

fn cell_style(
    cell: &alacritty_terminal::term::cell::Cell,
    fg: Color,
    background: Hsla,
    link: bool,
    hover: bool,
    style: &RowStyle,
    fixed: &mut ContrastMemo,
) -> CellStyle {
    let (theme, minimum_contrast) = (style.theme, style.minimum_contrast);
    let mut color = convert(&fg, theme);
    let chosen_by_app = matches!(fg, Color::Spec(_) | Color::Indexed(16..=255));
    if !chosen_by_app && !decorative(cell.c) {
        color = *fixed
            .entry((color, background))
            .or_insert_with(|| with_minimum_contrast(color, background, minimum_contrast));
    }
    if cell.flags.intersects(Flags::DIM) {
        color.a *= DIM_ALPHA;
    }
    if hover {
        color = theme.colors().link_text_hover;
    }
    let flags = cell.flags;
    // A double underline draws none, as the old view did.
    let underlined = link
        || hover
        || flags.intersects(
            Flags::UNDERLINE | Flags::UNDERCURL | Flags::DOTTED_UNDERLINE | Flags::DASHED_UNDERLINE,
        );
    let underline = underlined.then(|| UnderlineStyle {
        thickness: px(1.),
        color: Some(color),
        wavy: flags.contains(Flags::UNDERCURL) && !link && !hover,
    });
    let strikethrough = flags
        .contains(Flags::STRIKEOUT)
        .then(|| StrikethroughStyle {
            thickness: px(1.),
            color: Some(color),
        });
    CellStyle {
        color,
        weight: if flags.intersects(Flags::BOLD) {
            FontWeight::BOLD
        } else {
            FontWeight::NORMAL
        },
        italic: flags.intersects(Flags::ITALIC),
        underline,
        strikethrough,
    }
}

/// Lines, blocks, shapes and Powerline glyphs keep their colour: a fix of the contrast would
/// break the shapes they make together.
fn decorative(c: char) -> bool {
    matches!(
        u32::from(c),
        0x2500..=0x257F
            | 0x2580..=0x259F
            | 0x25A0..=0x25FF
            | 0x1FB00..=0x1FB3B
            | 0xE0B0..=0xE0BF
            | 0xE0C0..=0xE0CA
            | 0xE0CC..=0xE0D1
            | 0xE0D2..=0xE0D7
    )
}
