//! Block elements (U+2580 to U+259F and the sextants) as filled parts of a cell, and the join
//! of their rects across cells.

use std::collections::HashMap;

use super::{BLOCK_COLUMNS, BLOCK_LINES, BlockRect};

/// A filled part of a cell, in the parts of `BLOCK_COLUMNS` x `BLOCK_LINES`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Part {
    pub(super) left: usize,
    pub(super) top: usize,
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) alpha: f32,
}

fn part(left: usize, top: usize, width: usize, height: usize) -> Part {
    Part {
        left,
        top,
        width,
        height,
        alpha: 1.,
    }
}

/// The parts a block element fills, top row first, or None for any other character.
pub(super) fn block_parts(c: char) -> Option<Vec<Part>> {
    let code = u32::from(c);
    let (full_w, full_h) = (BLOCK_COLUMNS, BLOCK_LINES);
    let eighth_h = full_h / 8;
    let parts = match code {
        // Upper half.
        0x2580 => vec![part(0, 0, full_w, full_h / 2)],
        // Lower one eighth to seven eighths.
        0x2581..=0x2587 => {
            let height = (code - 0x2580) as usize * eighth_h;
            vec![part(0, full_h - height, full_w, height)]
        }
        0x2588 => vec![part(0, 0, full_w, full_h)],
        // Left seven eighths down to one eighth.
        0x2589..=0x258F => vec![part(0, 0, 8 - (code - 0x2588) as usize, full_h)],
        // Right half.
        0x2590 => vec![part(full_w / 2, 0, full_w / 2, full_h)],
        // Light, medium and dark shade.
        0x2591..=0x2593 => {
            let alpha = (code - 0x2590) as f32 * 0.25;
            vec![Part {
                alpha,
                ..part(0, 0, full_w, full_h)
            }]
        }
        // Upper one eighth, right one eighth.
        0x2594 => vec![part(0, 0, full_w, eighth_h)],
        0x2595 => vec![part(full_w - 1, 0, 1, full_h)],
        0x2596..=0x259F => grid_parts(quadrant_cells(code), 2),
        0x1FB00..=0x1FB3B => grid_parts(sextant_cells(code), 3),
        _ => return None,
    };
    Some(parts)
}

/// The filled cells of a quadrant character, as bits: upper left 1, upper right 2, lower left
/// 4, lower right 8.
fn quadrant_cells(code: u32) -> u32 {
    match code {
        0x2596 => 4,
        0x2597 => 8,
        0x2598 => 1,
        0x2599 => 1 | 4 | 8,
        0x259A => 1 | 8,
        0x259B => 1 | 2 | 4,
        0x259C => 1 | 2 | 8,
        0x259D => 2,
        0x259E => 2 | 4,
        _ => 2 | 4 | 8,
    }
}

/// The filled cells of a sextant (two across, three down), as bits from the upper left, row by
/// row. The Unicode block leaves out the empty, the full, and the left and right half patterns,
/// which other characters have.
fn sextant_cells(code: u32) -> u32 {
    let mut bits = code - 0x1FB00 + 1;
    for skipped in [21, 42] {
        if bits >= skipped {
            bits += 1;
        }
    }
    bits
}

/// The parts of a pattern of `rows` x 2 cells: per row, both cells as one part, else the one.
fn grid_parts(bits: u32, rows: usize) -> Vec<Part> {
    let (width, height) = (BLOCK_COLUMNS / 2, BLOCK_LINES / rows);
    let mut parts = Vec::new();
    for row in 0..rows {
        let left = bits & (1 << (row * 2)) != 0;
        let right = bits & (1 << (row * 2 + 1)) != 0;
        let top = row * height;
        match (left, right) {
            (true, true) => parts.push(part(0, top, BLOCK_COLUMNS, height)),
            (true, false) => parts.push(part(0, top, width, height)),
            (false, true) => parts.push(part(width, top, width, height)),
            (false, false) => {}
        }
    }
    parts
}

/// Joins each new block rect to one before it that it continues: to the right on the same lines,
/// or below on the same columns, in the same colour. A joined rect keeps its place in the list.
#[derive(Default)]
pub(super) struct Blocks {
    /// (line, lines, end column) of each rect, for the join to the right.
    by_right: HashMap<(usize, usize, usize), usize>,
    /// (column, columns, end line) of each rect, for the join below.
    by_bottom: HashMap<(usize, usize, usize), usize>,
}

impl Blocks {
    pub(super) fn push(&mut self, rects: &mut Vec<BlockRect>, rect: BlockRect) {
        let right_key = (rect.line, rect.lines, rect.column);
        let bottom_key = (rect.column, rect.columns, rect.line);
        let found = self
            .by_right
            .get(&right_key)
            .copied()
            .filter(|&i| rects[i].color == rect.color)
            .map(|i| (i, true))
            .or_else(|| {
                self.by_bottom
                    .get(&bottom_key)
                    .copied()
                    .filter(|&i| rects[i].color == rect.color)
                    .map(|i| (i, false))
            });
        let index = match found {
            Some((i, to_the_right)) => {
                self.forget(&rects[i], i);
                if to_the_right {
                    rects[i].columns += rect.columns;
                } else {
                    rects[i].lines += rect.lines;
                }
                i
            }
            None => {
                rects.push(rect);
                rects.len() - 1
            }
        };
        let joined = &rects[index];
        self.by_right.insert(
            (joined.line, joined.lines, joined.column + joined.columns),
            index,
        );
        self.by_bottom.insert(
            (joined.column, joined.columns, joined.line + joined.lines),
            index,
        );
    }

    fn forget(&mut self, rect: &BlockRect, index: usize) {
        let right = (rect.line, rect.lines, rect.column + rect.columns);
        if self.by_right.get(&right) == Some(&index) {
            self.by_right.remove(&right);
        }
        let bottom = (rect.column, rect.columns, rect.line + rect.lines);
        if self.by_bottom.get(&bottom) == Some(&index) {
            self.by_bottom.remove(&bottom);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sextant_skips_the_half_patterns() {
        assert_eq!(sextant_cells(0x1FB00), 1);
        assert_eq!(sextant_cells(0x1FB13), 20);
        assert_eq!(sextant_cells(0x1FB14), 22);
        assert_eq!(sextant_cells(0x1FB3B), 62);
    }

    #[test]
    fn a_rect_joins_the_one_it_continues() {
        let colour = gpui::black();
        let rect = |line, column, columns, lines| BlockRect {
            line,
            column,
            columns,
            lines,
            color: colour,
        };
        let mut blocks = Blocks::default();
        let mut rects = Vec::new();
        blocks.push(&mut rects, rect(0, 0, 8, 24));
        blocks.push(&mut rects, rect(0, 8, 7, 24));
        blocks.push(&mut rects, rect(24, 0, 8, 12));
        blocks.push(&mut rects, rect(0, 16, 6, 24));
        assert_eq!(
            rects,
            [rect(0, 0, 15, 24), rect(24, 0, 8, 12), rect(0, 16, 6, 24)]
        );
    }
}
